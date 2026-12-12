//! Plugin code written in JavaScript: one `.js` file, run by QuickJS
//! ([`rquickjs`]) on the plugin's own thread. Nothing has to be compiled:
//! a plugin maker writes a script next to `glyph-plugin.json` and Glyph runs
//! it as it is.
//!
//! The script sees no files, no network and no clock of its own: only the
//! global `glyph` object (from [`PRELUDE`]), which sends the same requests as
//! WebAssembly plugins to [`crate::plugin_host::handle`]. So permissions,
//! storage, timers, call budgets and network rules are the same for both.
//!
//! Limits like WebAssembly plugins: each start and each event gets a time
//! budget (time spent waiting for Glyph to answer a request does not
//! count), memory is capped, a plugin that fails three events in a row is
//! stopped.

use crate::plugin_host::{self, Msg, State, MAX_MESSAGE, MAX_STRIKES};
use anyhow::{anyhow, bail, Result};
use rquickjs::{CatchResultExt, Context, Function, Runtime};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// Time for the script's first run (top level) and for each event.
#[cfg(not(test))]
const START_TIME: Duration = Duration::from_secs(4);
#[cfg(not(test))]
const EVENT_TIME: Duration = Duration::from_secs(1);
#[cfg(test)]
const START_TIME: Duration = Duration::from_millis(300);
#[cfg(test)]
const EVENT_TIME: Duration = Duration::from_millis(300);
const MAX_MEMORY: usize = 64 * 1024 * 1024;
const MAX_STACK: usize = 1024 * 1024;
/// Promise jobs run after each event at most (an endless chain is stopped).
const MAX_JOBS: usize = 10_000;

/// The `glyph` object scripts use; see `glyph-docs/plugins/scripts.md`.
pub const PRELUDE: &str = include_str!("plugin_script.js");

