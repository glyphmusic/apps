//! MCP tools for AI apps (from ../../src/mcp_tools.rs, without GPUI).
//!
//! `crate::mcp` is the transport (local HTTP server, JSON-RPC); calls come
//! here through a channel and are answered from the tools below, which act
//! through `Core`. Plugin code can use the same tools with [`call`].
//!
//! Songs travel between tools as a `ref` (the song key); every song an
//! answer mentions is remembered so a later call can use its ref.

mod devices;
mod discovery;
mod downloads;
mod help;
mod library;
mod playback;
mod plugins;
mod settings;

use crate::controller::Core;
use crate::mcp::McpRequest;
use futures::StreamExt;
use glyph_core::config::McpMode;
use glyph_protocol::mcp::text_result;
use glyph_protocol::{SearchEvent, Track};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// MCP state of the app.
pub struct McpState {
    pub tx: flume::Sender<McpRequest>,
    rx: flume::Receiver<McpRequest>,
    local: Option<crate::mcp::LocalServer>,
    /// Token the local server was started with.
    local_token: String,
    /// Songs mentioned in answers, by ref.
    refs: HashMap<String, Track>,
    /// Songs of the last search the UI showed (see [`remember_search`]).
    search: Vec<Track>,
    /// Bumped to stop a running relay loop.
    relay_gen: u64,
    /// Cancels an in-flight `mcp_pull` long-poll immediately on stop/switch.
    relay_abort: Option<tokio::sync::watch::Sender<bool>>,
    /// `(server_url, account_id)` the active relay is bound to.
    relay_target: String,
    pub relay_running: bool,
    /// Last problem (port taken, server refused), for the settings page.
    pub error: Option<String>,
    /// MCP token for the server endpoint, as last created (shown once).
    pub server_token: Option<glyph_protocol::mcp::TokenResponse>,
    pub token_loading: bool,
    /// Assistants asking for access (oldest first).
    pub approvals: Vec<glyph_protocol::mcp::Approval>,
    /// Requests closed here (answered or expired): never shown again.
    closed: Vec<String>,
    /// Ids the server last listed as open (`PullResponse::pending`).
    server_pending: Vec<String>,
}

impl Default for McpState {
    fn default() -> Self {
        let (tx, rx) = flume::unbounded();
        Self {
            tx,
            rx,
            local: None,
            local_token: String::new(),
            refs: Default::default(),
            search: Vec::new(),
            relay_gen: 0,
            relay_abort: None,
            relay_target: String::new(),
            relay_running: false,
            error: None,
            server_token: None,
            token_loading: false,
            approvals: Vec::new(),
            closed: Vec::new(),
            server_pending: Vec::new(),
        }
    }
}

fn wake_signal() -> &'static tokio::sync::Notify {
    static W: OnceLock<tokio::sync::Notify> = OnceLock::new();
    W.get_or_init(tokio::sync::Notify::new)
}

/// Wakes the MCP watcher & relay backoff immediately (called on config change,
/// Android resume, or connectivity restored).
pub fn wake_reconnect() {
    wake_signal().notify_waiters();
}

pub fn state() -> MutexGuard<'static, McpState> {
    static S: OnceLock<Mutex<McpState>> = OnceLock::new();
    S.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn ok(v: Value) -> Value {
    text_result(&v, false)
}

fn fail(msg: impl Into<String>) -> Value {
    text_result(&Value::String(msg.into()), true)
}

fn signed_in(core: &Core) -> bool {
    core.backend().is_some_and(|b| b.account().is_some())
}

fn account_target(core: &Core) -> String {
    match core.backend().and_then(|b| b.account()) {
        Some(a) => format!("{}|{}", a.server, a.account.id),
        None => String::new(),
    }
}

/// Starts the dispatcher of tool calls and the watcher that starts / stops
/// the local server and the relay as the settings say. Safe to call twice.
pub fn start(core: &Arc<Core>) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // Plugins reach every tool through the same code (with their own permissions).
        crate::plugins::set_mcp_handler(plugin_handler);
        let rx = state().rx.clone();
        let c = core.clone();
        let _ = std::thread::Builder::new().name("glyph-mcp-calls".into()).spawn(move || {
            while let Ok(r) = rx.recv() {
                dispatch(&c, r);
            }
        });
        let c = core.clone();
        crate::rt::spawn(async move {
            let mut last = String::new();
            let mut access = AccessSync::default();
            loop {
                let (enabled, fp) = {
                    let m = c.st().config.mcp.clone();
                    let en = m.enabled;
                    let target = account_target(&c);
                    (
                        en,
                        format!(
                            "{}|{:?}|{}|{}|{}|{}|{}",
                            en,
                            m.mode,
                            m.local_override,
                            m.port,
                            m.token,
                            target,
                            c.backend().is_some()
                        ),
                    )
                };
                if fp != last {
                    last = fp;
                    sync(&c);
                }
                sync_access(&c, &mut access).await;
                let delay = if c.is_ui_hidden() {
                    Duration::from_secs(if enabled { 10 } else { 25 })
                } else if enabled {
                    Duration::from_secs(2)
                } else {
                    Duration::from_secs(5)
                };
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {}
                    _ = c.wait_ui_change() => {}
                    _ = wake_signal().notified() => {}
                }
            }
        });
    });
}

