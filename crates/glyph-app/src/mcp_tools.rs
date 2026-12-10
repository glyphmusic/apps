//! MCP tools for AI apps (from ../../src/mcp_tools.rs, without GPUI).
//!
//! `crate::mcp` is the transport (local HTTP server, JSON-RPC); calls come
//! here through a channel and are answered from the tools below, which act
//! through `Core`. Plugin code can use the same tools with [`call`].
//!
//! Songs travel between tools as a `ref` (the song key); every song an
//! answer mentions is remembered so a later call can use its ref.

use crate::controller::Core;
use crate::mcp::McpRequest;
use futures::StreamExt;
use glyph_core::config::{McpMode, ShuffleStyle};
use glyph_core::queue::ShuffleMode;
use glyph_core::RepeatMode;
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
    let Some(b) = core.backend() else { return Vec::new() };
    let mut found: Vec<Track> = Vec::new();
    let mut stream = b.search(query);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, stream.next()).await {
            Ok(Some(SearchEvent::Results { tracks, .. })) => {
                for t in tracks {
                    if !found.iter().any(|x| x.source == t.source && x.id == t.id) {
                        found.push(t);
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
    found.sort_by(|a, b| {
        glyph_core::taste::score(b, &plain, &taste).partial_cmp(&glyph_core::taste::score(a, &plain, &taste)).unwrap_or(std::cmp::Ordering::Equal)
    });
    found.truncate(limit.max(1));
    found
}

/// The song of a call: its `ref`, else the best hit for `query`.
async fn song(core: &Core, args: &Value) -> Option<Track> {
    if let Some(t) = args["ref"].as_str().and_then(|r| find_ref(core, r)) {
        return Some(t);
    }
    let q = args["query"].as_str().map(str::trim).filter(|q| !q.is_empty())?;
    search(core, q, 1).await.into_iter().next()
}

fn is_playing(core: &Core) -> bool {
    core.player_state().is_some_and(|s| matches!(s.status, glyph_audio::Status::Playing))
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

fn shuffle_tracks(tracks: &mut [Track]) {
    let mut s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64).max(1);
    for i in (1..tracks.len()).rev() {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let j = (s as usize) % (i + 1);
        tracks.swap(i, j);
    }
}

enum ResolvedDevice {
    Local,
    Account(glyph_protocol::playback::Output),
    Network { id: String, name: String, protocol: String },
}

fn device_entry_json(core: &Core, o: &glyph_protocol::playback::Output, selected: Option<&str>) -> Value {
    json!({
        "id": o.device.id,
        "name": o.device.name,
        "platform": o.device.platform,
        "current": o.device.current,
        "online": o.online,
        "available": o.online && o.state.available,
        "selected": selected == Some(o.device.id.as_str()),
        "playing": o.online && o.state.playing,
        "volume": (o.state.volume * 100.0).round(),
        "song": o.state.track.as_ref().map(|t| track_json(core, t)),
        "last_seen": o.device.last_seen,
        "location": o.device.approximate_location,
    })
}

fn resolve_device(core: &Core, query: &str) -> Result<ResolvedDevice, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("device is empty".into());
    }
    let ql = q.to_lowercase();
    if matches!(ql.as_str(), "local" | "this" | "this_computer" | "here") {
        return Ok(ResolvedDevice::Local);
    }
    let (outputs, _) = crate::account::outputs_snapshot(core);
    if let Some(o) = outputs.iter().find(|o| o.device.id == q) {
        return Ok(if o.device.current { ResolvedDevice::Local } else { ResolvedDevice::Account(o.clone()) });
    }
    let all_devs = crate::jam::devices_json(core);
    let net: Vec<(String, String, String)> = all_devs
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| !matches!(d["kind"].as_str(), Some("this") | Some("account")))
        .filter_map(|d| Some((d["id"].as_str()?.to_string(), d["name"].as_str()?.to_string(), d["protocol"].as_str().unwrap_or("").to_string())))
        .collect();
    if let Some((id, name, protocol)) = net.iter().find(|(id, _, _)| id == q).cloned() {
        return Ok(ResolvedDevice::Network { id, name, protocol });
    }
    let mut matches: Vec<ResolvedDevice> = outputs
        .iter()
        .filter(|o| o.device.name.eq_ignore_ascii_case(q))
        .map(|o| if o.device.current { ResolvedDevice::Local } else { ResolvedDevice::Account(o.clone()) })
        .collect();
    matches.extend(net.iter().filter(|(_, n, _)| n.eq_ignore_ascii_case(q)).cloned().map(|(id, name, protocol)| ResolvedDevice::Network { id, name, protocol }));
    if matches.is_empty() {
        matches = outputs
            .iter()
            .filter(|o| o.device.name.to_lowercase().contains(&ql))
            .map(|o| if o.device.current { ResolvedDevice::Local } else { ResolvedDevice::Account(o.clone()) })
            .collect();
        matches.extend(
            net.iter()
                .filter(|(_, n, _)| n.to_lowercase().contains(&ql))
                .cloned()
                .map(|(id, name, protocol)| ResolvedDevice::Network { id, name, protocol }),
        );
    }
    match matches.len() {
        1 => Ok(matches.into_iter().next().unwrap()),
        0 => {
            let names: Vec<String> = outputs.iter().map(|o| o.device.name.clone()).chain(net.iter().map(|(_, n, _)| n.clone())).collect();
            if names.is_empty() {
                Err(format!("No device \"{q}\" found (no signed-in account devices or network devices available)."))
            } else {
                Err(format!("No device \"{q}\" found. Available: {}.", names.join(", ")))
            }
        }
        _ => {
            let desc: Vec<String> = matches
                .iter()
                .map(|d| match d {
                    ResolvedDevice::Local => "This device (local)".into(),
                    ResolvedDevice::Account(o) => format!("{} ({})", o.device.name, o.device.id),
                    ResolvedDevice::Network { id, name, .. } => format!("{name} ({id})"),
                })
                .collect();
            Err(format!("Multiple devices match \"{q}\": {}. Use the device id.", desc.join(", ")))
        }
    }
}

async fn resolve_play_tracks(core: &Arc<Core>, args: &Value) -> Result<(Vec<Track>, Option<String>), String> {
    if let Some(id) = args["playlist_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let Some((title, tracks)) = list_of(core, id) else {
            return Err(format!("No playlist {id}."));
        };
        if tracks.is_empty() {
            return Err("The playlist is empty.".into());
        }
        return Ok((tracks, Some(title)));
    }
    if let Some(artist) = args["artist"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let songs: Vec<Track> = search(core, artist, 40)
            .await
            .into_iter()
            .filter(|t| glyph_core::dedupe::by_artist(&t.artist, artist))
            .collect();
        if songs.is_empty() {
            return Err(format!("No songs by {artist} found."));
        }
        return Ok((songs, Some(artist.to_string())));
    }
    match song(core, args).await {
        Some(t) => Ok((vec![t], None)),
        None => Err("Give ref, query, artist, or playlist_id.".into()),
    }
}

async fn send_remote_transfer(core: &Arc<Core>, target: &glyph_protocol::playback::Output, tracks: Vec<Track>) -> Result<(), String> {
    use glyph_protocol::playback::{Command, Send as PlaySend};
    let Some(b) = core.backend() else {
        return Err("Glyph is still starting; try again in a moment.".into());
    };
    let send = PlaySend {
        request_id: None,
        target: target.device.id.clone(),
        command: Command::Transfer { tracks, index: 0, position_ms: 0, playing: true },
    };
    if target.state.acknowledgements {
        match tokio::time::timeout(Duration::from_secs(18), b.playback_command(send)).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(e.to_string()),
            Err(_) => Err(format!("{} did not confirm playback in time.", target.device.name)),
        }
    } else {
        let rx = b.playback_send(send);
        match tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(10))).await {
            Ok(Ok(Ok(()))) => Ok(()),
            Ok(Ok(Err(e))) => Err(e.to_string()),
            _ => Err(format!("Could not send playback command to {}.", target.device.name)),
        }
    }
}

/// This device's id in the account (`None` when signed out).
fn this_device_id(core: &Core) -> Option<String> {
    core.backend().and_then(|b| b.account()).map(|a| a.device_id)
}