/// Runs `source` until the plugin stops; events arrive on `rx`.
pub(crate) fn run(source: String, state: State, rx: flume::Receiver<Msg>) -> Result<()> {
    let rt = Runtime::new().map_err(|e| anyhow!("could not start the script engine: {e}"))?;
    rt.set_memory_limit(MAX_MEMORY);
    rt.set_max_stack_size(MAX_STACK);
    // `None` while no script code runs; the handler stops code past it.
    let deadline: Rc<Cell<Option<Instant>>> = Rc::new(Cell::new(None));
    let timed_out = Rc::new(Cell::new(false));
    {
        let (deadline, timed_out) = (deadline.clone(), timed_out.clone());
        rt.set_interrupt_handler(Some(Box::new(move || {
            let over = deadline.get().is_some_and(|d| Instant::now() >= d);
            if over {
                timed_out.set(true);
            }
            over
        })));
    }
    let ctx = Context::full(&rt).map_err(|e| anyhow!("could not start the script engine: {e}"))?;
    let active = state.active.clone();
    let id = state.id.clone();
    let state = Rc::new(RefCell::new(state));

    // Host functions behind the prelude.
    ctx.with(|ctx| -> Result<()> {
        let g = ctx.globals();
        let (st, dl) = (state.clone(), deadline.clone());
        let call = Function::new(ctx.clone(), move |req: String| -> String {
            // Waiting for Glyph (a search takes seconds) is not the script's time.
            let mut s = st.borrow_mut();
            if !s.bridge_op() { return r#"{"error":"plugin host operation limit reached"}"#.into(); }
            let waiting = s.waiting;
            let answer = plugin_host::handle(&mut s, req.as_bytes());
            if let Some(d) = dl.get() {
                dl.set(Some(d + (s.waiting - waiting)));
            }
            match serde_json::to_string(&answer) {
                Ok(text) if text.len() <= MAX_MESSAGE => text,
                Ok(_) => r#"{"error":"plugin response exceeds 4 MiB"}"#.into(),
                Err(_) => r#"{"error":"bad answer"}"#.into(),
            }
        })
        .map_err(|e| anyhow!("{e}"))?;
        g.set("__glyph_call", call).map_err(|e| anyhow!("{e}"))?;
        let st = state.clone();
        let log = Function::new(ctx.clone(), move |level: i32, line: String| {
            let mut s = st.borrow_mut();
            if !s.bridge_op() { return; }
            let line: String = line.chars().take(2000).collect();
            match level {
                0 => tracing::debug!(plugin = %s.id, "{line}"),
                1 => tracing::info!(plugin = %s.id, "{line}"),
                2 => tracing::warn!(plugin = %s.id, "{line}"),
                _ => tracing::error!(plugin = %s.id, "{line}"),
            }
            let tag = ["debug", "info", "warn", "error"][level.clamp(0, 3) as usize];
            plugin_host::push_log(&s.logs, format!("[{tag}] {line}"));
        })
        .map_err(|e| anyhow!("{e}"))?;
        g.set("__glyph_log", log).map_err(|e| anyhow!("{e}"))?;
        ctx.eval::<(), _>(PRELUDE).catch(&ctx).map_err(|e| anyhow!("prelude: {e}"))?;
        Ok(())
    })?;

    // The script itself: top level code registers handlers and may call Glyph.
    let timed = |budget: Duration, f: &dyn Fn() -> Result<()>| -> Result<()> {
        timed_out.set(false);
        deadline.set(Some(Instant::now() + budget));
        let r = f();
        let r = r.and_then(|_| run_jobs(&rt));
        deadline.set(None);
        match r {
            Err(_) if timed_out.get() => Err(anyhow!("took too long (stopped after its time budget)")),
            r => r,
        }
    };
    timed(START_TIME, &|| ctx.with(|ctx| ctx.eval::<(), _>(source.as_str()).catch(&ctx).map(|_| ()).map_err(|e| anyhow!("{e}"))))
        .map_err(|e| anyhow!("the script failed to start: {e}"))?;
    tracing::info!(plugin = %id, "script plugin started");

    let mut strikes = 0u32;
    loop {
        if !active.load(Ordering::Acquire) {
            break;
        }
        let next = state.borrow().timers.iter().map(|t| t.due).min();
        let msg = match next {
            Some(due) => rx.recv_deadline(due),
            None => rx.recv().map_err(|_| flume::RecvTimeoutError::Disconnected),
        };
        let events: Vec<Value> = match msg {
            Ok(Msg::Stop) | Err(flume::RecvTimeoutError::Disconnected) => break,
            Ok(Msg::Event(v)) => vec![v],
            Err(flume::RecvTimeoutError::Timeout) => plugin_host::due_timers(&mut state.borrow_mut()),
        };
        for ev in events {
            let Some(start) = state.borrow_mut().begin_event() else { break };
            let json = ev.to_string();
            if json.len() > MAX_MESSAGE {
                state.borrow_mut().finish_event(start);
                continue;
            }
            let r = timed(EVENT_TIME, &|| {
                ctx.with(|ctx| {
                    let f: Function = ctx.globals().get("__glyph_event").map_err(|e| anyhow!("{e}"))?;
                    f.call::<_, ()>((json.as_str(),)).catch(&ctx).map_err(|e| anyhow!("{e}"))
                })
            });
            state.borrow_mut().finish_event(start);
            match r {
                Ok(()) => strikes = 0,
                Err(e) => {
                    strikes += 1;
                    let why = format!("{e:#}");
                    let s = state.borrow();
                    tracing::warn!(plugin = %s.id, "event failed: {why}");
                    plugin_host::push_log(&s.logs, format!("[error] event {}: {why}", ev["type"].as_str().unwrap_or("?")));
                    if strikes >= MAX_STRIKES {
                        bail!("failed {MAX_STRIKES} times in a row (last: {why})");
                    }
                }
            }
        }
    }
    tracing::info!(plugin = %id, "script plugin stopped");
    Ok(())
}

/// Runs the promise jobs the last call left (`async` handlers, `.then`).
fn run_jobs(rt: &Runtime) -> Result<()> {
    for _ in 0..MAX_JOBS {
        if !rt.is_job_pending() {
            return Ok(());
        }
        if let Err(e) = rt.execute_pending_job() {
            bail!("{e}");
        }
    }
    bail!("too many promise jobs in one go")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_host::HostCall;
    use crate::plugins::Manifest;
    use serde_json::json;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    fn manifest() -> Manifest {
        serde_json::from_value(json!({
            "schema": 2, "id": "probe", "name": "Probe", "version": "1.0.0", "kind": "extension",
            "main": "main.js", "permissions": ["playback"]
        }))
        .unwrap()
    }

    fn start(source: &str) -> (flume::Sender<Msg>, flume::Receiver<HostCall>, std::thread::JoinHandle<Result<()>>, Arc<std::sync::Mutex<std::collections::VecDeque<String>>>) {
        let dir = tempfile::tempdir().unwrap().keep();
        let (calls, calls_rx) = flume::unbounded();
        let logs: Arc<std::sync::Mutex<std::collections::VecDeque<String>>> = Default::default();
        let state = State::new(manifest(), &dir, calls, logs.clone(), 1, Arc::new(AtomicBool::new(true)), Vec::new());
        let (tx, rx) = flume::unbounded();
        let source = source.to_string();
        let h = std::thread::spawn(move || run(source, state, rx));
        (tx, calls_rx, h, logs)
    }

    #[test]
    fn scripts_events_and_slots() {
        let (tx, calls, h, logs) = start(r#"
            console.log("hello", { a: 1 });
            glyph.on("track", (e) => { glyph.player.next(); });
            glyph.onCommand("hi", () => glyph.ui.toast("hi there"));
            glyph.onSlot("save", (e) => {
                glyph.slot("save", "<b>" + e.action + "</b>");
                glyph.queue.play_next(["a|b", "c|d"]);
                glyph.ui.navigate("playlist", { id: "p1" });
            });
        "#);
        tx.send(Msg::Event(json!({ "type": "track", "song": null }))).unwrap();
        let c = calls.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(c.func, "player.next");
        let _ = c.reply.send(json!({ "ok": null }));
        tx.send(Msg::Event(json!({ "type": "command", "id": "hi" }))).unwrap();
        let c = calls.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((c.func.as_str(), c.args["text"].as_str()), ("ui.toast", Some("hi there")));
        let _ = c.reply.send(json!({ "ok": null }));
        tx.send(Msg::Event(json!({ "type": "slot", "id": "other", "action": "x" }))).unwrap();
        tx.send(Msg::Event(json!({ "type": "slot", "id": "save", "action": "save", "value": "", "values": {} }))).unwrap();
        let c = calls.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((c.func.as_str(), c.args["id"].as_str(), c.args["html"].as_str()), ("ui.slot", Some("save"), Some("<b>save</b>")));
        let _ = c.reply.send(json!({ "ok": null }));
        let c = calls.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((c.func.as_str(), c.args["refs"].as_array().map(Vec::len)), ("queue.play_next", Some(2)));
        let _ = c.reply.send(json!({ "ok": { "added": 2 } }));
        let c = calls.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((c.func.as_str(), c.args["to"].as_str(), c.args["id"].as_str()), ("ui.navigate", Some("playlist"), Some("p1")));
        let _ = c.reply.send(json!({ "ok": null }));
        tx.send(Msg::Stop).unwrap();
        h.join().unwrap().unwrap();
        assert!(logs.lock().unwrap().iter().any(|l| l.contains("hello {\"a\":1}")));
    }

    #[test]
    fn storage_and_permissions_work_like_wasm() {
        let (tx, _calls, h, logs) = start(r#"
            glyph.storage.set("n", 41);
            glyph.storage.set("n", glyph.storage.get("n") + 1);
            console.log("n=" + glyph.storage.get("n"));
            try { glyph.library.playlists(); } catch (e) { console.log("denied: " + e.message); }
        "#);
        tx.send(Msg::Stop).unwrap();
        h.join().unwrap().unwrap();
        let l = logs.lock().unwrap();
        assert!(l.iter().any(|l| l.contains("n=42")));
        assert!(l.iter().any(|l| l.contains("denied") && l.contains("\"library\" permission")));
    }

    #[test]
    fn endless_loops_and_broken_scripts_are_stopped() {
        let (_tx, _calls, h, _logs) = start("this is not javascript");
        assert!(h.join().unwrap().unwrap_err().to_string().contains("failed to start"));

        let (tx, _calls, h, _logs) = start(r#"glyph.on("x", () => { for (;;) {} });"#);
        for _ in 0..MAX_STRIKES {
            tx.send(Msg::Event(json!({ "type": "x" }))).unwrap();
        }
        let e = h.join().unwrap().unwrap_err();
        assert!(e.to_string().contains("too long"), "{e}");
    }
}