/// How often the account-wide MCP settings saved on the server are read again.
const ACCESS_CHECK: Duration = Duration::from_secs(20);
const ACCESS_CHECK_HIDDEN: Duration = Duration::from_secs(60);

/// Account-wide MCP state (`enabled` + `access`) synced with the server.
#[derive(Default)]
struct AccessSync {
    /// Last `(enabled, access)` known on the server; `None` until read.
    saved: Option<(bool, glyph_protocol::mcp::Permissions)>,
    /// Next read of the server's value.
    next_check: Option<Instant>,
    /// After a failed save: not before this.
    retry_at: Option<Instant>,
    /// Account target this state belongs to.
    target: String,
}

/// Applies an incoming `AccessState` from the server unless this computer
/// explicitly opted into separate "On this computer" mode (`local_override`).
fn apply_remote_access_state(core: &Arc<Core>, remote: &glyph_protocol::mcp::AccessState, expected: Option<(bool, glyph_protocol::mcp::Permissions)>) {
    let changed = {
        let mut st = core.st();
        if st.config.mcp.local_override {
            return;
        }
        if let Some((exp_en, exp_perm)) = expected {
            if st.config.mcp.enabled != exp_en || st.config.mcp.access != exp_perm {
                // User edited locally while request was in flight; let next push win.
                return;
            }
        }
        let mut ch = false;
        if let Some(perm) = remote.access {
            if st.config.mcp.access != perm {
                st.config.mcp.access = perm;
                ch = true;
            }
        }
        if let Some(en) = remote.enabled {
            if st.config.mcp.enabled != en {
                st.config.mcp.enabled = en;
                ch = true;
            }
            if en && st.config.mcp.mode != McpMode::Server {
                st.config.mcp.mode = McpMode::Server;
                ch = true;
            }
        }
        ch
    };
    if changed {
        core.config_changed();
        sync(core);
    }
}

/// Syncs account-wide MCP settings (`enabled` + `access`) across all signed-in
/// devices, including turning MCP ON/OFF on phones and other PCs automatically
///, except on a computer that explicitly chose "On this computer" (`local_override`).
async fn sync_access(core: &Arc<Core>, s: &mut AccessSync) {
    let cfg = core.st().config.mcp.clone();
    let target = account_target(core);
    if target.is_empty() || cfg.local_override {
        *s = AccessSync::default();
        return;
    }
    if s.target != target {
        *s = AccessSync { target, ..Default::default() };
    }
    let Some(b) = core.backend() else { return };
    let now = Instant::now();
    if s.retry_at.is_some_and(|t| now < t) {
        return;
    }
    let local = (cfg.enabled, cfg.access);
    let push = match s.saved {
        // Changed locally since the server's value was read.
        Some(saved) => saved != local,
        None => false,
    };
    if !push {
        if s.next_check.is_some_and(|t| now < t) {
            return;
        }
        let interval = if core.is_ui_hidden() { ACCESS_CHECK_HIDDEN } else { ACCESS_CHECK };
        s.next_check = Some(now + interval);
        match b.mcp_access().await {
            Ok(remote) if remote.access.is_some() || remote.enabled.is_some() => {
                let eff_en = remote.enabled.unwrap_or(cfg.enabled);
                let eff_perm = remote.access.unwrap_or(cfg.access);
                s.saved = Some((eff_en, eff_perm));
                apply_remote_access_state(core, &remote, Some(local));
                return;
            }
            // Nothing saved on the server yet: if MCP is enabled here, push it.
            Ok(_) => {
                if !cfg.enabled {
                    s.saved = Some(local);
                    return;
                }
            }
            Err(e) => {
                tracing::debug!("MCP access: {e:#}");
                return;
            }
        }
    }
    match b.mcp_set_access(local.1, Some(local.0)).await {
        Ok(saved_state) => {
            let eff_en = saved_state.enabled.unwrap_or(local.0);
            let eff_perm = saved_state.access.unwrap_or(local.1);
            s.saved = Some((eff_en, eff_perm));
            s.retry_at = None;
        }
        Err(e) => {
            tracing::info!("MCP access could not be saved on the server: {e:#}");
            s.retry_at = Some(now + Duration::from_secs(30));
        }
    }
}

/// The songs of the search the UI shows now; an assistant can name them by `ref`
/// (call it where the "search" event is emitted).
pub fn remember_search(tracks: &[Track]) {
    state().search = tracks.iter().take(300).cloned().collect();
}

/// For plugins: runs a tool and waits (on the caller's worker thread).
fn plugin_handler(core: &Arc<Core>, tool: &str, args: &Value) -> Option<Value> {
    // A plugin never installs, removes or switches plugins.
    if matches!(glyph_protocol::mcp::tool_area(tool), Some((glyph_protocol::mcp::Area::Plugins, _))) {
        return Some(fail("Plugins cannot manage other plugins."));
    }
    Some(crate::rt::block_on(call(core, tool, args)))
}