/// Songs a download call names: a song (`ref` / `query`), a playlist
/// (`playlist_id`) or an album (`album` + `artist`); with what they are.
async fn songs_for(core: &Arc<Core>, args: &Value) -> Result<(Vec<Track>, String), String> {
    if let Some(id) = args["playlist_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let Some((title, tracks)) = list_of(core, id) else { return Err(format!("No playlist {id}.")) };
        if tracks.is_empty() {
            return Err("The playlist is empty.".into());
        }
        return Ok((tracks, title));
    }
    if let (Some(title), Some(artist)) = (
        args["album"].as_str().map(str::trim).filter(|s| !s.is_empty()),
        args["artist"].as_str().map(str::trim).filter(|s| !s.is_empty()),
    ) {
        return match crate::commands::album(core, title.to_string(), artist.to_string()).await {
            Ok(t) if !t.is_empty() => Ok((t, format!("{title} by {artist}"))),
            _ => Err(format!("No album \"{title}\" by {artist} found.")),
        };
    }
    match song(core, args).await {
        Some(t) => {
            let what = format!("{} - {}", t.artist, t.title);
            Ok((vec![t], what))
        }
        None => Err("Give ref, query, playlist_id, or album + artist.".into()),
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

/// A picture an assistant sends for a playlist cover, as the data URL
/// `storage::playlist_set_cover` takes; checked the same way first.
fn checked_cover(input: &str) -> Result<String, String> {
    let b64 = match input.split_once(";base64,") {
        Some((head, b64)) if head.starts_with("data:image/") => b64,
        Some(_) => return Err("cover must be a picture (data:image/...;base64,...).".into()),
        None => input,
    };
    let bytes = crate::account::b64_decode(b64.trim()).ok_or("cover is not valid base64.")?;
    if bytes.len() > 512 * 1024 {
        return Err("The picture is larger than 512 KB.".into());
    }
    match image::load_from_memory(&bytes) {
        Ok(img) if img.width() <= 1024 && img.height() <= 1024 => {}
        Ok(_) => return Err("The picture is larger than 1024x1024.".into()),
        Err(_) => return Err("The picture could not be read (use PNG, JPEG or WebP).".into()),
    }
    Ok(format!("data:image/png;base64,{}", b64.trim()))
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
        "now_playing" => {
            let cur = core.st().current.clone();
            let song = cur.map(|t| track_json(core, &t));
            let p = core.player_dto();
            let (queue_length, from) = {
                let st = core.st();
                (st.queue.upcoming().len(), st.context.clone())
            };
            ok(json!({
                "song": song,
                "playing": is_playing(core),
                "loading": p.status == "loading",
                "position_s": p.position as u64,
                "duration_s": p.duration.map(|d| d as u64),
                "volume": (p.volume * 100.0).round(),
                "shuffle": p.shuffle,
                "repeat": p.repeat,
                "queue_length": queue_length,
                "playing_from": from,
            }))
        }
        "play" => {
            if !is_playing(core) {
                core.toggle_play();
            }
            ok(json!("Playing."))
        }
        "pause" => {
            if is_playing(core) {
                core.toggle_play();
            }
            ok(json!("Paused."))
        }
        "toggle_play" => {
            core.toggle_play();
            ok(json!("Toggled."))
        }
        "next" => {
            core.next(false);
            ok(json!("Skipped."))
        }
        "previous" => {
            core.previous();
            ok(json!("Back to the previous song."))
        }
        "seek" => {
            let s = args["seconds"].as_f64().unwrap_or(0.0).max(0.0);
            core.seek(s);
            ok(json!(format!("At {s:.0} s.")))
        }
        "set_volume" => {
            let v = args["volume"].as_f64().unwrap_or(50.0).clamp(0.0, 100.0);
            core.set_volume((v / 100.0) as f32);
            ok(json!(format!("Volume {v:.0} %.")))
        }
        "set_shuffle" => {
            let on = args["on"].as_bool().unwrap_or(true);
            let style = match args["style"].as_str() {
                Some("random") => Some(ShuffleStyle::Random),
                Some("smart") => Some(ShuffleStyle::Smart),
                _ => None,
            };
            if let Some(style) = style {
                {
                    let mut st = core.st();
                    st.config.playback.shuffle = style;
                    let recent: Vec<String> = st.library.recent_tracks().map(key).collect();
                    st.queue.set_recent(recent);
                    st.queue.set_shuffle_mode(match style {
                        ShuffleStyle::Smart => ShuffleMode::Smart,
                        ShuffleStyle::Random => ShuffleMode::Random,
                    });
                }
                core.config_changed();
                core.emit_queue();
            }
            core.set_shuffle(on);
            ok(json!(if on { "Shuffle on." } else { "Shuffle off." }))
        }
        "set_repeat" => {
            let mode = match args["mode"].as_str() {
                Some("all") => RepeatMode::All,
                Some("one") => RepeatMode::One,
                _ => RepeatMode::Off,
            };
            core.set_repeat(crate::dto::repeat_name(mode));
            ok(json!("Repeat set."))
        }
        "search" => {
            let q = args["query"].as_str().unwrap_or("").trim().to_string();
            if q.is_empty() {
                return fail("query is empty");
            }
            let limit = args["limit"].as_u64().unwrap_or(10).clamp(1, 50) as usize;
            let found = search(core, &q, limit).await;
            ok(json!({ "songs": tracks_json(core, &found) }))
        }
        "play_song" => match song(core, args).await {
            Some(t) => {
                let v = track_json(core, &t);
                core.play_list(vec![t], 0, None);
                ok(json!({ "playing": v }))
            }
            None => fail("No such song (give a ref from another answer, or a query)."),
        },
        "play_artist" => {
            let name = args["name"].as_str().unwrap_or("").trim().to_string();
            if name.is_empty() {
                return fail("name is empty");
            }
            let shuffle = args["shuffle"].as_bool().unwrap_or(false);
            let songs: Vec<Track> = search(core, &name, 40).await.into_iter().filter(|t| glyph_core::dedupe::by_artist(&t.artist, &name)).collect();
            if songs.is_empty() {
                return fail(format!("No songs by {name} found."));
            }
            let n = songs.len();
            play_all(core, songs, shuffle, Some(name.clone()));
            ok(json!(format!("Playing {n} songs by {name}.")))
        }
        "queue_add" => {
            let next = args["next"].as_bool().unwrap_or(false);
            match song(core, args).await {
                Some(t) => {
                    let v = track_json(core, &t);
                    core.queue_add(vec![t], next);
                    ok(json!({ "queued": v, "next": next }))
                }
                None => fail("No such song (give a ref from another answer, or a query)."),
            }
        }
        "get_queue" => {
            let (up, manual, from) = {
                let st = core.st();
                (st.queue.upcoming().into_iter().cloned().collect::<Vec<Track>>(), st.queue.manual_len(), st.context.clone())
            };
            let m = manual.min(up.len());
            let first = tracks_json(core, &up[..m]);
            let rest = tracks_json(core, &up[m..up.len().min(m + 50)]);
            ok(json!({ "up_next": first, "next_from": from, "later": rest, "total": up.len() }))
        }
        "queue_remove" => {
            let i = args["index"].as_u64().unwrap_or(u64::MAX) as usize;
            let (first, len) = {
                let st = core.st();
                (st.queue.history().len() + usize::from(st.queue.current().is_some()), st.queue.upcoming().len())
            };
            if i >= len {
                return fail(format!("Queue index {i} out of range ({len} upcoming songs)."));
            }
            core.queue_remove(first + i);
            ok(json!({ "removed_index": i }))
        }
        "queue_move" => {
            let from = args["from"].as_u64().unwrap_or(u64::MAX) as usize;
            let to = args["to"].as_u64().unwrap_or(u64::MAX) as usize;
            let (first, len) = {
                let st = core.st();
                (st.queue.history().len() + usize::from(st.queue.current().is_some()), st.queue.upcoming().len())
            };
            if from >= len || to >= len {
                return fail(format!("Queue index out of range ({len} upcoming songs)."));
            }
            core.queue_move(first + from, first + to);
            ok(json!({ "from": from, "to": to }))
        }
        "queue_jump" => {
            let i = args["index"].as_u64().unwrap_or(u64::MAX) as usize;
            let (first, track, len) = {
                let st = core.st();
                let up = st.queue.upcoming();
                let len = up.len();
                let track = up.get(i).map(|t| (*t).clone());
                (st.queue.history().len() + usize::from(st.queue.current().is_some()), track, len)
            };
            let Some(track) = track else {
                return fail(format!("Queue index {i} out of range ({len} upcoming songs)."));
            };
            core.queue_jump(first + i);
            ok(json!({ "playing": track_json(core, &track), "index": i }))
        }
        "queue_clear" => {
            let cleared = core.st().queue.upcoming().len();
            core.queue_clear();
            ok(json!({ "cleared": cleared }))
        }
        "start_radio" => {
            if let Some(id) = args["playlist_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if id == "recent" {
                    let (title, seeds) = list_of(core, id).unwrap_or_else(|| ("Recent".into(), Vec::new()));
                    if seeds.is_empty() {
                        return fail("No recently played songs to base radio on.");
                    }
                    crate::discover::start_radio_tracks(core, seeds, title.clone());
                    return ok(json!({ "started": true, "from": title }));
                }
                let list = if id == "liked" {
                    glyph_core::ListKey::Liked
                } else {
                    if core.st().library.playlist(id).is_none() {
                        return fail(format!("No playlist {id}."));
                    }
                    glyph_core::ListKey::Playlist { id: id.to_string() }
                };
                let title = list_of(core, id).map_or_else(|| id.to_string(), |(t, _)| t);
                crate::discover::start_list_radio(core, &list);
                ok(json!({ "started": true, "from": title }))
            } else if let Some(artist) = args["artist"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                let mut seeds: Vec<Track> = {
                    let st = core.st();
                    st.library
                        .liked
                        .iter()
                        .chain(st.library.recent_tracks())
                        .filter(|t| glyph_core::dedupe::by_artist(&t.artist, artist))
                        .take(5)
                        .cloned()
                        .collect()
                };
                if seeds.is_empty() {
                    seeds = search(core, artist, 10)
                        .await
                        .into_iter()
                        .filter(|t| glyph_core::dedupe::by_artist(&t.artist, artist))
                        .take(5)
                        .collect();
                }
                if seeds.is_empty() {
                    return fail(format!("No songs by {artist} found to start radio."));
                }
                crate::discover::start_radio_tracks(core, seeds, artist.to_string());
                ok(json!({ "started": true, "from": artist }))
            } else if args["ref"].as_str().is_some() || args["query"].as_str().is_some() {
                match song(core, args).await {
                    Some(t) => {
                        let v = track_json(core, &t);
                        let title = t.title.clone();
                        crate::discover::start_radio_tracks(core, vec![t], title);
                        ok(json!({ "started": true, "seed": v }))
                    }
                    None => fail("No such song (give a ref from another answer, or a query)."),
                }
            } else if let Some(cur) = core.st().current.clone() {
                let v = track_json(core, &cur);
                let title = cur.title.clone();
                crate::discover::start_radio_tracks(core, vec![cur], title);
                ok(json!({ "started": true, "seed": v }))
            } else {
                fail("Nothing is playing and no ref, query, artist, or playlist_id was given.")
            }
        }
        "sleep_timer" => {
            let off = args["off"].as_bool() == Some(true) || args["minutes"].as_u64() == Some(0);
            if off {
                crate::discover::set_sleep_timer(core, None, false);
            } else if args["end_of_song"].as_bool() == Some(true) {
                crate::discover::set_sleep_timer(core, None, true);
            } else if let Some(mins) = args["minutes"].as_u64() {
                crate::discover::set_sleep_timer(core, Some((mins as u32).clamp(1, 480)), false);
            }
            ok(crate::discover::sleep_status(core))
        }
        "recent_songs" => {
            let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
            let songs: Vec<Track> = core.st().library.recent_tracks().take(limit).cloned().collect();
            ok(json!({ "songs": tracks_json(core, &songs) }))
        }
        "list_devices" => {
            let (outputs, selected) = crate::account::outputs_snapshot(core);
            let all = crate::jam::devices_json(core);
            let account_devices: Vec<Value> = outputs.iter().map(|o| device_entry_json(core, o, selected.as_deref())).collect();
            let network_devices: Vec<Value> = all
                .as_array()
                .into_iter()
                .flatten()
                .filter(|d| !matches!(d["kind"].as_str(), Some("this") | Some("account")))
                .cloned()
                .collect();
            let active_output = all
                .as_array()
                .and_then(|arr| arr.iter().find(|d| d["active"].as_bool() == Some(true)).cloned())
                .unwrap_or_else(|| json!({ "id": "this", "name": "This computer", "kind": "this", "active": true }));
            let signed_in = core.backend().is_some_and(|b| b.account().is_some());
            ok(json!({
                "signed_in": signed_in,
                "active_output": active_output,
                "account_devices": account_devices,
                "network_devices": network_devices,
            }))
        }
        "play_on_device" => {
            let target_q = args["device"].as_str().unwrap_or("");
            let target = match resolve_device(core, target_q) {
                Ok(t) => t,
                Err(e) => return fail(e),
            };
            if let ResolvedDevice::Account(ref o) = target {
                if !o.online {
                    return fail(format!("{} is currently offline.", o.device.name));
                }
                if !o.state.available {
                    return fail(format!("{} is currently busy or in a Jam.", o.device.name));
                }
            }
            let (mut tracks, context) = match resolve_play_tracks(core, args).await {
                Ok(r) => r,
                Err(e) => return fail(e),
            };
            let shuffle = args["shuffle"].as_bool().unwrap_or(false);
            let control = args["control"].as_bool().unwrap_or(false);
            match target {
                ResolvedDevice::Local => {
                    crate::account::release_output(core);
                    crate::jam::use_local_output(core);
                    let first = track_json(core, &tracks[0]);
                    let count = tracks.len();
                    play_all(core, tracks, shuffle, context);
                    ok(json!({ "device": { "id": "this", "name": "This computer", "kind": "local" }, "playing": first, "count": count }))
                }
                ResolvedDevice::Network { id, name, protocol } => {
                    if let Err(e) = crate::jam::select_output_id(core, id.clone()) {
                        return fail(format!("Could not select {name}: {e}"));
                    }
                    let first = track_json(core, &tracks[0]);
                    let count = tracks.len();
                    play_all(core, tracks, shuffle, context);
                    ok(json!({ "device": { "id": id, "name": name, "kind": "network", "protocol": protocol }, "playing": first, "count": count }))
                }
                ResolvedDevice::Account(o) => {
                    if shuffle && tracks.len() > 1 {
                        shuffle_tracks(&mut tracks);
                    }
                    tracks.truncate(100);
                    let first = track_json(core, &tracks[0]);
                    let count = tracks.len();
                    if let Err(e) = send_remote_transfer(core, &o, tracks).await {
                        return fail(e);
                    }
                    if control {
                        crate::account::select_output_now(core, o.device.id.clone());
                    }
                    ok(json!({
                        "device": { "id": o.device.id, "name": o.device.name, "platform": o.device.platform, "kind": "account" },
                        "playing": first,
                        "count": count,
                        "controlling": control,
                    }))
                }
            }
        }
        "select_device" => {
            let target_q = args["device"].as_str().unwrap_or("");
            let target = match resolve_device(core, target_q) {
                Ok(t) => t,
                Err(e) => return fail(e),
            };
            match target {
                ResolvedDevice::Local => match crate::jam::use_local_output_now(core) {
                    Ok(_) => ok(json!({ "device": { "id": "this", "name": "This computer", "kind": "local" } })),
                    Err(e) => fail(e),
                },
                ResolvedDevice::Account(o) => {
                    if !o.online {
                        return fail(format!("{} is currently offline.", o.device.name));
                    }
                    if !o.state.available {
                        return fail(format!("{} is currently busy or in a Jam.", o.device.name));
                    }
                    match crate::jam::select_output_id(core, o.device.id.clone()) {
                        Ok(_) => ok(json!({ "device": { "id": o.device.id, "name": o.device.name, "platform": o.device.platform, "kind": "account" } })),
                        Err(e) => fail(e),
                    }
                }
                ResolvedDevice::Network { id, name, protocol } => match crate::jam::select_output_id(core, id.clone()) {
                    Ok(_) => ok(json!({ "device": { "id": id, "name": name, "protocol": protocol, "kind": "network" } })),
                    Err(e) => fail(e),
                },
            }
        }
        "list_followed" => {
            let artists: Vec<String> = core.st().library.followed.iter().map(|f| f.name.clone()).collect();
            ok(json!({ "artists": artists }))
        }
        "follow_artist" => {
            let name = args["name"].as_str().unwrap_or("").trim().to_string();
            if name.is_empty() {
                return fail("name is empty");
            }
            let want = args["follow"].as_bool().unwrap_or(true);
            crate::commands::set_follow(core, name.clone(), want);
            ok(json!({ "artist": name, "following": want }))
        }
        "list_playlists" => {
            let st = core.st();
            let mut v = vec![json!({ "id": "liked", "name": crate::i18n::tr(core, "library.liked"), "songs": st.library.liked.len() })];
            v.extend(st.library.playlists.iter().map(|p| json!({ "id": p.id, "name": p.name, "songs": p.tracks.len() })));
            ok(json!({ "playlists": v }))
        }
        "get_playlist" | "play_playlist" => {
            let id = args["id"].as_str().unwrap_or("");
            let Some((title, tracks)) = list_of(core, id) else { return fail(format!("No playlist {id}.")) };
            if name == "get_playlist" {
                let songs = tracks_json(core, &tracks[..tracks.len().min(500)]);
                ok(json!({ "id": id, "name": title, "songs": songs, "total": tracks.len() }))
            } else if tracks.is_empty() {
                fail("The playlist is empty.")
            } else {
                play_all(core, tracks, args["shuffle"].as_bool().unwrap_or(false), Some(title.clone()));
                ok(json!(format!("Playing {title}.")))
            }
        }
        "create_playlist" => {
            let name = glyph_core::library::clean_playlist_name(args["name"].as_str().unwrap_or(""));
            if name.is_empty() {
                return fail("name is empty");
            }
            let songs = refs_of(core, args);
            let id = {
                let mut st = core.st();
                let p = st.library.create_playlist(&name);
                p.tracks = songs.clone();
                p.id.clone()
            };
            core.library_changed();
            ok(json!({ "id": id, "name": name, "songs": songs.len() }))
        }
        "rename_playlist" => {
            let id = args["id"].as_str().unwrap_or("").to_string();
            let name = glyph_core::library::clean_playlist_name(args["name"].as_str().unwrap_or(""));
            if core.st().library.playlist(&id).is_none() || name.is_empty() {
                return fail("No such playlist or empty name.");
            }
            if crate::commands::is_member_playlist(core, &id) {
                return fail("Only the owner of this shared playlist can rename it.");
            }
            core.st().library.rename_playlist(&id, &name);
            core.library_changed();
            ok(json!({ "id": id, "name": name }))
        }
        "delete_playlist" => {
            let id = args["id"].as_str().unwrap_or("").to_string();
            if core.st().library.playlist(&id).is_none() {
                return fail("No such playlist.");
            }
            if crate::commands::is_member_playlist(core, &id) {
                // A shared playlist of someone else: leave it.
                crate::commands::playlist_delete(core, id);
                return ok(json!("Left the shared playlist."));
            }
            core.st().library.delete_playlist(&id);
            core.library_changed();
            ok(json!("Deleted."))
        }
        "add_to_playlist" => {
            let id = args["id"].as_str().unwrap_or("").to_string();
            if core.st().library.playlist(&id).is_none() {
                return fail("No such playlist.");
            }
            let songs = refs_of(core, args);
            if songs.is_empty() {
                return fail("No known song refs given.");
            }
            let n = if crate::commands::is_member_playlist(core, &id) {
                crate::commands::playlist_add(core, id.clone(), songs)
            } else {
                let n = {
                    let mut st = core.st();
                    songs.into_iter().filter(|t| st.library.add_to_playlist(&id, t.clone())).count()
                };
                core.library_changed();
                n
            };
            ok(json!(format!("Added {n} songs.")))
        }
        "remove_from_playlist" => {
            let id = args["id"].as_str().unwrap_or("").to_string();
            let i = args["index"].as_u64().unwrap_or(u64::MAX) as usize;
            if core.st().library.playlist(&id).is_none_or(|p| i >= p.tracks.len()) {
                return fail("No such playlist or index.");
            }
            crate::commands::playlist_remove(core, id, i);
            ok(json!("Removed."))
        }
        "like" | "unlike" => {
            let want = name == "like";
            let t = match args["ref"].as_str() {
                Some(r) => find_ref(core, r),
                None => core.st().current.clone(),
            };
            let Some(t) = t else { return fail("No such song.") };
            {
                let mut st = core.st();
                if st.library.is_liked(&t) != want {
                    st.library.toggle_like(&t);
                }
            }
            core.library_changed();
            ok(json!({ "song": track_json(core, &t), "liked": want }))
        }
        "get_lyrics" => {
            let Some(t) = core.st().current.clone() else { return fail("Nothing is playing.") };
            let Some(b) = core.backend() else { return fail("Glyph is still starting; try again in a moment.") };
            // `timed`: LRC with [mm:ss.xx] line and <mm:ss.xx> word stamps.
            let timed = args["timed"].as_bool().unwrap_or(false);
            let as_text = |l: &glyph_core::lyrics::Lyrics| {
                if timed && l.is_synced() {
                    l.to_lrc()
                } else if l.synced.is_empty() {
                    l.plain.clone().unwrap_or_default()
                } else {
                    l.synced.iter().map(|x| x.text.clone()).collect::<Vec<_>>().join("
")
                }
            };
            let found = match b.lyrics(&t).await {
                Ok(Some(l)) => Some(l),
                _ => crate::plugins::first_lyrics(core),
            };
            match found {
                Some(l) => ok(json!({
                    "title": t.title, "artist": t.artist, "duration_ms": t.duration_ms,
                    "source": l.provider, "synced": l.is_synced(), "word_synced": l.has_word_sync(),
                    "lyrics": as_text(&l),
                })),
                None => fail("No lyrics found for this song."),
            }
        }
        "set_lyrics" => {
            let text = args["lyrics"].as_str().unwrap_or("").trim().to_string();
            if text.is_empty() {
                return fail("`lyrics` is empty.");
            }
            if text.len() > 128 * 1024 || text.lines().count() > 2000 || text.lines().any(|l| l.len() > 4000) {
                return fail("Lyrics are too long (at most 128 KiB, 2000 lines).");
            }
            let t = match args["ref"].as_str() {
                Some(r) => find_ref(core, r),
                None => core.st().current.clone(),
            };
            let Some(t) = t else { return fail("No such song (nothing is playing and no valid ref).") };
            let Some(b) = core.backend() else { return fail("Glyph is still starting; try again in a moment.") };
            let mut l = glyph_core::lyrics::Lyrics::from_user_text(&text);
            if l.synced.iter().any(|x| x.time_ms > 24 * 3600 * 1000) {
                return fail("A timestamp is out of range.");
            }
            l.provider = "AI".into();
            l.source_id = "ai".into();
            b.pin_lyrics(&t, &l);
            let ui_key = format!("{}|{}", t.title.trim().to_lowercase(), t.artist.trim().to_lowercase());
            let offset = core.st().library.lyrics_offset(&t);
            core.emit("lyrics", json!({ "key": ui_key, "lyrics": crate::dto::lyrics(&l, offset), "loading": false }));
            ok(json!({
                "song": track_json(core, &t),
                "lines": if l.is_synced() { l.synced.len() } else { l.plain.as_deref().map_or(0, |p| p.lines().count()) },
                "synced": l.is_synced(),
                "word_synced": l.has_word_sync(),
            }))
        }
        "listening_stats" => {
            use glyph_core::stats::{self, Range};
            if !core.st().config.stats.enabled {
                return fail("Listening statistics are turned off (Settings › Playback › Content).");
            }
            let range = match args["range"].as_str() {
                Some("last_month") => Range::LastMonth,
                Some("year") => Range::Year,
                Some("all") => Range::All,
                _ => Range::ThisMonth,
            };
            let s = core.st().library.stats.summary(range, stats::When::now());
            let artists: Vec<Value> = stats::top_artists(&s, 10).into_iter().map(|(n, a)| json!({ "artist": n, "minutes": a.ms / 60_000, "plays": a.plays })).collect();
            let songs: Vec<Value> = stats::top_tracks(&s, 10).into_iter().map(|x| json!({ "title": x.track.title, "artist": x.track.artist, "minutes": x.ms / 60_000, "plays": x.plays })).collect();
            ok(json!({ "minutes": s.ms / 60_000, "plays": s.plays, "skips": s.skips, "top_artists": artists, "top_songs": songs }))
        }
        "get_settings" => {
            let installed = core.plugins().as_deref().map(crate::plugins::installed_theme_ids).unwrap_or_default();
            let backgrounds = background_ids(core);
            let cfg = core.st().config.clone();
            match settings_snapshot_from(&cfg, &installed, &backgrounds, args["section"].as_str()) {
                Ok(v) => ok(v),
                Err(e) => fail(e),
            }
        }
        "set_settings" => {
            let installed = core.plugins().as_deref().map(crate::plugins::installed_theme_ids).unwrap_or_default();
            let (mut cfg, prev_shuffle, prev_repeat) = {
                let st = core.st();
                (st.config.clone(), st.config.player.shuffle, st.config.player.repeat.clone())
            };
            let backgrounds = background_ids(core);
            let updated = match apply_settings_patch_with(&mut cfg, &installed, &backgrounds, args) {
                Ok(u) => u,
                Err(e) => return fail(e),
            };
            let new_shuffle = cfg.player.shuffle;
            let new_repeat = cfg.player.repeat.clone();
            if let Err(e) = crate::commands::commit_config(core, cfg.clone(), false).await {
                return fail(e);
            }
            if new_shuffle != prev_shuffle {
                crate::commands::set_shuffle(core, new_shuffle);
            }
            if new_repeat != prev_repeat {
                crate::commands::set_repeat(core, new_repeat);
            }
            let final_cfg = core.st().config.clone();
            match settings_snapshot_from(&final_cfg, &installed, &backgrounds, None) {
                Ok(mut v) => {
                    v["updated"] = json!(updated);
                    ok(v)
                }
                Err(e) => fail(e),
            }
        }
        // ---------------------------------------------------- downloads
        "list_downloads" => {
            let Some(b) = core.backend() else { return fail("Glyph is still starting; try again in a moment.") };
            let limit = args["limit"].as_u64().unwrap_or(100).clamp(1, 500) as usize;
            let saved = b.downloaded_tracks();
            let total = saved.len();
            let songs = tracks_json(core, &saved[..total.min(limit)]);
            let running: Vec<Value> = crate::storage::active_downloads(core)
                .into_iter()
                .map(|(t, p)| json!({ "song": track_json(core, &t), "progress": p }))
                .collect();
            let (outputs, _) = crate::account::outputs_snapshot(core);
            let waiting: Vec<Value> = crate::storage::waiting_device_downloads(core)
                .into_iter()
                .map(|(id, n)| {
                    let name = outputs.iter().find(|o| o.device.id == id).map(|o| o.device.name.clone());
                    json!({ "device_id": id, "device": name, "songs": n })
                })
                .collect();
            ok(json!({ "downloaded": songs, "total": total, "downloading": running, "waiting_for_devices": waiting }))
        }
        "download" => {
            let (tracks, what) = match songs_for(core, args).await {
                Ok(r) => r,
                Err(e) => return fail(e),
            };
            let n = tracks.len();
            crate::storage::download(core, tracks);
            ok(json!({ "downloading": n, "from": what, "note": "Progress: list_downloads." }))
        }
        "download_on_device" => {
            let target = match resolve_device(core, args["device"].as_str().unwrap_or("")) {
                Ok(t) => t,
                Err(e) => return fail(e),
            };
            let id = match target {
                ResolvedDevice::Account(o) => o.device.id,
                ResolvedDevice::Local => match this_device_id(core) {
                    Some(id) => id,
                    None => {
                        let (tracks, what) = match songs_for(core, args).await {
                            Ok(r) => r,
                            Err(e) => return fail(e),
                        };
                        let n = tracks.len();
                        crate::storage::download(core, tracks);
                        return ok(json!({ "device": "This device", "songs": n, "from": what, "started": true }));
                    }
                },
                ResolvedDevice::Network { name, .. } => {
                    return fail(format!("{name} is a speaker or player on the network; only devices signed in to the Glyph account can download."))
                }
            };
            let (tracks, what) = match songs_for(core, args).await {
                Ok(r) => r,
                Err(e) => return fail(e),
            };
            let n = tracks.len();
            match crate::storage::download_on_device(core, &id, tracks, true).await {
                Ok((crate::storage::DeviceDownloadOutcome::Started, name)) => {
                    ok(json!({ "device": name, "songs": n, "from": what, "started": true }))
                }
                Ok((crate::storage::DeviceDownloadOutcome::Waiting, name)) => ok(json!({
                    "device": name, "songs": n, "from": what, "started": false, "waiting": true,
                    "note": format!("{name} is offline or busy right now. The download waits in the account and starts as soon as {name} is online."),
                })),
                Err(e) => fail(e),
            }
        }
        "delete_download" => {
            let Some(b) = core.backend() else { return fail("Glyph is still starting; try again in a moment.") };
            let mut songs = refs_of(core, args);
            if let Some(id) = args["playlist_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                let Some((_, tracks)) = list_of(core, id) else { return fail(format!("No playlist {id}.")) };
                songs.extend(tracks);
            }
            if songs.is_empty() {
                return fail("Give `refs` (from list_downloads) or `playlist_id`.");
            }
            let mut removed = 0;
            for t in songs.into_iter().filter(|t| b.is_downloaded(t)) {
                if b.remove_download(&t) {
                    removed += 1;
                }
            }
            if removed > 0 {
                core.emit_library();
            }
            ok(json!({ "removed": removed }))
        }
        "cancel_download" => {
            let songs: Vec<Track> = if args["all"].as_bool() == Some(true) {
                crate::storage::active_downloads(core).into_iter().map(|(t, _)| t).collect()
            } else {
                refs_of(core, args)
            };
            if songs.is_empty() {
                return ok(json!({ "cancelled": 0 }));
            }
            let n = songs.len();
            crate::storage::download_cancel(core, songs);
            ok(json!({ "cancelled": n }))
        }
        "set_auto_download" => {
            let id = args["playlist_id"].as_str().unwrap_or("").trim().to_string();
            let Some(on) = args["on"].as_bool() else { return fail("on is missing") };
            if id == "liked" {
                crate::storage::liked_auto_download(core, on);
                if on {
                    let liked = core.st().library.liked.clone();
                    crate::storage::download_tracks(core, liked, true);
                }
            } else if core.st().library.playlist(&id).is_some() {
                crate::storage::playlist_auto_download(core, id.clone(), on);
            } else {
                return fail(format!("No playlist {id}."));
            }
            ok(json!({ "playlist_id": id, "auto_download": on }))
        }
        // ---------------------------------------------------------- jam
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
        // ------------------------------------------------ eq presets
        "list_eq_presets" => {
            let a = core.st().config.audio.clone();
            let builtin: Vec<Value> = glyph_core::eq::BUILTIN_PRESETS.iter().map(|(k, g)| json!({ "key": k, "gains": g })).collect();
            let own: Vec<Value> = a.eq_user_presets.iter().map(|p| json!({ "key": format!("user:{}", p.name), "name": p.name, "gains": p.gains() })).collect();
            ok(json!({ "enabled": a.eq_enabled, "current": a.eq_preset, "gains": glyph_core::eq::sanitize(&a.eq_gains), "builtin": builtin, "own": own }))
        }
        "save_eq_preset" => {
            let name = args["name"].as_str().unwrap_or("").trim().to_string();
            let mut cfg = core.st().config.clone();
            let gains = match args.get("gains").filter(|g| !g.is_null()) {
                Some(g) => {
                    let Some(arr) = g.as_array().filter(|a| a.len() == glyph_core::eq::BANDS) else {
                        return fail(format!("gains must be {} numbers", glyph_core::eq::BANDS));
                    };
                    let mut raw = Vec::with_capacity(arr.len());
                    for (i, v) in arr.iter().enumerate() {
                        match parse_clamped_f32(v, &format!("gains[{i}]"), -glyph_core::eq::MAX_DB, glyph_core::eq::MAX_DB) {
                            Ok(x) => raw.push(x),
                            Err(e) => return fail(e),
                        }
                    }
                    glyph_core::eq::sanitize(&raw)
                }
                None => glyph_core::eq::sanitize(&cfg.audio.eq_gains),
            };
            let p = glyph_core::eq::EqPreset::new(&name, gains);
            if p.name.is_empty() {
                return fail("name is empty");
            }
            let a = &mut cfg.audio;
            match a.eq_user_presets.iter_mut().find(|e| e.name.eq_ignore_ascii_case(&p.name)) {
                Some(e) => *e = p.clone(),
                None => a.eq_user_presets.push(p.clone()),
            }
            a.eq_enabled = true;
            a.eq_preset = format!("user:{}", p.name);
            a.eq_gains = p.gains().to_vec();
            if let Err(e) = crate::commands::commit_config(core, cfg, true).await {
                return fail(e);
            }
            ok(json!({ "saved": p.name, "key": format!("user:{}", p.name), "gains": p.gains() }))
        }
        "delete_eq_preset" => {
            let name = args["name"].as_str().unwrap_or("").trim().trim_start_matches("user:").to_string();
            let mut cfg = core.st().config.clone();
            let before = cfg.audio.eq_user_presets.len();
            cfg.audio.eq_user_presets.retain(|p| !p.name.eq_ignore_ascii_case(&name));
            if cfg.audio.eq_user_presets.len() == before {
                return fail(format!("No own preset \"{name}\"; see list_eq_presets."));
            }
            if cfg.audio.eq_preset.strip_prefix("user:").is_some_and(|n| n.eq_ignore_ascii_case(&name)) {
                cfg.audio.eq_preset = "custom".into();
            }
            if let Err(e) = crate::commands::commit_config(core, cfg, true).await {
                return fail(e);
            }
            ok(json!({ "deleted": name }))
        }
        // ----------------------------------------------------- playlists
        "move_in_playlist" => {
            let id = args["id"].as_str().unwrap_or("").to_string();
            let from = args["from"].as_u64().unwrap_or(u64::MAX) as usize;
            let to = args["to"].as_u64().unwrap_or(u64::MAX) as usize;
            let len = match core.st().library.playlist(&id) {
                Some(p) => p.tracks.len(),
                None => return fail("No such playlist."),
            };
            if from >= len || to >= len {
                return fail(format!("Index out of range ({len} songs)."));
            }
            crate::commands::playlist_move(core, id.clone(), from, to);
            ok(json!({ "id": id, "from": from, "to": to }))
        }
        "set_playlist_details" => {
            let id = args["id"].as_str().unwrap_or("").to_string();
            if core.st().library.playlist(&id).is_none() {
                return fail("No such playlist (Liked Songs has no description or picture).");
            }
            if crate::commands::is_member_playlist(core, &id) {
                return fail("Only the owner of this shared playlist can change its details.");
            }
            let mut changed = Vec::new();
            if let Some(cover) = args["cover"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                let data = match checked_cover(cover) {
                    Ok(d) => d,
                    Err(e) => return fail(e),
                };
                if let Err(e) = crate::storage::playlist_set_cover(core, id.clone(), data) {
                    return fail(format!("The picture could not be saved: {e}"));
                }
                changed.push("cover");
            } else if args["remove_cover"].as_bool() == Some(true) {
                crate::storage::playlist_remove_cover(core, id.clone());
                changed.push("cover");
            }
            if let Some(text) = args["description"].as_str() {
                let text = glyph_core::library::clean_description(text);
                if let Some(p) = core.st().library.playlist_mut(&id) {
                    p.description = text;
                }
                core.library_changed();
                changed.push("description");
            }
            if changed.is_empty() {
                return fail("Give description, cover or remove_cover.");
            }
            let (description, has_cover) = {
                let st = core.st();
                let p = st.library.playlist(&id);
                (p.map(|p| p.description.clone()), p.is_some_and(|p| p.cover.is_some()))
            };
            ok(json!({ "id": id, "changed": changed, "description": description, "has_cover": has_cover }))
        }
        "copy_playlist" => {
            let id = args["id"].as_str().unwrap_or("");
            let Some((title, tracks)) = list_of(core, id) else { return fail(format!("No playlist {id}.")) };
            let name = args["name"].as_str().map(glyph_core::library::clean_playlist_name).filter(|n| !n.is_empty()).unwrap_or_else(|| {
                glyph_core::library::clean_playlist_name(&format!("{title} ({})", crate::i18n::tr(core, "playlist.copy_suffix")))
            });
            let n = tracks.len();
            let description = core.st().library.playlist(id).map(|p| p.description.clone()).unwrap_or_default();
            let new_id = crate::commands::playlist_create(core, name.clone(), tracks);
            if !description.is_empty() {
                if let Some(p) = core.st().library.playlist_mut(&new_id) {
                    p.description = description;
                }
                core.library_changed();
            }
            ok(json!({ "id": new_id, "name": name, "songs": n }))
        }
        "merge_playlists" => {
            let ids: Vec<String> = args["ids"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
            if ids.is_empty() {
                return fail("ids is empty");
            }
            let mut songs: Vec<Track> = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for id in &ids {
                let Some((_, tracks)) = list_of(core, id) else { return fail(format!("No playlist {id}.")) };
                songs.extend(tracks.into_iter().filter(|t| seen.insert(key(t))));
            }
            let into = args["into"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
            let (target, added) = match into {
                Some(target) => {
                    if core.st().library.playlist(&target).is_none() {
                        return fail(format!("No playlist {target} to merge into."));
                    }
                    let n = crate::commands::playlist_add(core, target.clone(), songs);
                    (target, n)
                }
                None => {
                    let name = glyph_core::library::clean_playlist_name(args["name"].as_str().unwrap_or(""));
                    if name.is_empty() {
                        return fail("Give `into` (a playlist id) or `name` for a new playlist.");
                    }
                    let n = songs.len();
                    (crate::commands::playlist_create(core, name, songs), n)
                }
            };
            let mut deleted = Vec::new();
            if args["delete_sources"].as_bool() == Some(true) {
                for id in ids.iter().filter(|id| **id != target && id.as_str() != "liked" && id.as_str() != "recent") {
                    crate::commands::playlist_delete(core, id.clone());
                    deleted.push(id.clone());
                }
            }
            ok(json!({ "into": target, "added": added, "deleted": deleted }))
        }
        "remove_duplicates" => {
            let id = args["id"].as_str().unwrap_or("").to_string();
            let dupes: Vec<usize> = {
                let st = core.st();
                let Some(p) = st.library.playlist(&id) else { return fail("No such playlist.") };
                let mut seen = std::collections::HashSet::new();
                p.tracks.iter().enumerate().filter(|(_, t)| !seen.insert(key(t))).map(|(i, _)| i).collect()
            };
            let n = dupes.len();
            crate::commands::playlist_remove_many(core, id.clone(), dupes);
            ok(json!({ "id": id, "removed": n }))
        }
        // ------------------------------------------------------- library
        "list_saved_albums" => {
            let albums: Vec<Value> = core
                .st()
                .library
                .saved_albums
                .iter()
                .filter_map(|l| match l {
                    glyph_core::ListKey::Album { title, artist, tracks } => Some(json!({ "album": title, "artist": artist, "songs": tracks.len() })),
                    _ => None,
                })
                .collect();
            ok(json!({ "albums": albums }))
        }
        "save_album" => {
            let (title, artist) = (args["album"].as_str().unwrap_or("").trim().to_string(), args["artist"].as_str().unwrap_or("").trim().to_string());
            if title.is_empty() || artist.is_empty() {
                return fail("album and artist are needed");
            }
            let save = args["save"].as_bool().unwrap_or(true);
            let tracks = if save {
                match crate::commands::album(core, title.clone(), artist.clone()).await {
                    Ok(t) if !t.is_empty() => t,
                    _ => return fail(format!("No album \"{title}\" by {artist} found.")),
                }
            } else {
                Vec::new()
            };
            crate::commands::save_album(core, glyph_core::ListKey::Album { title: title.clone(), artist: artist.clone(), tracks }, save);
            ok(json!({ "album": title, "artist": artist, "saved": save }))
        }
        "list_hidden_artists" => ok(json!({ "artists": core.st().library.hidden_artists.clone() })),
        "hide_artist" => {
            let name = args["name"].as_str().unwrap_or("").trim().to_string();
            if name.is_empty() {
                return fail("name is empty");
            }
            let hide = args["hide"].as_bool().unwrap_or(true);
            crate::commands::hide_artist(core, name.clone(), hide);
            ok(json!({ "artist": name, "hidden": hide }))
        }
        "clear_history" => {
            let what = args["what"].as_str().unwrap_or("all");
            let (played, searches) = match what {
                "played" => (true, false),
                "searches" => (false, true),
                "all" => (true, true),
                other => return fail(format!("Unknown `what` \"{other}\".")),
            };
            {
                let mut st = core.st();
                if played {
                    st.library.recent.clear();
                    st.library.recent_lists.clear();
                    st.library.recent_artists.clear();
                }
                if searches {
                    st.library.search_items.clear();
                }
            }
            core.library_changed();
            ok(json!({ "cleared": what }))
        }
        // ------------------------------------------------------ discover
        "get_recommendations" => {
            let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
            crate::commands::load_feeds(core).await;
            let (recs, trending, mixes) = {
                let st = core.st();
                (st.feeds.recs.clone(), st.feeds.trending.clone(), st.feeds.mixes.clone())
            };
            let mixes: Vec<Value> = mixes
                .iter()
                .take(10)
                .map(|m| json!({ "title": m.title, "subtitle": m.subtitle, "songs": tracks_json(core, &m.tracks[..m.tracks.len().min(limit)]) }))
                .collect();
            ok(json!({
                "recommended": tracks_json(core, &recs[..recs.len().min(limit)]),
                "popular_now": tracks_json(core, &trending[..trending.len().min(limit)]),
                "mixes": mixes,
            }))
        }
        "new_releases" => {
            let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
            if core.st().library.followed.is_empty() {
                return ok(json!({ "releases": [], "note": "The user follows no artists yet (follow_artist)." }));
            }
            crate::commands::load_feeds(core).await;
            let releases: Vec<Value> = core.st().feeds.new_releases.iter().take(limit).map(crate::dto::release).collect();
            ok(json!({ "releases": releases }))
        }
        "similar_artists" => {
            let name = args["artist"].as_str().unwrap_or("").trim().to_string();
            if name.is_empty() {
                return fail("artist is empty");
            }
            let page = match crate::commands::artist(core, name.clone(), Some(true)).await {
                Ok(v) => v,
                Err(e) => return fail(e),
            };
            let artists: Vec<Value> = page["similar_artists"]
                .as_array()
                .map(|a| a.iter().take(20).map(|x| x.get("name").cloned().unwrap_or_else(|| x.clone())).collect())
                .unwrap_or_default();
            let songs: Vec<Track> = serde_json::from_value(page["similar"].clone()).unwrap_or_default();
            ok(json!({ "artist": name, "similar_artists": artists, "similar_songs": tracks_json(core, &songs[..songs.len().min(15)]) }))
        }
        "get_album" | "play_album" => {
            let (title, artist) = (args["album"].as_str().unwrap_or("").trim().to_string(), args["artist"].as_str().unwrap_or("").trim().to_string());
            if title.is_empty() || artist.is_empty() {
                return fail("album and artist are needed");
            }
            let tracks = match crate::commands::album(core, title.clone(), artist.clone()).await {
                Ok(t) if !t.is_empty() => t,
                Ok(_) => return fail(format!("No album \"{title}\" by {artist} found.")),
                Err(e) => return fail(e),
            };
            if name == "get_album" {
                ok(json!({ "album": title, "artist": artist, "songs": tracks_json(core, &tracks) }))
            } else {
                let n = tracks.len();
                play_all(core, tracks, args["shuffle"].as_bool().unwrap_or(false), Some(title.clone()));
                ok(json!(format!("Playing {title} by {artist} ({n} songs).")))
            }
        }
        "set_radio" => {
            let Some(on) = args["on"].as_bool() else { return fail("on is missing") };
            crate::discover::set_radio(core, on);
            ok(json!({ "radio": on }))
        }
        // --------------------------------------------------------- share
        "share_link" => {
            let link = if let Some(id) = args["playlist_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                let list = match id {
                    "liked" => glyph_core::ListKey::Liked,
                    id if core.st().library.playlist(id).is_some() => glyph_core::ListKey::Playlist { id: id.to_string() },
                    _ => return fail(format!("No playlist {id}.")),
                };
                crate::discover::share(core, None, Some(list), Some(false)).await
            } else if let (Some(title), Some(artist)) = (
                args["album"].as_str().map(str::trim).filter(|s| !s.is_empty()),
                args["artist"].as_str().map(str::trim).filter(|s| !s.is_empty()),
            ) {
                let tracks = crate::commands::album(core, title.to_string(), artist.to_string()).await.unwrap_or_default();
                if tracks.is_empty() {
                    return fail(format!("No album \"{title}\" by {artist} found."));
                }
                let list = glyph_core::ListKey::Album { title: title.to_string(), artist: artist.to_string(), tracks };
                crate::discover::share(core, None, Some(list), Some(false)).await
            } else if args["ref"].as_str().is_some() || args["query"].as_str().is_some() {
                match song(core, args).await {
                    Some(t) => crate::discover::share(core, Some(t), None, Some(false)).await,
                    None => return fail("No such song (give a ref from another answer, or a query)."),
                }
            } else if let Some(artist) = args["artist"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                crate::discover::copy_artist_link(core, artist.to_string(), Some(false)).await
            } else {
                return fail("Give ref/query, playlist_id, album + artist, or artist.");
            };
            match link {
                Ok(l) if !l.is_empty() => ok(json!({ "link": l })),
                Ok(_) => fail("Glyph could not make a link for this."),
                Err(e) => fail(e),
            }
        }
        // ----------------------------------------------------------- app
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
        // ------------------------------------------------------- devices
        "rename_device" => {
            let new_name = args["name"].as_str().unwrap_or("").to_string();
            let id = match resolve_device(core, args["device"].as_str().unwrap_or("")) {
                Ok(ResolvedDevice::Account(o)) => o.device.id,
                Ok(ResolvedDevice::Local) => match this_device_id(core) {
                    Some(id) => id,
                    None => return fail("This device is not signed in to a Glyph account."),
                },
                Ok(ResolvedDevice::Network { name, .. }) => return fail(format!("{name} is a network speaker; only account devices can be renamed here.")),
                Err(e) => return fail(e),
            };
            match crate::account::account_rename_device(core, id.clone(), new_name).await {
                Ok(d) => ok(json!({ "id": id, "name": d["name"] })),
                Err(e) => fail(e),
            }
        }
        "list_plugins" => {
            let st = crate::plugins::plugins_state(core);
            let items: Vec<Value> = st["installed"].as_array().map(|v| v.iter().map(plugin_brief).collect()).unwrap_or_default();
            let theme = core.st().config.visuals.theme.clone();
            ok(json!({ "plugins": items, "theme": theme }))
        }
        "browse_plugins" => {
            let cat = match crate::plugins::plugins_catalog(core, None).await {
                Ok(c) => c,
                Err(e) => return fail(format!("The plugin marketplace could not be reached ({e}).")),
            };
            let installed = installed_ids(core);
            let q = args["query"].as_str().unwrap_or("").trim().to_lowercase();
            let kind = args["kind"].as_str().unwrap_or("any");
            let want = |l: &Value| {
                let k = l["kind"].as_str().unwrap_or("");
                let kind_ok = match kind {
                    "theme" => k == "theme",
                    "plugin" => k != "theme",
                    _ => true,
                };
                let text = format!("{} {} {} {}", l["id"], l["name"], l["author"], l["description"]).to_lowercase();
                kind_ok && (q.is_empty() || q.split_whitespace().all(|w| text.contains(w)))
            };
            let list = |key: &str| -> Vec<Value> {
                cat[key]
                    .as_array()
                    .map(|v| {
                        v.iter()
                            .filter(|l| want(l))
                            .take(40)
                            .map(|l| {
                                let mut b = plugin_brief(l);
                                b["installed"] = json!(l["id"].as_str().is_some_and(|id| installed.iter().any(|i| i == id)));
                                b["installable"] = l["installable"].clone();
                                b
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            ok(json!({ "checked": list("checked"), "community": list("community") }))
        }
        "install_plugin" => {
            let Some(id) = args["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) else { return fail("id is missing") };
            let cat = match crate::plugins::plugins_catalog(core, None).await {
                Ok(c) => c,
                Err(e) => return fail(format!("The plugin marketplace could not be reached ({e}).")),
            };
            let find = |key: &str| cat[key].as_array().and_then(|v| v.iter().find(|l| l["id"] == id)).cloned();
            // Only plugins Glyph checked: community ones need the user's own OK in the app.
            let Some(l) = find("checked") else {
                return fail(if find("community").is_some() {
                    format!("\"{id}\" is a community plugin that Glyph has not checked. Only the user can install it, in Glyph: Settings > Plugins.")
                } else {
                    format!("No plugin \"{id}\" in the marketplace; use browse_plugins.")
                });
            };
            if l["installable"] != "ok" {
                return fail(format!("\"{id}\" cannot be installed here ({}).", l["installable"].as_str().unwrap_or("broken")));
            }
            let repo = l["repo"].as_str().unwrap_or("").to_string();
            let path = l["path"].as_str().map(String::from);
            let rev = l["rev"].as_str().map(String::from);
            if let Err(e) = crate::plugins::plugin_install(core, id.to_string(), repo, path, rev).await {
                return fail(format!("Installing \"{id}\" failed: {e}"));
            }
            crate::plugins::plugin_enable(core, id.to_string(), true);
            let name = l["name"].as_str().unwrap_or(id).to_string();
            let mut applied = false;
            if l["kind"] == "theme" && args["apply"].as_bool().unwrap_or(true) {
                let themes = core.plugins().as_deref().map(crate::plugins::installed_theme_ids).unwrap_or_default();
                let mut cfg = core.st().config.clone();
                if apply_settings_patch_with(&mut cfg, &themes, &[], &json!({ "theme": format!("plugin:{id}") })).is_ok()
                    && crate::commands::commit_config(core, cfg, false).await.is_ok()
                {
                    applied = true;
                }
            }
            plugins_changed(core, "install", &name);
            let setup = l["setup"].as_array().filter(|v| !v.is_empty()).cloned();
            ok(json!({ "installed": id, "name": name, "kind": l["kind"], "theme_applied": applied, "needs_setup": setup }))
        }
        "check_own_plugin" => match own_package(args).await {
            Ok(pkg) => match crate::rt::spawn_blocking(move || pkg.check().map_err(|e| format!("{e:#}"))).await {
                Ok(Ok(r)) => ok(json!({ "ok": true, "plugin": crate::plugins::report_json(&r), "next": "install_own_plugin with the same input installs it." })),
                Ok(Err(e)) => fail(format!("Not ready to install: {e}")),
                Err(e) => fail(format!("Not ready to install: {e}")),
            },
            Err(e) => fail(e),
        },
        "install_own_plugin" => {
            let pkg = match own_package(args).await {
                Ok(p) => p,
                Err(e) => return fail(e),
            };
            let local_only = args["local_only"].as_bool().unwrap_or(false);
            let target_devices: Option<Vec<String>> = args["devices"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all")).map(String::from).collect::<Vec<_>>())
                .filter(|v| !v.is_empty());
            let theme = pkg.manifest.theme.is_some();
            let id = pkg.manifest.id.clone();
            if local_only {
                let mut st = core.st();
                if !st.config.plugins.local_only.contains(&id) {
                    st.config.plugins.local_only.push(id.clone());
                }
            }
            // Code an assistant brought runs only once the user turned it on.
            let r = match crate::plugins::install_package_opts(core, pkg, false, !local_only, target_devices).await {
                Ok(r) => r,
                Err(e) => return fail(format!("Installing \"{id}\" failed: {e}")),
            };
            let mut applied = false;
            if theme && args["apply"].as_bool().unwrap_or(true) {
                let themes = core.plugins().as_deref().map(crate::plugins::installed_theme_ids).unwrap_or_default();
                let mut cfg = core.st().config.clone();
                if apply_settings_patch_with(&mut cfg, &themes, &[], &json!({ "theme": format!("plugin:{id}") })).is_ok()
                    && crate::commands::commit_config(core, cfg, false).await.is_ok()
                {
                    applied = true;
                }
            }
            let name = r["name"].as_str().unwrap_or(&id).to_string();
            plugins_changed(core, "own", &name);
            let synced = signed_in(core) && !local_only;
            let mut note = if synced {
                "Installed and synced across your signed-in devices; visible in Glyph: Settings > Plugins.".to_string()
            } else {
                "Installed as a local-only plugin on this device; visible in Glyph: Settings > Plugins.".to_string()
            };
            if r["enabled"] == false {
                note.push_str(" It runs code, so it stays off until the user turns it on there.");
            }
            ok(json!({ "installed": id, "plugin": r, "theme_applied": applied, "synced": synced, "local_only": local_only, "note": note }))
        }
        "uninstall_plugin" => {
            let Some(id) = args["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) else { return fail("id is missing") };
            let Some(p) = installed_plugin(core, id) else { return fail(format!("\"{id}\" is not installed; use list_plugins.")) };
            let local_only = args["local_only"].as_bool().unwrap_or(false);
            if local_only {
                let mut st = core.st();
                if !st.config.plugins.local_only.iter().any(|x| x == id) {
                    st.config.plugins.local_only.push(id.to_string());
                }
            }
            // A theme in use goes back to the default first.
            if core.st().config.visuals.theme == format!("plugin:{id}") {
                let mut cfg = core.st().config.clone();
                cfg.visuals.theme = "glyph".into();
                let _ = crate::commands::commit_config(core, cfg, false).await;
            }
            if let Err(e) = crate::plugins::plugin_uninstall(core, id.to_string()).await {
                return fail(format!("Removing \"{id}\" failed: {e}"));
            }
            plugins_changed(core, "uninstall", p["name"].as_str().unwrap_or(id));
            ok(json!({ "removed": id, "local_only": local_only }))
        }
        "enable_plugin" => {
            let Some(id) = args["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) else { return fail("id is missing") };
            let Some(on) = args["on"].as_bool() else { return fail("on is missing") };
            let Some(p) = installed_plugin(core, id) else { return fail(format!("\"{id}\" is not installed; use list_plugins.")) };
            // Security: an assistant must never enable arbitrary own WASM code without user approval.
            if on && p["local"] == true && p["code"] == true {
                return fail("Own plugins that run code can only be enabled by the user directly in Glyph: Settings > Plugins.");
            }
            crate::plugins::plugin_enable(core, id.to_string(), on);
            plugins_changed(core, if on { "enable" } else { "disable" }, p["name"].as_str().unwrap_or(id));
            ok(json!({ "id": id, "on": on }))
        }
        "error_lookup" => {
            let mut wanted: Vec<String> = Vec::new();
            if let Some(c) = args.get("code").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                wanted.push(c.to_string());
            }
            if let Some(arr) = args.get("codes").and_then(Value::as_array) {
                for v in arr.iter().take(20) {
                    if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        if !wanted.iter().any(|x| x.eq_ignore_ascii_case(s)) { wanted.push(s.to_string()); }
                    }
                }
            }
            if wanted.is_empty() { return fail("Provide `code` (e.g. \"GX-PLAY-012\") or `codes`."); }
            let mut results = Vec::new();
            let mut missing = Vec::new();
            for raw in &wanted {
                if let Some(spec) = glyph_errors::lookup(raw) {
                    let lower = glyph_errors::display_code(spec.code);
                    results.push(json!({
                        "code": spec.code,
                        "display_code": lower,
                        "area": spec.area.as_str(),
                        "area_name": spec.area.name(),
                        "title": spec.title,
                        "what_happened": spec.what_happened,
                        "what_to_do": spec.what_to_do,
                        "when_to_report": spec.when_to_report,
                        "url": glyph_protocol::service::url(&format!("/errors/{lower}")),
                        "docs_url": glyph_errors::docs_url(&spec.code),
                    }));
                } else {
                    missing.push(raw.clone());
                }
            }
            if results.is_empty() {
                return fail(format!("Unknown Glyph error code(s): {}", missing.join(", ")));
            }
            ok(json!({ "results": results, "missing": missing }))
        }
        "error_search" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("").trim();
            if query.is_empty() { return fail("Provide a non-empty `query`."); }
            let area = args.get("area").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
                .map(|s| glyph_errors::Area::from_code_str(&s.to_ascii_uppercase()));
            if let Some(None) = area { return fail("Unknown `area`."); }
            let area = area.flatten();
            let limit = args.get("limit").and_then(Value::as_u64).map(|n| (n as usize).clamp(1, 25)).unwrap_or(8);
            let q = query.to_ascii_lowercase();
            let toks: Vec<&str> = q.split(|c: char| !c.is_alphanumeric() && c != '-').filter(|t| t.len() >= 2).collect();
            let mut hits: Vec<(u32, &'static glyph_errors::ErrorSpec)> = Vec::new();
            for spec in glyph_errors::CATALOG {
                if area.is_some_and(|a| spec.area != a) { continue; }
                let (cl, tl, wl, dl) = (
                    spec.code.to_ascii_lowercase(),
                    spec.title.to_ascii_lowercase(),
                    spec.what_happened.to_ascii_lowercase(),
                    spec.what_to_do.to_ascii_lowercase(),
                );
                let mut sc = 0u32;
                if cl == q { sc += 100; } else if cl.contains(&q) { sc += 40; }
                if tl.contains(&q) { sc += 25; }
                if wl.contains(&q) || dl.contains(&q) { sc += 12; }
                for t in &toks {
                    if cl.contains(t) { sc += 15; }
                    if tl.contains(t) { sc += 8; }
                    if wl.contains(t) { sc += 4; }
                    if dl.contains(t) { sc += 3; }
                }
                if sc > 0 { hits.push((sc, spec)); }
            }
            hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.code.cmp(b.1.code)));
            hits.truncate(limit);
            let results: Vec<Value> = hits.into_iter().map(|(_, spec)| {
                let lower = glyph_errors::display_code(spec.code);
                json!({
                    "code": spec.code,
                    "display_code": lower,
                    "area": spec.area.as_str(),
                    "title": spec.title,
                    "what_happened": spec.what_happened,
                    "what_to_do": spec.what_to_do,
                    "url": glyph_protocol::service::url(&format!("/errors/{lower}")),
                    "docs_url": glyph_errors::docs_url(&spec.code),
                })
            }).collect();
            ok(json!({ "query": query, "results": results }))
        }
        // Making plugins: what they can use, and how the app looks now (plugin_api.rs).
        "plugin_api_search" => crate::plugin_api::api_search(core, args).await,
        "screenshot" => crate::plugin_api::screenshot(core, args).await,
        // The docs: answered by their own MCP server (docs.glyph.my).
        "docs_search" | "docs_read" => {
            let Some(b) = core.backend() else { return fail("Glyph is still starting; try again in a moment.") };
            let tool = if name == "docs_search" { "search_docs" } else { "read_doc" };
            match b.docs_tool(tool, args.clone()).await {
                Ok(v) => v,
                Err(e) => fail(format!("The Glyph docs could not be reached ({e}). They are also at {}", glyph_protocol::service::url("/docs"))),
            }
        }
        other => fail(format!("unknown tool {other}")),
    }
}

/// The own plugin an assistant sends: `zip_base64`, `files` (path -> text,
/// binary as `base64:<data>`) or `path` of a .zip on this device.
async fn own_package(args: &Value) -> Result<glyph_core::plugins::Package, String> {
    if let Some(data) = args["zip_base64"].as_str().filter(|s| !s.trim().is_empty()) {
        let data = data.to_string();
        return crate::rt::spawn_blocking(move || glyph_core::plugins::read_zip_base64(&data).map_err(|e| format!("{e:#}")))
            .await
            .map_err(|e| e.to_string())?;
    }
    if let Some(files) = args["files"].as_object().filter(|m| !m.is_empty()) {
        let mut out = Vec::with_capacity(files.len());
        for (path, v) in files {
            let Some(text) = v.as_str() else { return Err(format!("files.{path} must be a string")) };
            out.push((path.clone(), text.to_string()));
        }
        return crate::rt::spawn_blocking(move || glyph_core::plugins::from_text_files(out).map_err(|e| format!("{e:#}")))
            .await
            .map_err(|e| e.to_string())?;
    }
    if let Some(path) = args["path"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        let p = std::path::PathBuf::from(path);
        if !p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
            return Err("path must name a .zip file".into());
        }
        return crate::rt::spawn_blocking(move || {
            let meta = std::fs::metadata(&p).map_err(|_| format!("no file at {}", p.display()))?;
            if meta.len() as usize > glyph_core::plugins::MAX_ZIP {
                return Err(format!("the .zip is larger than {} MB", glyph_core::plugins::MAX_ZIP / (1024 * 1024)));
            }
            let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            glyph_core::plugins::read_zip(&bytes).map_err(|e| format!("{e:#}"))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    Err("send the plugin as zip_base64, files or path".into())
}

/// The parts of a plugin listing an assistant needs.
fn plugin_brief(l: &Value) -> Value {
    let mut v = json!({
        "id": l["id"], "name": l["name"], "author": l["author"], "description": l["description"],
        "version": l["version"], "kind": l["kind"], "checked": l["checked"], "runs_code": l["code"],
        "permissions": l["permissions"],
    });
    if let Some(on) = l.get("enabled") {
        v["enabled"] = on.clone();
    }
    if let Some(loc) = l.get("local") {
        v["local"] = loc.clone();
    }
    if let Some(lo) = l.get("local_only") {
        v["local_only"] = lo.clone();
    }
    if let Some(sy) = l.get("synced") {
        v["synced"] = sy.clone();
    }
    v
}

fn installed_ids(core: &Arc<Core>) -> Vec<String> {
    crate::plugins::plugins_state(core)["installed"]
        .as_array()
        .map(|v| v.iter().filter_map(|p| p["id"].as_str().map(String::from)).collect())
        .unwrap_or_default()
}

fn installed_plugin(core: &Arc<Core>, id: &str) -> Option<Value> {
    crate::plugins::plugins_state(core)["installed"].as_array().and_then(|v| v.iter().find(|p| p["id"] == id)).cloned()
}

/// Tells the open app that an assistant changed the plugins (it reloads its
/// list and says so in a toast).
fn plugins_changed(core: &Core, what: &str, name: &str) {
    core.emit("plugin_ui", json!({ "kind": "changed", "what": what, "name": name }));
}

const SUPPORTED_LANGS: &[&str] = &["en", "af", "de", "es", "fr", "it", "pl", "pt", "ru", "tr", "uk"];
const BUILTIN_THEMES: &[&str] = &["glyph", "ember", "ocean", "forest", "violet", "crimson", "mono"];
const GLOW_SHAPES: &[&str] = &["auto", "strahl", "band", "sonnenaufgang", "horizont", "solid"];
/// Settings `get_settings` shows that stay on the device that answers
/// (`settings_sync` does not sync them).
const THIS_DEVICE_FIELDS: &[&str] = &[
    "appearance.text_size",
    "appearance.list_glow",
    "audio.channels",
    "audio.data_saver",
    "player.np_download",
    "player.np_lyrics",
    "player.np_lyric_line",
    "player.np_cover_color",
    "player.np_cover_bg",
    "player.np_bg",
    "recommendations.suggestions",
    "notifications.app_updates",
    "notifications.new_releases",
    "notifications.invites",
    "notifications.activity",
    "notifications.bell",
    "notifications.center_invites",
    "notifications.center_activity",
    "notifications.center_releases",
    "notifications.center_updates",
    "plugins.auto_update",
];

/// Background pictures the user can pick (`own:<name>`, `plugin:<id>/<n>`).
fn background_ids(core: &Arc<Core>) -> Vec<String> {
    crate::backgrounds::backgrounds_list(core)["items"]
        .as_array()
        .map(|v| v.iter().filter_map(|i| i["id"].as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// `#rrggbb` (lower case), or `None`.
fn parse_hex_color(s: &str) -> Option<String> {
    let h = s.trim().strip_prefix('#')?;
    (h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("#{}", h.to_ascii_lowercase()))
}

fn settings_snapshot_from(cfg: &glyph_core::config::Config, installed_themes: &[String], backgrounds: &[String], section: Option<&str>) -> Result<Value, String> {
    let pick = section.unwrap_or("all").trim().to_ascii_lowercase();
    let sections = serde_json::Map::from_iter([
        ("general".to_string(), json!({ "language": if cfg.language.is_empty() { "system" } else { cfg.language.as_str() } })),
        (
            "appearance".to_string(),
            json!({
                "theme": cfg.visuals.theme,
                "glow_shape": if cfg.visuals.glow_shape.is_empty() { "auto" } else { cfg.visuals.glow_shape.as_str() },
                "intensity": cfg.visuals.intensity,
                "music_reactivity": cfg.visuals.music_reactivity,
                "ascii_covers": cfg.visuals.ascii_covers,
                "ascii_effects": cfg.visuals.ascii_effects,
                "startup_animation": cfg.visuals.startup_animation,
                "throttle_unfocused": cfg.visuals.throttle_unfocused,
                "solid_color": cfg.visuals.solid_color,
                "background_image": cfg.visuals.bg_image,
                "background_dim": cfg.visuals.bg_dim,
                "background_blur": cfg.visuals.bg_blur,
                "contrast": if cfg.visuals.contrast.is_empty() { "auto" } else { cfg.visuals.contrast.as_str() },
                "text_size": cfg.ui.text_scale(),
                "list_glow": cfg.ui.list_glow,
                "inline_tips": cfg.visuals.inline_tips,
            }),
        ),
        (
            "audio".to_string(),
            json!({
                "quality": cfg.audio.quality,
                "download_quality": cfg.audio.download_quality,
                "crossfade_s": cfg.audio.crossfade_s,
                "level": cfg.audio.level,
                "normalize": cfg.audio.normalize,
                "hide_explicit": cfg.audio.hide_explicit,
                "eq_enabled": cfg.audio.eq_enabled,
                "eq_preset": cfg.audio.eq_preset,
                "eq_gains": glyph_core::eq::sanitize(&cfg.audio.eq_gains),
                "eq_bass_db": cfg.audio.eq_bass_db,
                "eq_headroom_db": cfg.audio.eq_headroom_db,
                "eq_user_presets": cfg.audio.eq_user_presets.iter().map(|p| &p.name).collect::<Vec<_>>(),
                "channels": cfg.audio.channels,
                "data_saver": cfg.storage.data_saver,
            }),
        ),
        (
            "playback".to_string(),
            json!({
                "shuffle_style": cfg.playback.shuffle,
                "skip_unplayable": cfg.playback.skip_unplayable,
                "patient_search": cfg.playback.patient_search,
                "pause_for_others": cfg.playback.pause_for_others,
                "resume_after_others": cfg.playback.resume_after_others,
                "media_buttons": cfg.playback.media_buttons,
            }),
        ),
        (
            "player".to_string(),
            json!({
                "shuffle": cfg.player.shuffle,
                "repeat": cfg.player.repeat,
                "show_queue": cfg.player.show_queue,
                "mini_large": cfg.player.mini_large,
                "np_download": cfg.ui.np_download,
                "np_lyrics": cfg.ui.np_lyrics,
                "np_lyric_line": cfg.ui.np_lyric_line,
                "np_cover_color": cfg.ui.np_cover_color,
                "np_cover_bg": cfg.ui.np_cover_bg,
                "np_bg": match cfg.ui.np_bg.as_str() {
                    "cover" | "artist" | "off" => cfg.ui.np_bg.as_str(),
                    _ if cfg.ui.np_cover_bg => "cover",
                    _ => "off",
                },
            }),
        ),
        (
            "recommendations".to_string(),
            json!({
                "taste": cfg.taste.enabled,
                "server_taste": cfg.taste.server_collab,
                "artist_tags": cfg.taste.metadata_enrichment,
                "drift_radio": cfg.taste.drift_radio,
                "suggestions": cfg.ui.recommendations,
            }),
        ),
        (
            "notifications".to_string(),
            {
                let n = &cfg.notifications;
                json!({
                    "app_updates": n.app_updates, "new_releases": n.new_releases, "invites": n.invites, "activity": n.activity, "bell": n.bell,
                    "center_invites": n.center_invites, "center_activity": n.center_activity, "center_releases": n.center_releases, "center_updates": n.center_updates,
                })
            },
        ),
        ("plugins".to_string(), json!({ "auto_update": cfg.plugins.auto_update })),
        ("stats".to_string(), json!({ "enabled": cfg.stats.enabled })),
        (
            "sharing".to_string(),
            json!({
                "glyph_links": cfg.sharing.glyph_links,
                "community_charts": cfg.sharing.community_charts,
                "profile_sections": cfg.sharing.profile_sections,
            }),
        ),
        (
            "integrations".to_string(),
            json!({
                "discord_presence": cfg.integrations.discord_presence,
                "discord_jam_invite": cfg.integrations.discord_jam_invite,
                "discord_client_id": cfg.integrations.discord_client_id,
                "discord_relay": cfg.integrations.discord_relay,
                "discord_desktop_mode": cfg.integrations.discord_desktop_mode,
                "discord_mobile_mode": cfg.integrations.discord_mobile_mode,
                "discord_sync_token": cfg.integrations.discord_sync_token,
            }),
        ),
        (
            "providers".to_string(),
            json!({
                "enabled": cfg.providers.enabled,
                "priority": cfg.providers.priority,
                "youtube_daily_searches": cfg.providers.youtube_daily_searches,
            }),
        ),
        (
            "updates".to_string(),
            json!({
                "check_on_start": cfg.updates.check_on_start,
                "auto_install": cfg.updates.auto_install,
                "channel": cfg.updates.channel,
            }),
        ),
        ("lists".to_string(), json!({ "sort": cfg.lists.sort })),
    ]);

    let selected = if pick.is_empty() || pick == "all" {
        Value::Object(sections)
    } else if let Some(v) = sections.get(&pick) {
        json!({ pick: v })
    } else {
        return Err(format!("Unknown settings section \"{}\".", section.unwrap_or("")));
    };

    let mut themes: Vec<String> = BUILTIN_THEMES.iter().map(|s| (*s).to_string()).collect();
    themes.extend(installed_themes.iter().cloned());
    let mut eq_presets: Vec<String> = glyph_core::eq::BUILTIN_PRESETS.iter().map(|&(k, _)| k.to_string()).collect();
    eq_presets.extend(cfg.audio.eq_user_presets.iter().map(|p| format!("user:{}", p.name)));
    let mut langs = vec!["system".to_string()];
    langs.extend(SUPPORTED_LANGS.iter().map(|s| (*s).to_string()));

    Ok(json!({
        "settings": selected,
        "this_device": THIS_DEVICE_FIELDS,
        "available": {
            "backgrounds": backgrounds,
            "contrasts": ["auto", "light", "dark"],
            "channels": ["mono", "stereo", "spatial"],
            "media_buttons": ["like", "modes"],
            "text_size": { "min": 0.9, "max": 1.3 },
            "languages": langs,
            "themes": themes,
            "glow_shapes": GLOW_SHAPES,
            "qualities": ["auto", "low", "standard", "high"],
            "levels": ["loud", "normal", "quiet"],
            "eq_presets": eq_presets,
            "shuffle_styles": ["smart", "random"],
            "repeats": ["off", "all", "one"],
            "profile_sections": glyph_protocol::PROFILE_SECTIONS,
            "providers": glyph_protocol::ProviderId::ALL,
            "channels": ["stable", "prerelease"],
            "list_sorts": ["custom", "title", "artist", "album", "duration"],
        }
    }))
}

fn parse_bool(v: &Value, field: &str) -> Result<bool, String> {
    v.as_bool().ok_or_else(|| format!("{field} must be a boolean"))
}

fn parse_enum(v: &Value, field: &str, allowed: &[&str]) -> Result<String, String> {
    let s = v.as_str().ok_or_else(|| format!("{field} must be a string"))?.trim().to_ascii_lowercase();
    if allowed.contains(&s.as_str()) {
        Ok(s)
    } else {
        Err(format!("Invalid {field} (expected {}).", allowed.join(", ")))
    }
}

fn parse_clamped_f32(v: &Value, field: &str, min: f32, max: f32) -> Result<f32, String> {
    let n = v.as_f64().ok_or_else(|| format!("{field} must be a number"))? as f32;
    if !n.is_finite() {
        return Err(format!("{field} must be finite"));
    }
    Ok(n.clamp(min, max))
}

fn parse_audio_quality(v: &Value, field: &str) -> Result<glyph_core::config::AudioQuality, String> {
    serde_json::from_value(json!(v.as_str().ok_or_else(|| format!("{field} must be a string"))?.trim().to_ascii_lowercase()))
        .map_err(|_| format!("Invalid {field} (expected auto, low, standard, or high)."))
}

fn parse_provider_list(v: &Value, field: &str) -> Result<Vec<glyph_protocol::ProviderId>, String> {
    let arr = v.as_array().ok_or_else(|| format!("{field} must be an array"))?;
    let mut out = Vec::new();
    for item in arr {
        let s = item.as_str().ok_or_else(|| format!("{field} items must be strings"))?.trim().to_ascii_lowercase();
        let id: glyph_protocol::ProviderId = serde_json::from_value(json!(s)).map_err(|_| format!("Unknown provider \"{s}\"."))?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

fn apply_settings_patch_with(cfg: &mut glyph_core::config::Config, installed_themes: &[String], backgrounds: &[String], args: &Value) -> Result<Vec<String>, String> {
    let mut updated = Vec::new();

    if let Some(v) = args.get("general").and_then(|g| g.get("language")).or_else(|| args.get("language")) {
        let code = v.as_str().ok_or("general.language must be a string")?.trim().to_ascii_lowercase();
        if code.is_empty() || code == "system" {
            cfg.language.clear();
        } else if SUPPORTED_LANGS.contains(&code.as_str()) {
            cfg.language = code;
        } else {
            return Err(format!("Unsupported language \"{code}\"."));
        }
        updated.push("general.language".into());
    }

    let app = args.get("appearance").or_else(|| args.get("visuals"));
    if let Some(v) = app.and_then(|a| a.get("theme")).or_else(|| args.get("theme")) {
        let t = v.as_str().ok_or("appearance.theme must be a string")?.trim();
        let ok_builtin = BUILTIN_THEMES.iter().any(|b| b.eq_ignore_ascii_case(t));
        let ok_plugin = installed_themes.iter().any(|p| p == t);
        if ok_builtin {
            cfg.visuals.theme = t.to_ascii_lowercase();
        } else if ok_plugin || t.starts_with("plugin:") && installed_themes.is_empty() {
            cfg.visuals.theme = t.to_string();
        } else {
            return Err(format!("Unknown theme \"{t}\"."));
        }
        updated.push("appearance.theme".into());
    }
    if let Some(v) = app.and_then(|a| a.get("glow_shape")).or_else(|| args.get("glow_shape")) {
        let g = v.as_str().ok_or("appearance.glow_shape must be a string")?.trim().to_ascii_lowercase();
        if g.is_empty() || g == "auto" {
            cfg.visuals.glow_shape.clear();
        } else if GLOW_SHAPES.contains(&g.as_str()) {
            cfg.visuals.glow_shape = g;
        } else {
            return Err(format!("Unknown glow_shape \"{g}\"."));
        }
        updated.push("appearance.glow_shape".into());
    }
    if let Some(a) = app.and_then(Value::as_object) {
        if let Some(v) = a.get("intensity") {
            cfg.visuals.intensity = parse_clamped_f32(v, "appearance.intensity", 0.0, 1.0)?;
            updated.push("appearance.intensity".into());
        }
        if let Some(v) = a.get("music_reactivity") {
            cfg.visuals.music_reactivity = parse_clamped_f32(v, "appearance.music_reactivity", 0.0, 1.0)?;
            updated.push("appearance.music_reactivity".into());
        }
        if let Some(v) = a.get("ascii_covers") {
            cfg.visuals.ascii_covers = parse_bool(v, "appearance.ascii_covers")?;
            updated.push("appearance.ascii_covers".into());
        }
        if let Some(v) = a.get("ascii_effects") {
            cfg.visuals.ascii_effects = parse_bool(v, "appearance.ascii_effects")?;
            updated.push("appearance.ascii_effects".into());
        }
        if let Some(v) = a.get("startup_animation") {
            cfg.visuals.startup_animation = parse_bool(v, "appearance.startup_animation")?;
            updated.push("appearance.startup_animation".into());
        }
        if let Some(v) = a.get("throttle_unfocused") {
            cfg.visuals.throttle_unfocused = parse_bool(v, "appearance.throttle_unfocused")?;
            updated.push("appearance.throttle_unfocused".into());
        }
        if let Some(v) = a.get("solid_color") {
            let c = v.as_str().ok_or("appearance.solid_color must be a string")?.trim();
            cfg.visuals.solid_color = if c.is_empty() {
                String::new()
            } else {
                parse_hex_color(c).ok_or_else(|| format!("Invalid appearance.solid_color \"{c}\" (expected #rrggbb)."))?
            };
            updated.push("appearance.solid_color".into());
        }
        if let Some(v) = a.get("background_image") {
            let id = v.as_str().ok_or("appearance.background_image must be a string")?.trim();
            if !id.is_empty() && !backgrounds.iter().any(|b| b == id) {
                return Err(format!("Unknown background \"{id}\"; pick one from available.backgrounds or ''."));
            }
            cfg.visuals.bg_image = id.to_string();
            updated.push("appearance.background_image".into());
        }
        if let Some(v) = a.get("background_dim") {
            cfg.visuals.bg_dim = parse_clamped_f32(v, "appearance.background_dim", 0.0, 0.9)?;
            updated.push("appearance.background_dim".into());
        }
        if let Some(v) = a.get("background_blur") {
            cfg.visuals.bg_blur = parse_clamped_f32(v, "appearance.background_blur", 0.0, 1.0)?;
            updated.push("appearance.background_blur".into());
        }
        if let Some(v) = a.get("contrast") {
            let c = v.as_str().ok_or("appearance.contrast must be a string")?.trim().to_ascii_lowercase();
            cfg.visuals.contrast = match c.as_str() {
                "" | "auto" => String::new(),
                "light" | "dark" => c,
                _ => return Err(format!("Invalid appearance.contrast \"{c}\" (expected auto, light or dark).")),
            };
            updated.push("appearance.contrast".into());
        }
        if let Some(v) = a.get("text_size") {
            cfg.ui.text_scale = (parse_clamped_f32(v, "appearance.text_size", 0.9, 1.3)? * 20.0).round() / 20.0;
            updated.push("appearance.text_size".into());
        }
        if let Some(v) = a.get("list_glow") {
            cfg.ui.list_glow = parse_bool(v, "appearance.list_glow")?;
            updated.push("appearance.list_glow".into());
        }
        if let Some(v) = a.get("inline_tips") {
            cfg.visuals.inline_tips = parse_bool(v, "appearance.inline_tips")?;
            updated.push("appearance.inline_tips".into());
        }
    }

    if let Some(a) = args.get("audio").and_then(Value::as_object) {
        if let Some(v) = a.get("quality") {
            cfg.audio.quality = parse_audio_quality(v, "audio.quality")?;
            updated.push("audio.quality".into());
        }
        if let Some(v) = a.get("download_quality") {
            cfg.audio.download_quality = parse_audio_quality(v, "audio.download_quality")?;
            updated.push("audio.download_quality".into());
        }
        if let Some(v) = a.get("crossfade_s") {
            cfg.audio.crossfade_s = parse_clamped_f32(v, "audio.crossfade_s", 0.0, 20.0)?.round() as u32;
            updated.push("audio.crossfade_s".into());
        }
        if let Some(v) = a.get("level") {
            let s = v.as_str().ok_or("audio.level must be a string")?.trim().to_ascii_lowercase();
            cfg.audio.level = serde_json::from_value(json!(s)).map_err(|_| format!("Invalid audio.level \"{s}\"."))?;
            updated.push("audio.level".into());
        }
        if let Some(v) = a.get("normalize") {
            cfg.audio.normalize = parse_bool(v, "audio.normalize")?;
            updated.push("audio.normalize".into());
        }
        if let Some(v) = a.get("hide_explicit") {
            cfg.audio.hide_explicit = parse_bool(v, "audio.hide_explicit")?;
            updated.push("audio.hide_explicit".into());
        }
        if let Some(v) = a.get("eq_gains") {
            let arr = v.as_array().ok_or("audio.eq_gains must be an array of 10 numbers")?;
            if arr.len() != glyph_core::eq::BANDS {
                return Err(format!("audio.eq_gains must have exactly {} numbers", glyph_core::eq::BANDS));
            }
            let mut raw = Vec::with_capacity(glyph_core::eq::BANDS);
            for (i, item) in arr.iter().enumerate() {
                raw.push(parse_clamped_f32(item, &format!("audio.eq_gains[{i}]"), -glyph_core::eq::MAX_DB, glyph_core::eq::MAX_DB)?);
            }
            cfg.audio.eq_gains = glyph_core::eq::sanitize(&raw).to_vec();
            if !a.contains_key("eq_enabled") {
                cfg.audio.eq_enabled = true;
            }
            if !a.contains_key("eq_preset") {
                cfg.audio.eq_preset = "custom".into();
            }
            updated.push("audio.eq_gains".into());
        }
        if let Some(v) = a.get("eq_preset") {
            let key = v.as_str().ok_or("audio.eq_preset must be a string")?.trim();
            if key.eq_ignore_ascii_case("custom") {
                cfg.audio.eq_preset = "custom".into();
            } else if let Some((canon, gains)) = glyph_core::eq::resolve_preset(key, &cfg.audio.eq_user_presets) {
                cfg.audio.eq_preset = canon;
                if !a.contains_key("eq_gains") {
                    cfg.audio.eq_gains = gains.to_vec();
                }
                if !a.contains_key("eq_enabled") {
                    cfg.audio.eq_enabled = true;
                }
            } else {
                return Err(format!("Unknown EQ preset \"{key}\"."));
            }
            updated.push("audio.eq_preset".into());
        }
        if let Some(v) = a.get("eq_enabled") {
            cfg.audio.eq_enabled = parse_bool(v, "audio.eq_enabled")?;
            updated.push("audio.eq_enabled".into());
        }
        if let Some(v) = a.get("eq_bass_db") {
            cfg.audio.eq_bass_db = (parse_clamped_f32(v, "audio.eq_bass_db", -12.0, 12.0)? * 2.0).round() / 2.0;
            updated.push("audio.eq_bass_db".into());
        }
        if let Some(v) = a.get("eq_headroom_db") {
            cfg.audio.eq_headroom_db = (parse_clamped_f32(v, "audio.eq_headroom_db", 0.0, 12.0)? * 2.0).round() / 2.0;
            updated.push("audio.eq_headroom_db".into());
        }
        if let Some(v) = a.get("channels") {
            let c = v.as_str().ok_or("audio.channels must be a string")?.trim().to_ascii_lowercase();
            cfg.audio.channels = serde_json::from_value(json!(c)).map_err(|_| format!("Invalid audio.channels \"{c}\" (expected mono, stereo or spatial)."))?;
            updated.push("audio.channels".into());
        }
        if let Some(v) = a.get("data_saver") {
            cfg.storage.data_saver = parse_bool(v, "audio.data_saver")?;
            updated.push("audio.data_saver".into());
        }
    }

    if let Some(pb) = args.get("playback").and_then(Value::as_object) {
        if let Some(v) = pb.get("shuffle_style").or_else(|| pb.get("shuffle")) {
            let s = v.as_str().ok_or("playback.shuffle_style must be a string")?.trim().to_ascii_lowercase();
            cfg.playback.shuffle = serde_json::from_value(json!(s)).map_err(|_| format!("Invalid playback.shuffle_style \"{s}\"."))?;
            updated.push("playback.shuffle_style".into());
        }
        if let Some(v) = pb.get("skip_unplayable") {
            cfg.playback.skip_unplayable = parse_bool(v, "playback.skip_unplayable")?;
            updated.push("playback.skip_unplayable".into());
        }
        if let Some(v) = pb.get("patient_search") {
            cfg.playback.patient_search = parse_bool(v, "playback.patient_search")?;
            updated.push("playback.patient_search".into());
        }
        if let Some(v) = pb.get("pause_for_others") {
            cfg.playback.pause_for_others = parse_bool(v, "playback.pause_for_others")?;
            updated.push("playback.pause_for_others".into());
        }
        if let Some(v) = pb.get("resume_after_others") {
            cfg.playback.resume_after_others = parse_bool(v, "playback.resume_after_others")?;
            updated.push("playback.resume_after_others".into());
        }
        if let Some(v) = pb.get("media_buttons") {
            let m = v.as_str().ok_or("playback.media_buttons must be a string")?.trim().to_ascii_lowercase();
            cfg.playback.media_buttons = serde_json::from_value(json!(m)).map_err(|_| format!("Invalid playback.media_buttons \"{m}\" (expected like or modes)."))?;
            updated.push("playback.media_buttons".into());
        }
    }

    if let Some(pl) = args.get("player").and_then(Value::as_object) {
        if let Some(v) = pl.get("shuffle") {
            cfg.player.shuffle = parse_bool(v, "player.shuffle")?;
            updated.push("player.shuffle".into());
        }
        if let Some(v) = pl.get("repeat") {
            let r = v.as_str().ok_or("player.repeat must be a string")?.trim().to_ascii_lowercase();
            if !matches!(r.as_str(), "off" | "all" | "one") {
                return Err(format!("Invalid player.repeat \"{r}\"."));
            }
            cfg.player.repeat = r;
            updated.push("player.repeat".into());
        }
        if let Some(v) = pl.get("show_queue") {
            cfg.player.show_queue = parse_bool(v, "player.show_queue")?;
            updated.push("player.show_queue".into());
        }
        if let Some(v) = pl.get("mini_large") {
            cfg.player.mini_large = parse_bool(v, "player.mini_large")?;
            updated.push("player.mini_large".into());
        }
        for (field, slot) in [
            ("np_download", &mut cfg.ui.np_download),
            ("np_lyrics", &mut cfg.ui.np_lyrics),
            ("np_lyric_line", &mut cfg.ui.np_lyric_line),
            ("np_cover_color", &mut cfg.ui.np_cover_color),
            ("np_cover_bg", &mut cfg.ui.np_cover_bg),
        ] {
            if let Some(v) = pl.get(field) {
                *slot = parse_bool(v, &format!("player.{field}"))?;
                updated.push(format!("player.{field}"));
            }
        }
        if let Some(v) = pl.get("np_bg") {
            let s = parse_enum(v, "player.np_bg", &["cover", "artist", "off"])?;
            cfg.ui.np_bg = s.clone();
            cfg.ui.np_cover_bg = s != "off";
            updated.push("player.np_bg".into());
        }
    }

    if let Some(r) = args.get("recommendations").and_then(Value::as_object) {
        for (field, slot) in [
            ("taste", &mut cfg.taste.enabled),
            ("server_taste", &mut cfg.taste.server_collab),
            ("artist_tags", &mut cfg.taste.metadata_enrichment),
            ("drift_radio", &mut cfg.taste.drift_radio),
            ("suggestions", &mut cfg.ui.recommendations),
        ] {
            if let Some(v) = r.get(field) {
                *slot = parse_bool(v, &format!("recommendations.{field}"))?;
                updated.push(format!("recommendations.{field}"));
            }
        }
    }

    if let Some(n) = args.get("notifications").and_then(Value::as_object) {
        let c = &mut cfg.notifications;
        for (field, slot) in [
            ("app_updates", &mut c.app_updates),
            ("new_releases", &mut c.new_releases),
            ("invites", &mut c.invites),
            ("activity", &mut c.activity),
            ("bell", &mut c.bell),
            ("center_invites", &mut c.center_invites),
            ("center_activity", &mut c.center_activity),
            ("center_releases", &mut c.center_releases),
            ("center_updates", &mut c.center_updates),
        ] {
            if let Some(v) = n.get(field) {
                *slot = parse_bool(v, &format!("notifications.{field}"))?;
                updated.push(format!("notifications.{field}"));
            }
        }
    }

    if let Some(v) = args.get("plugins").and_then(|p| p.get("auto_update")) {
        cfg.plugins.auto_update = parse_bool(v, "plugins.auto_update")?;
        updated.push("plugins.auto_update".into());
    }

    if let Some(v) = args.get("stats").and_then(|s| s.get("enabled")) {
        cfg.stats.enabled = parse_bool(v, "stats.enabled")?;
        updated.push("stats.enabled".into());
    }

    if let Some(sh) = args.get("sharing").and_then(Value::as_object) {
        if let Some(v) = sh.get("glyph_links") {
            cfg.sharing.glyph_links = parse_bool(v, "sharing.glyph_links")?;
            updated.push("sharing.glyph_links".into());
        }
        if let Some(v) = sh.get("community_charts") {
            cfg.sharing.community_charts = parse_bool(v, "sharing.community_charts")?;
            updated.push("sharing.community_charts".into());
        }
        if let Some(v) = sh.get("profile_sections") {
            let arr = v.as_array().ok_or("sharing.profile_sections must be an array")?;
            let mut order = Vec::new();
            for item in arr {
                let s = item.as_str().ok_or("sharing.profile_sections items must be strings")?.trim().to_ascii_lowercase();
                if !glyph_protocol::PROFILE_SECTIONS.contains(&s.as_str()) {
                    return Err(format!("Unknown profile_section \"{s}\"."));
                }
                order.push(s);
            }
            cfg.sharing.profile_sections = glyph_core::config::normalize_profile_sections(&order);
            updated.push("sharing.profile_sections".into());
        }
    }

    if let Some(intg) = args.get("integrations").and_then(Value::as_object) {
        if let Some(v) = intg.get("discord_presence") {
            cfg.integrations.discord_presence = parse_bool(v, "integrations.discord_presence")?;
            updated.push("integrations.discord_presence".into());
        }
        if let Some(v) = intg.get("discord_jam_invite") {
            cfg.integrations.discord_jam_invite = parse_bool(v, "integrations.discord_jam_invite")?;
            updated.push("integrations.discord_jam_invite".into());
        }
        if let Some(v) = intg.get("discord_client_id") {
            cfg.integrations.discord_client_id = v.as_str().ok_or("integrations.discord_client_id must be a string")?.trim().to_string();
            updated.push("integrations.discord_client_id".into());
        }
        if let Some(v) = intg.get("discord_relay") {
            cfg.integrations.discord_relay = parse_bool(v, "integrations.discord_relay")?;
            updated.push("integrations.discord_relay".into());
        }
        if let Some(v) = intg.get("discord_desktop_mode") {
            let m = v.as_str().ok_or("integrations.discord_desktop_mode must be a string")?.trim();
            if m != "local" && m != "direct" {
                return Err("integrations.discord_desktop_mode must be 'local' or 'direct'".into());
            }
            cfg.integrations.discord_desktop_mode = m.to_string();
            updated.push("integrations.discord_desktop_mode".into());
        }
        if let Some(v) = intg.get("discord_mobile_mode") {
            let m = v.as_str().ok_or("integrations.discord_mobile_mode must be a string")?.trim();
            if m != "relay" && m != "direct" {
                return Err("integrations.discord_mobile_mode must be 'relay' or 'direct'".into());
            }
            cfg.integrations.discord_mobile_mode = m.to_string();
            updated.push("integrations.discord_mobile_mode".into());
        }
        if let Some(v) = intg.get("discord_sync_token") {
            cfg.integrations.discord_sync_token = parse_bool(v, "integrations.discord_sync_token")?;
            updated.push("integrations.discord_sync_token".into());
        }
    }

    if let Some(prov) = args.get("providers").and_then(Value::as_object) {
        if let Some(v) = prov.get("enabled") {
            cfg.providers.enabled = parse_provider_list(v, "providers.enabled")?;
            updated.push("providers.enabled".into());
        }
        if let Some(v) = prov.get("priority") {
            let mut p = parse_provider_list(v, "providers.priority")?;
            for id in &cfg.providers.priority {
                if !p.contains(id) {
                    p.push(*id);
                }
            }
            cfg.providers.priority = p;
            updated.push("providers.priority".into());
        }
        if let Some(v) = prov.get("youtube_daily_searches") {
            cfg.providers.youtube_daily_searches = parse_clamped_f32(v, "providers.youtube_daily_searches", 0.0, 100_000.0)?.round() as u32;
            updated.push("providers.youtube_daily_searches".into());
        }
    }

    if let Some(upd) = args.get("updates").and_then(Value::as_object) {
        if let Some(v) = upd.get("check_on_start") {
            cfg.updates.check_on_start = parse_bool(v, "updates.check_on_start")?;
            updated.push("updates.check_on_start".into());
        }
        if let Some(v) = upd.get("auto_install") {
            cfg.updates.auto_install = parse_bool(v, "updates.auto_install")?;
            updated.push("updates.auto_install".into());
        }
        if let Some(v) = upd.get("channel") {
            let ch = v.as_str().ok_or("updates.channel must be a string")?.trim().to_ascii_lowercase();
            if !matches!(ch.as_str(), "stable" | "prerelease") {
                return Err(format!("Invalid updates.channel \"{ch}\"."));
            }
            cfg.updates.channel = ch;
            updated.push("updates.channel".into());
        }
    }

    if let Some(map) = args.get("lists").and_then(|l| l.get("sort")).and_then(Value::as_object) {
        for (k, v) in map {
            let s = v.as_str().ok_or("lists.sort values must be strings")?.trim().to_ascii_lowercase();
            let mode: glyph_core::config::ListSort =
                serde_json::from_value(json!(s)).map_err(|_| format!("Invalid lists.sort value \"{s}\" for \"{k}\"."))?;
            cfg.lists.sort.insert(k.clone(), mode);
        }
        updated.push("lists.sort".into());
    }

    if updated.is_empty() {
        return Err("Provide at least one setting section or field to update.".into());
    }
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glyph_core::config::{AudioQuality, Config, ListSort, ShuffleStyle};

    #[test]
    fn settings_permissions_and_snapshot_filtering() {
        use glyph_protocol::mcp::{Access, Permissions};
        let mut p = Permissions::default();

        p.settings = Access::None;
        assert!(!p.allows("get_settings") && !p.allows("set_settings"));
        p.settings = Access::Read;
        assert!(p.allows("get_settings") && !p.allows("set_settings"));
        p.settings = Access::Write;
        assert!(p.allows("get_settings") && p.allows("set_settings"));

        let cfg = Config::default();
        let installed = vec!["plugin:midnight".to_string()];
        let all = settings_snapshot_from(&cfg, &installed, &[], None).unwrap();
        assert!(all["settings"]["appearance"].is_object() && all["settings"]["audio"].is_object());
        assert!(all["available"]["themes"].as_array().unwrap().iter().any(|t| t == "plugin:midnight"));

        let only = settings_snapshot_from(&cfg, &installed, &[], Some("appearance")).unwrap();
        assert_eq!(only["settings"].as_object().unwrap().len(), 1);
        assert!(only["settings"]["appearance"].is_object());
        assert!(settings_snapshot_from(&cfg, &installed, &[], Some("nope")).is_err());
    }

    #[test]
    fn settings_patch_updates_reads_back_and_rejects_invalid() {
        let mut cfg = Config::default();
        cfg.audio.output_device = Some("Desk DAC".into());
        cfg.player.volume = 0.42;
        cfg.storage.download_dir = Some("C:/Music".into());
        let installed = vec!["plugin:midnight".to_string()];
        let bgs = vec!["own:sky.jpg".to_string()];

        let updated = apply_settings_patch_with(
            &mut cfg,
            &installed,
            &bgs,
            &json!({
                "general": { "language": "de" },
                "appearance": {
                    "theme": "ocean",
                    "glow_shape": "solid",
                    "intensity": 1.5,
                    "ascii_covers": false,
                    "background_image": "own:sky.jpg",
                    "background_dim": 2.0,
                    "contrast": "light",
                    "text_size": 1.13,
                    "solid_color": "#AABBCC"
                },
                "audio": {
                    "quality": "high",
                    "eq_preset": "rock",
                    "crossfade_s": 5,
                    "channels": "spatial",
                    "data_saver": true
                },
                "playback": { "shuffle_style": "random", "patient_search": true, "pause_for_others": false, "media_buttons": "modes" },
                "player": { "np_lyrics": false },
                "recommendations": { "drift_radio": true, "suggestions": false },
                "notifications": { "new_releases": false },
                "plugins": { "auto_update": false },
                "sharing": { "profile_sections": ["recent"] },
                "lists": { "sort": { "liked": "title" } }
            }),
        )
        .unwrap();

        assert!(updated.contains(&"appearance.theme".to_string()));
        assert_eq!(cfg.language, "de");
        assert_eq!(cfg.visuals.theme, "ocean");
        assert_eq!(cfg.visuals.glow_shape, "solid");
        assert_eq!(cfg.visuals.intensity, 1.0);
        assert!(!cfg.visuals.ascii_covers);
        assert_eq!(cfg.audio.quality, AudioQuality::High);
        assert!(cfg.audio.eq_enabled);
        assert_eq!(cfg.audio.eq_preset, "rock");
        assert_eq!(cfg.audio.eq_gains[0], 4.0);
        assert_eq!(cfg.audio.crossfade_s, 5);
        assert_eq!(cfg.playback.shuffle, ShuffleStyle::Random);
        assert!(cfg.playback.patient_search);
        assert_eq!(cfg.sharing.profile_sections, vec!["recent".to_string(), "now".to_string(), "playlists".to_string(), "top".to_string(), "artists".to_string()]);
        assert_eq!(cfg.lists.sort.get("liked"), Some(&ListSort::Title));

        // Device-local settings must never be modified.
        assert_eq!(cfg.audio.output_device.as_deref(), Some("Desk DAC"));
        assert!((cfg.player.volume - 0.42).abs() < 1e-6);
        assert_eq!(cfg.storage.download_dir.as_deref(), Some("C:/Music"));

        let v = settings_snapshot_from(&cfg, &installed, &bgs, None).unwrap()["settings"].clone();
        assert_eq!(v["appearance"]["background_image"], "own:sky.jpg");
        assert_eq!(v["appearance"]["background_dim"].as_f64().unwrap() as f32, 0.9);
        assert_eq!(v["appearance"]["contrast"], "light");
        assert_eq!(v["appearance"]["text_size"].as_f64().unwrap() as f32, 1.15);
        assert_eq!(v["appearance"]["solid_color"], "#aabbcc");
        assert_eq!((v["audio"]["channels"].as_str(), v["audio"]["data_saver"].as_bool()), (Some("spatial"), Some(true)));
        assert_eq!((v["playback"]["pause_for_others"].as_bool(), v["playback"]["media_buttons"].as_str()), (Some(false), Some("modes")));
        assert_eq!(v["player"]["np_lyrics"], false);
        assert_eq!((v["recommendations"]["drift_radio"].as_bool(), v["recommendations"]["suggestions"].as_bool()), (Some(true), Some(false)));
        assert_eq!(v["notifications"]["new_releases"], false);
        assert_eq!(v["plugins"]["auto_update"], false);
        // Device-bound settings stay out.
        assert!(v["audio"].get("output_device").is_none() && v.get("storage").is_none());

        // Bad values are refused (set_settings then commits nothing).
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({})).is_err());
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({ "appearance": { "theme": "nonexistent" } })).is_err());
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({ "audio": { "eq_gains": [1.0, 2.0] } })).is_err());
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({ "appearance": { "background_image": "own:nope.jpg" } })).is_err());
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({ "audio": { "channels": "quad" } })).is_err());
        assert!(apply_settings_patch_with(&mut cfg, &[], &bgs, &json!({ "appearance": { "solid_color": "red" } })).is_err());
    }

    #[test]
    fn page_requests_match_the_app() {
        assert_eq!(page_request(&json!({ "page": "playlist", "id": "p1" })).unwrap(), json!({ "list": { "kind": "playlist", "id": "p1" } }));
        assert_eq!(page_request(&json!({ "page": "settings" })).unwrap(), json!({ "settings": "overview" }));
        assert_eq!(page_request(&json!({ "page": "profile", "name": "@ana" })).unwrap(), json!({ "profile": "ana" }));
        assert!(page_request(&json!({ "page": "album", "name": "x" })).is_err());
        assert!(page_request(&json!({ "page": "nowhere" })).is_err());
    }
}