/// Assistants asking for access that nobody answered yet (the UI asks on start).
pub fn mcp_pending() -> Vec<glyph_protocol::mcp::Approval> {
    state().approvals.clone()
}

/// One call from an assistant: the access settings decide, then the tool runs.
fn dispatch(core: &Arc<Core>, r: McpRequest) {
    let access = core.st().config.mcp.access;
    if r.name == glyph_protocol::mcp::LIST_TOOLS {
        let _ = r.reply.send(json!({ "tools": access.tools() }));
        return;
    }
    if !access.allows(&r.name) {
        tracing::info!(tool = %r.name, "MCP tool call refused by the AI assistant settings");
        let _ = r.reply.send(fail(format!(
            "The user does not allow AI assistants to use `{}` (Glyph: Settings › Integrations › AI assistants).",
            r.name
        )));
        return;
    }
    tracing::info!(tool = %r.name, "MCP tool call");
    let core = core.clone();
    crate::rt::spawn(async move {
        let v = call(&core, &r.name, &r.args).await;
        let _ = r.reply.send(v);
    });
}

/// Direct async tool dispatch (used by server relay so calls run straight on
/// Tokio without bouncing through `spawn_blocking` + `flume` + OS thread).
async fn dispatch_async(core: &Arc<Core>, name: &str, args: &Value) -> Value {
    let access = core.st().config.mcp.access;
    if name == glyph_protocol::mcp::LIST_TOOLS {
        return json!({ "tools": access.tools() });
    }
    if !access.allows(name) {
        tracing::info!(tool = %name, "MCP tool call refused by the AI assistant settings");
        return fail(format!(
            "The user does not allow AI assistants to use `{}` (Glyph: Settings › Integrations › AI assistants).",
            name
        ));
    }
    tracing::info!(tool = %name, "MCP tool call");
    call(core, name, args).await
}

/// Starts / stops the local server and the server relay as the settings say.
pub fn sync(core: &Arc<Core>) {
    #[cfg(target_os = "android")]
    {
        let mut st = core.st();
        if st.config.mcp.mode != McpMode::Server || st.config.mcp.local_override {
            st.config.mcp.mode = McpMode::Server;
            st.config.mcp.local_override = false;
        }
    }
    let cfg = core.st().config.mcp.clone();
    let want_local = cfg.enabled && cfg.mode == McpMode::Local;
    let target = account_target(core);
    let want_relay = cfg.enabled && cfg.mode == McpMode::Server && !target.is_empty();
    if want_local {
        let mut token = cfg.token.clone();
        if token.is_empty() {
            token = crate::mcp::new_token();
            core.st().config.mcp.token = token.clone();
            core.config_changed();
        }
        let mut s = state();
        if s.local.as_ref().map(|l| l.port) != Some(cfg.port) || s.local_token != token {
            // `Drop` wakes & joins the old listener thread cleanly -> zero EADDRINUSE!
            s.local = None;
            match crate::mcp::start_local(cfg.port, token.clone(), s.tx.clone()) {
                Ok(l) => {
                    s.local = Some(l);
                    s.local_token = token;
                    s.error = None;
                }
                Err(e) => {
                    tracing::warn!("MCP server could not start: {e}");
                    s.error = Some(e.to_string());
                }
            }
        }
    } else {
        state().local = None;
    }
    let (running, cur_target) = {
        let s = state();
        (s.relay_running, s.relay_target.clone())
    };
    if want_relay && (!running || cur_target != target) {
        stop_relay();
        start_relay(core, target);
    } else if !want_relay && running {
        stop_relay();
    }
}

fn stop_relay() {
    let mut s = state();
    s.relay_gen += 1;
    s.relay_running = false;
    s.relay_target.clear();
    if let Some(abort) = s.relay_abort.take() {
        let _ = abort.send(true);
    }
}

/// What Settings > Integrations shows (`mcp_info`).
pub fn info(core: &Core) -> Value {
    let (cfg, base) = {
        let st = core.st();
        (st.config.mcp.clone(), st.config.effective_server_url().trim_end_matches('/').to_string())
    };
    let signed = signed_in(core);
    let s = state();
    let (url, token) = match cfg.mode {
        McpMode::Local => (Some(format!("http://127.0.0.1:{}/mcp", cfg.port)), Some(cfg.token.clone()).filter(|t| !t.is_empty())),
        // The assistant only needs the address (OAuth); a token is the
        // fallback for clients without it.
        McpMode::Server if signed => (
            Some(s.server_token.as_ref().map(|t| t.url.clone()).unwrap_or_else(|| format!("{base}/mcp"))),
            s.server_token.as_ref().map(|t| t.token.clone()),
        ),
        McpMode::Server => (None, None),
    };
    let config = url.as_ref().zip(token.as_ref()).map(|(u, t)| crate::mcp::client_config(u, t));
    json!({
        "url": url, "token": token, "config": config, "error": s.error,
        "relay_running": s.relay_running, "token_loading": s.token_loading,
        "local_override": cfg.local_override,
        "synced": signed && !cfg.local_override,
    })
}

/// New local token (the old one stops working at once).
pub fn rotate_token(core: &Arc<Core>) {
    core.st().config.mcp.token = crate::mcp::new_token();
    state().local = None;
    core.config_changed();
    sync(core);
    core.toast_key("mcp.token_rotated", "info");
}

/// Asks the server for a token for its MCP endpoint.
pub async fn request_server_token(core: &Arc<Core>, name: Option<String>) {
    let Some(b) = core.backend() else { return };
    {
        let mut s = state();
        if s.token_loading {
            return;
        }
        s.token_loading = true;
    }
    let r = b.mcp_token(name.as_deref()).await;
    let mut s = state();
    s.token_loading = false;
    match r {
        Ok(t) => {
            s.server_token = Some(t);
            s.error = None;
        }
        Err(e) => s.error = Some(format!("{e:#}")),
    }
}

pub async fn sessions(core: &Arc<Core>) -> Result<Vec<glyph_protocol::mcp::Session>, String> {
    let b = core.backend_or_err()?;
    b.mcp_sessions().await.map_err(|e| format!("{e:#}"))
}

pub async fn rename_session(core: &Arc<Core>, id: String, name: String) -> Result<glyph_protocol::mcp::Session, String> {
    let b = core.backend_or_err()?;
    b.mcp_rename_session(&id, &name).await.map_err(|e| format!("{e:#}"))
}

pub async fn revoke_session(core: &Arc<Core>, id: String) -> Result<(), String> {
    let b = core.backend_or_err()?;
    b.mcp_revoke_session(&id).await.map_err(|e| format!("{e:#}"))
}

pub async fn claim_oauth(core: &Arc<Core>, id: String) -> Result<glyph_protocol::mcp::Approval, String> {
    let b = core.backend_or_err()?;
    b.mcp_claim_oauth(&id).await.map_err(|e| format!("{e:#}"))
}

/// The user answers an assistant's access request (relay mode).
pub async fn mcp_approve(core: &Arc<Core>, id: String, allow: bool) -> Result<(), String> {
    let list = {
        let mut s = state();
        s.approvals.retain(|a| a.id != id);
        s.closed.push(id.clone());
        s.approvals.clone()
    };
    core.emit("mcp_approvals", list);
    let b = core.backend_or_err()?;
    b.mcp_approve(glyph_protocol::mcp::Decision { id, allow }).await.map_err(|e| format!("{e:#}"))?;
    if allow {
        // Approving a server assistant turns MCP on across devices (unless this PC is local-only).
        let changed = {
            let mut st = core.st();
            if !st.config.mcp.local_override && (!st.config.mcp.enabled || st.config.mcp.mode != McpMode::Server) {
                st.config.mcp.enabled = true;
                st.config.mcp.mode = McpMode::Server;
                true
            } else {
                false
            }
        };
        if changed {
            core.config_changed();
            sync(core);
            wake_reconnect();
        }
    }
    core.toast_key(if allow { "mcp.allowed" } else { "mcp.denied" }, if allow { "ok" } else { "info" });
    Ok(())
}

/// Fetches tool calls queued on the server (long poll), runs them and sends
/// the results back, until MCP is turned off or the mode/account changes.
fn start_relay(core: &Arc<Core>, target: String) {
    let Some(b) = core.backend() else { return };
    let (abort_tx, mut abort_rx) = tokio::sync::watch::channel(false);
    let gen = {
        let mut s = state();
        s.relay_gen += 1;
        s.relay_running = true;
        s.relay_target = target;
        s.relay_abort = Some(abort_tx);
        s.relay_gen
    };
    let core = core.clone();
    let platform = if cfg!(target_os = "android") { "android" } else { "desktop" }.to_string();
    crate::rt::spawn(async move {
        let mut failures = 0u32;
        loop {
            if state().relay_gen != gen || *abort_rx.borrow() {
                break;
            }
            // Open prompts, plus closed ones the server still lists (so it
            // does not send them again and tells us once they are gone).
            let seen: Vec<String> = {
                let s = state();
                let mut v: Vec<String> = s.approvals.iter().map(|a| a.id.clone()).collect();
                v.extend(s.closed.iter().filter(|c| s.server_pending.contains(c)).cloned());
                v
            };
            let use_ws = crate::account::is_live_ready(&core);
            let pull_res = tokio::select! {
                r = async {
                    if use_ws {
                        b.mcp_pull_fast(platform.clone(), true, seen).await
                    } else {
                        b.mcp_pull(platform.clone(), true, seen).await
                    }
                } => r,
                _ = abort_rx.changed() => break,
            };
            match pull_res {
                Ok(pull) => {
                    failures = 0;
                    let mut fresh = Vec::new();
                    {
                        let mut s = state();
                        if s.relay_gen != gen {
                            break;
                        }
                        s.error = None;
                        let mut changed = false;
                        // Answered on another device or expired: close it here too,
                        // and never open it again.
                        if let Some(pending) = pull.pending {
                            let gone: Vec<String> = s.approvals.iter().filter(|a| !pending.contains(&a.id)).map(|a| a.id.clone()).collect();
                            if !gone.is_empty() {
                                s.approvals.retain(|a| pending.contains(&a.id));
                                s.closed.extend(gone);
                                changed = true;
                            }
                            s.closed.retain(|c| pending.contains(c));
                            s.server_pending = pending;
                        }
                        for a in pull.approvals {
                            if !s.approvals.iter().any(|x| x.id == a.id) && !s.closed.contains(&a.id) {
                                fresh.push(a.clone());
                                s.approvals.push(a);
                            }
                        }
                        if changed && fresh.is_empty() {
                            core.emit("mcp_approvals", s.approvals.clone());
                        }
                        if !fresh.is_empty() {
                            core.emit("mcp_approvals", s.approvals.clone());
                            core.host.focus_main_window();
                        }
                    }
                    // A system notification too (desktop and phone), so the request
                    // is seen with Glyph in the background. Outside the MCP lock.
                    if !fresh.is_empty() {
                        let lang = core.st().config.resolved_language().to_string();
                        for a in &fresh {
                            core.host.notify(&crate::notify::access_request(&lang, &a.id, &a.client, &a.code));
                        }
                    }
                    if let Some(acc) = pull.access_state {
                        apply_remote_access_state(&core, &acc, None);
                    }
                    if pull.plugin_sync {
                        let c2 = core.clone();
                        crate::rt::spawn(async move {
                            crate::plugins::sync_account_plugins(&c2).await;
                        });
                    }
                    for call in pull.calls {
                        let (b, core) = (b.clone(), core.clone());
                        crate::rt::spawn(async move {
                            let result = tokio::time::timeout(
                                Duration::from_millis(glyph_protocol::mcp::CALL_TIMEOUT_MS),
                                dispatch_async(&core, &call.name, &call.arguments),
                            )
                            .await
                            .unwrap_or_else(|_| fail("Glyph did not answer in time."));
                            let req = glyph_protocol::mcp::ResultRequest { id: call.id, result };
                            if let Err(e) = b.mcp_result(req.clone()).await {
                                // Retry once on transient network blip.
                                tokio::time::sleep(Duration::from_millis(250)).await;
                                if let Err(e2) = b.mcp_result(req).await {
                                    tracing::warn!("MCP result delivery failed: {e:#}; retry: {e2:#}");
                                }
                            }
                        });
                    }
                    // When the live WebSocket is up, sleep between short `wait=0` heartbeats
                    // and wake immediately on `Live::McpWake` instead of holding a 20s long-poll.
                    if use_ws {
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_secs(25)) => {}
                            _ = wake_signal().notified() => {}
                            _ = abort_rx.changed() => break,
                        }
                    }
                }
                Err(e) => {
                    if *abort_rx.borrow() || state().relay_gen != gen {
                        break;
                    }
                    failures += 1;
                    tracing::info!("MCP relay: {e}");
                    state().error = Some(format!("{e:#}"));
                    let wait = Duration::from_secs((1u64 << failures.min(6)).min(60));
                    tokio::select! {
                        _ = tokio::time::sleep(wait) => {}
                        _ = abort_rx.changed() => break,
                        _ = wake_signal().notified() => { failures = 0; }
                    }
                }
            }
        }
    });
}

// ------------------------------------------------------------- tools

fn key(t: &Track) -> String {
    glyph_core::dedupe::track_key(t)
}

/// The song as an answer shows it; remembers its ref.
fn track_json(core: &Core, t: &Track) -> Value {
    let r = key(t);
    let liked = core.st().library.is_liked(t);
    {
        let mut s = state();
        if s.refs.len() > 3000 {
            s.refs.clear();
        }
        s.refs.insert(r.clone(), t.clone());
    }
    json!({
        "ref": r, "title": t.title, "artist": t.artist, "album": t.album,
        "duration_s": t.duration_ms.map(|ms| ms / 1000), "explicit": t.explicit, "liked": liked,
    })
}

fn tracks_json(core: &Core, list: &[Track]) -> Vec<Value> {
    list.iter().map(|t| track_json(core, t)).collect()
}

/// The song a call names by `ref` (any song an answer mentioned, the queue,
/// the library).
fn find_ref(core: &Core, r: &str) -> Option<Track> {
    if let Some(t) = state().refs.get(r) {
        return Some(t.clone());
    }
    let st = core.st();
    let hit = |t: &&Track| key(t) == r;
    st.current.iter().find(hit).cloned()
        .or_else(|| st.queue.upcoming().into_iter().find(|t| key(t) == r).cloned())
        .or_else(|| st.library.liked.iter().find(hit).cloned())
        .or_else(|| st.library.playlists.iter().flat_map(|p| p.tracks.iter()).find(hit).cloned())
        .or_else(|| state().search.iter().find(hit).cloned())
}

fn refs_of(core: &Core, args: &Value) -> Vec<Track> {
    args["refs"].as_array().map(|a| a.iter().filter_map(|r| r.as_str()).filter_map(|r| find_ref(core, r)).collect()).unwrap_or_default()
}

/// A list by id: "liked", "recent" or a playlist; its name and songs.
fn list_of(core: &Core, id: &str) -> Option<(String, Vec<Track>)> {
    let st = core.st();
    match id {
        "liked" => Some(("Liked Songs".into(), st.library.liked.clone())),
        "recent" => Some(("Recently played".into(), st.library.recent_tracks().cloned().collect())),
        id => st.library.playlist(id).map(|p| (p.name.clone(), p.tracks.clone())),
    }
}

/// Searches and returns the songs, best first.
pub(crate) async fn search(core: &Core, query: &str, limit: usize) -> Vec<Track> {
    search_settled(core, query, limit, None).await
}

/// [`search`] that stops waiting for slow sources `settle` after the first
/// songs came (a car's screen: a short wait counts more than the last source).
pub(crate) async fn search_settled(core: &Core, query: &str, limit: usize, settle: Option<Duration>) -> Vec<Track> {
    let Some(b) = core.backend() else { return Vec::new() };
    let mut found: Vec<Track> = Vec::new();
    let mut places = glyph_core::taste::Places::default();
    let mut stream = b.search(query);
    let mut deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, stream.next()).await {
            Ok(Some(SearchEvent::Results { provider, tracks })) => {
                if let Some(settle) = settle.filter(|_| found.is_empty() && !tracks.is_empty()) {
                    deadline = deadline.min(Instant::now() + settle);
                }
                places.note(provider, &tracks);
                for t in tracks {
                    // Sent again with more data (popularity, another source).
                    match found.iter_mut().find(|x| x.source == t.source && x.id == t.id) {
                        Some(known) => *known = t,
                        None => found.push(t),
                    }
                }
            }
            Ok(Some(SearchEvent::Done)) | Ok(None) | Err(_) => break,
            _ => {}
        }
    }
    let (plain, _) = glyph_core::taste::parse_query(query);
    let st = core.st();
    let hide = st.config.audio.hide_explicit;
    let taste = glyph_core::taste::Taste::from_library(&st.library);
    let hidden = &st.library.hidden_artists;
    found.retain(|t| !(hide && t.maybe_explicit()) && !hidden.iter().any(|h| glyph_core::dedupe::by_artist(h, &t.artist)));
    // Ranked like the search page, copies last: a caller may look for the
    // one from a certain album.
    let ranking = glyph_core::taste::SearchQuery::new(&plain);
    found.retain(|t| ranking.relevant(t));
    let mut ranked: Vec<(f32, Track)> = found.into_iter().map(|t| (ranking.score(&t, &taste, places.of(&t)), t)).collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (scores, tracks): (Vec<f32>, Vec<Track>) = ranked.into_iter().unzip();
    let mut order = ranking.arrange(&tracks, &scores).order;
    let listed: std::collections::HashSet<usize> = order.iter().copied().collect();
    order.extend((0..tracks.len()).filter(|i| !listed.contains(i)));
    order.into_iter().take(limit.max(1)).map(|i| tracks[i].clone()).collect()
}

/// The song of a call: its `ref`, else the best hit for `query`.
async fn song(core: &Core, args: &Value) -> Option<Track> {
    if let Some(t) = args["ref"].as_str().and_then(|r| find_ref(core, r)) {
        return Some(t);
    }
    let q = args["query"].as_str().map(str::trim).filter(|q| !q.is_empty())?;
    search(core, q, 1).await.into_iter().next()
}

/// Plays `tracks` from the top, shuffled when asked.
pub(crate) fn play_all(core: &Arc<Core>, tracks: Vec<Track>, shuffle: bool, context: Option<String>) {
    if shuffle {
        core.set_shuffle(true);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        let start = nanos as usize % tracks.len().max(1);
        core.play_list(tracks, start, context);
    } else {
        core.play_list(tracks, 0, context);
    }
}

/// Code, invite link and members of the running Jam (`code: null` without one).
fn jam_brief(core: &Arc<Core>) -> Value {
    let v = crate::jam::jam_state(core, None);
    let j = &v["jam"];
    if j.is_null() {
        return json!({ "code": null, "waiting": v["waiting"] });
    }
    json!({
        "code": j["code"], "link": j["link"], "host": j["host"],
        "share_text": j["code"].as_str().map(glyph_protocol::jam::share_text),
        "members": j["members"].as_array().map(|m| m.iter().map(|x| x["handle"].clone()).collect::<Vec<_>>()),
    })
}

/// The `open_page` event the app understands, for an `open_page` call.
pub(crate) fn page_request(args: &Value) -> Result<Value, String> {
    let text = |k: &str| args[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    Ok(match args["page"].as_str().unwrap_or("") {
        v @ ("home" | "library" | "stats" | "now_playing") => json!({ "view": v }),
        "search" => match text("query") {
            Some(q) => json!({ "search": q }),
            None => json!({ "view": "search" }),
        },
        "downloads" => json!({ "list": { "kind": "downloads" } }),
        "liked" => json!({ "list": { "kind": "liked" } }),
        "playlist" => match text("id") {
            Some(id) if id == "liked" => json!({ "list": { "kind": "liked" } }),
            Some(id) => json!({ "list": { "kind": "playlist", "id": id } }),
            None => return Err("page playlist needs `id`.".into()),
        },
        "artist" => json!({ "artist": text("name").ok_or("page artist needs `name`.")? }),
        "album" => json!({ "album": { "title": text("name").ok_or("page album needs `name`.")?, "artist": text("artist").ok_or("page album needs `artist`.")? } }),
        "profile" => json!({ "profile": text("name").ok_or("page profile needs `name` (the handle).")?.trim_start_matches('@').to_string() }),
        "settings" => {
            let page = text("settings").unwrap_or_else(|| "overview".into());
            const PAGES: &[&str] = &["overview", "playback", "audio", "appearance", "account", "storage", "integrations", "plugins", "notifications", "about"];
            if !PAGES.contains(&page.as_str()) {
                return Err(format!("Unknown settings page \"{page}\"."));
            }
            json!({ "settings": page })
        }
        other => return Err(format!("Unknown page \"{other}\".")),
    })
}

/// Runs one tool and returns its answer (an MCP `CallToolResult`). No access
/// check: the caller (assistant dispatcher, plugin host) does its own.
pub async fn call(core: &Arc<Core>, name: &str, args: &Value) -> Value {
    match name {
        "now_playing" => playback::now_playing(core),
        "play" => playback::play(core),
        "pause" => playback::pause(core),
        "toggle_play" => playback::toggle_play(core),
        "next" => playback::next(core),
        "previous" => playback::previous(core),
        "seek" => playback::seek(core, args),
        "set_volume" => playback::set_volume(core, args),
        "set_shuffle" => playback::set_shuffle(core, args),
        "set_repeat" => playback::set_repeat(core, args),
        "search" => discovery::find_songs(core, args).await,
        "play_song" => playback::play_song(core, args).await,
        "play_artist" => playback::play_artist(core, args).await,

        "queue_add" => playback::queue_add(core, args).await,
        "get_queue" => playback::get_queue(core),
        "queue_remove" => playback::queue_remove(core, args),
        "queue_move" => playback::queue_move(core, args),
        "queue_jump" => playback::queue_jump(core, args),
        "queue_clear" => playback::queue_clear(core),

        "start_radio" => playback::start_radio(core, args).await,
        "sleep_timer" => playback::sleep_timer(core, args),
        "recent_songs" => library::recent_songs(core, args),

        "list_devices" => devices::list_devices(core),
        "play_on_device" => devices::play_on_device(core, args).await,
        "select_device" => devices::select_device(core, args),

        "list_followed" => library::list_followed(core),
        "follow_artist" => library::follow_artist(core, args),
        "list_playlists" => library::list_playlists(core),
        "get_playlist" | "play_playlist" => library::playlist(core, name, args),
        "create_playlist" => library::create_playlist(core, args),
        "rename_playlist" => library::rename_playlist(core, args),
        "delete_playlist" => library::delete_playlist(core, args),
        "add_to_playlist" => library::add_to_playlist(core, args),
        "remove_from_playlist" => library::remove_from_playlist(core, args),
        "like" | "unlike" => library::like(core, name, args),
        "get_lyrics" => library::get_lyrics(core, args).await,
        "set_lyrics" => library::set_lyrics(core, args),
        "listening_stats" => library::listening_stats(core, args),

        "get_settings" => settings::get_settings(core, args),
        "set_settings" => settings::set_settings(core, args).await,

        "list_downloads" => downloads::list_downloads(core, args),
        "download" => downloads::download(core, args).await,
        "download_on_device" => downloads::download_on_device(core, args).await,
        "delete_download" => downloads::delete_download(core, args),
        "cancel_download" => downloads::cancel_download(core, args),
        "set_auto_download" => downloads::set_auto_download(core, args),

        "jam_status" => ok(crate::jam::jam_state(core, None)),
        "jam_start" => match crate::jam::jam_start(core).await {
            Ok(_) => ok(jam_brief(core)),
            Err(e) => fail(e),
        },
        "jam_join" => {
            let code = args["code"].as_str().unwrap_or("").trim().to_string();
            if glyph_protocol::jam::normalize_code(&code).is_none() {
                return fail("That is not a Jam code or invite link.");
            }
            match crate::jam::jam_join(core, code).await {
                Ok(_) => ok(jam_brief(core)),
                Err(e) => fail(e),
            }
        }
        "jam_stop" => {
            if crate::jam::jam_state(core, None)["jam"].is_null() {
                return ok(json!("Not in a Jam."));
            }
            crate::jam::jam_leave(core, None);
            ok(json!("Left the Jam."))
        }
        "jam_invite_link" => {
            let v = jam_brief(core);
            if v["code"].is_null() {
                return fail("There is no Jam right now; start one with jam_start.");
            }
            ok(v)
        }

        "list_eq_presets" => settings::list_eq_presets(core),
        "save_eq_preset" => settings::save_eq_preset(core, args).await,
        "delete_eq_preset" => settings::delete_eq_preset(core, args).await,

        "move_in_playlist" => library::move_in_playlist(core, args),
        "set_playlist_details" => library::set_playlist_details(core, args),
        "copy_playlist" => library::copy_playlist(core, args),
        "merge_playlists" => library::merge_playlists(core, args),
        "remove_duplicates" => library::remove_duplicates(core, args),

        "list_saved_albums" => library::list_saved_albums(core),
        "save_album" => library::save_album(core, args).await,
        "list_hidden_artists" => library::list_hidden_artists(core),
        "hide_artist" => library::hide_artist(core, args),
        "clear_history" => library::clear_history(core, args),

        "get_recommendations" => discovery::get_recommendations(core, args).await,
        "new_releases" => discovery::new_releases(core, args).await,
        "similar_artists" => discovery::similar_artists(core, args).await,
        "get_album" | "play_album" => discovery::album(core, name, args).await,
        "set_radio" => discovery::set_radio(core, args),
        "share_link" => library::share_link(core, args).await,

        "open_page" => match page_request(args) {
            Ok(p) => {
                core.emit("open_page", p.clone());
                core.host.focus_main_window();
                ok(json!({ "opened": p }))
            }
            Err(e) => fail(e),
        },
        "mini_player" => {
            let Some(on) = args["on"].as_bool() else { return fail("on is missing") };
            if cfg!(target_os = "android") {
                return fail("The phone app has no mini player.");
            }
            core.emit("mini", on);
            ok(json!({ "mini_player": on }))
        }
        "storage_info" => match crate::storage::storage_stats(core).await {
            Ok(v) => {
                let mb = |k: &str| v[k].as_u64().map(|b| (b as f64 / 1_048_576.0 * 10.0).round() / 10.0);
                ok(json!({
                    "downloads_mb": mb("downloads"), "covers_mb": mb("covers"), "lyrics_mb": mb("lyrics"),
                    "catalog_mb": mb("catalog"), "streams_mb": mb("streams"), "local_songs": v["local_songs"],
                }))
            }
            Err(e) => fail(e),
        },
        "clear_cache" => {
            let what = args["what"].as_str().unwrap_or("all");
            let kinds: Vec<&str> = match what {
                "all" => vec!["covers", "lyrics", "catalog", "streams"],
                k @ ("covers" | "lyrics" | "catalog" | "streams") => vec![k],
                other => return fail(format!("Unknown cache \"{other}\" (downloads are deleted with delete_download).")),
            };
            for k in &kinds {
                if let Err(e) = crate::storage::storage_clear(core, (*k).to_string()).await {
                    return fail(format!("Clearing {k} failed: {e}"));
                }
            }
            ok(json!({ "cleared": kinds }))
        }

        "rename_device" => devices::rename_device(core, args).await,

        "list_plugins" => plugins::list_plugins(core),
        "browse_plugins" => plugins::browse_plugins(core, args).await,
        "install_plugin" => plugins::install_plugin(core, args).await,
        "check_own_plugin" => plugins::check_own_plugin(args).await,
        "install_own_plugin" => plugins::install_own_plugin(core, args).await,
        "uninstall_plugin" => plugins::uninstall_plugin(core, args).await,
        "enable_plugin" => plugins::enable_plugin(core, args),

        "error_lookup" => help::error_lookup(args),
        "error_search" => help::error_search(args),
        // Making plugins: what they can use, and how the app looks now (plugin_api.rs).
        "plugin_api_search" => crate::plugin_api::api_search(core, args).await,
        "screenshot" => crate::plugin_api::screenshot(core, args).await,
        // The docs: answered by their own MCP server (docs.glyph.my).
        "docs_search" | "docs_read" => help::docs(core, name, args).await,
        other => fail(format!("unknown tool {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::page_request;
    use serde_json::json;

    #[test]
    fn page_requests_match_the_app() {
        assert_eq!(page_request(&json!({ "page": "playlist", "id": "p1" })).unwrap(), json!({ "list": { "kind": "playlist", "id": "p1" } }));
        assert_eq!(page_request(&json!({ "page": "settings" })).unwrap(), json!({ "settings": "overview" }));
        assert_eq!(page_request(&json!({ "page": "profile", "name": "@ana" })).unwrap(), json!({ "profile": "ana" }));
        assert!(page_request(&json!({ "page": "album", "name": "x" })).is_err());
        assert!(page_request(&json!({ "page": "nowhere" })).is_err());
    }
}
