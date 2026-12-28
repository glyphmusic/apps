<script lang="ts">
  // settings/server.rs integrations + mcp_section: services on this
  // computer Glyph can talk to. Discord rich presence (switch + application
  // id); MCP for AI assistants: switch, mode (this computer / through the
  // server), access per area (none / read / read and change), address, token
  // (copy, copy config, rotate or create) and a status line.
  import { svc } from "../service";
  import { onMount } from "svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { t, tf } from "../i18n.svelte";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import Row from "./Row.svelte";
  import Rows from "./Rows.svelte";
  import RiskNote from "./RiskNote.svelte";
  import RowBase from "./RowBase.svelte";
  import SectionLabel from "./SectionLabel.svelte";
  import Tog from "./Tog.svelte";
  import Segmented from "./Segmented.svelte";
  import Field from "./Field.svelte";
  import Spin from "./Spin.svelte";
  import PluginHost from "./PluginHost.svelte";
  import McpModeVisual from "./McpModeVisual.svelte";
  import AdvHint from "./AdvHint.svelte";
  import { cachedFavicon, favicon as siteFavicon } from "../pages/profile/LinkIcon.svelte";
  import { adv, advGrow } from "./advanced.svelte";
  import { copyText, onPhone, openUrl, whenMs } from "./util";
  import { onWeb } from "../web";
  import type { DiscordStatus, McpInfo, McpSession, ServerInfo } from "./types";

  let { sub = 0 }: { sub?: number } = $props();
  // Desktop uses local Discord IPC or Direct (token) mode; phones and web use Desktop Relay or Direct mode.
  const phone = onPhone();
  const remoteClient = $derived(phone || onWeb());
  const tab = $derived(sub);
  type Access = "none" | "read" | "write";
  const mcp = $derived(app.config.mcp as typeof app.config.mcp & { access?: Partial<Record<string, Access>> });
  const signedIn = $derived(app.account != null);
  const AREAS: [string, string, string, boolean][] = [
    ["playback", "sp.mcp.access.playback", "sp.mcp.access.playback.desc", true],
    ["library", "sp.mcp.access.library", "sp.mcp.access.library.desc", true],
    ["settings", "sp.mcp.access.settings", "sp.mcp.access.settings.desc", true],
    ["stats", "sp.mcp.access.stats", "sp.mcp.access.stats.desc", false],
    // The web player has no plugins.
    ...(onWeb() ? [] : [["plugins", "sp.mcp.access.plugins", "sp.mcp.access.plugins.desc", true] as [string, string, string, boolean]]),
  ];
  const DEFAULTS: Record<string, Access> = { playback: "write", library: "read", settings: "write", stats: "none", plugins: "none" };

  let builtin = $state(false);
  let info = $state<McpInfo>({ url: null, token: null, config: null, error: null, relay_running: false, token_loading: false });
  let discordStatus = $state<DiscordStatus>({
    mode: "relay",
    state: "disconnected",
    username: null,
    error: null,
    has_token: false,
    desktop_name: null,
    signed_in: false,
    can_login: false,
  });
  let discordId = $state(app.config.integrations.discord_client_id);
  let discordToken = $state("");
  let tokenName = $state("");
  let lastNonNoneSettings = $state<"read" | "write">("write");

  let sessions = $state<McpSession[] | null>(null);
  let editingId = $state<string | null>(null);
  let editName = $state("");

  async function loadInfo() {
    const i = await backend().call<McpInfo>("mcp_info");
    if (i) info = i;
  }

  async function loadSessions() {
    if (!signedIn || !mcp.enabled || (local && !onWeb())) {
      sessions = null;
      return;
    }
    try {
      const list = await backend().call<McpSession[]>("mcp_sessions");
      if (list) sessions = list;
    } catch {
      // ignore
    }
  }

  async function loadDiscord() {
    try {
      const s = await backend().call<DiscordStatus>("discord_status");
      if (s) discordStatus = s;
    } catch {
      // ignore
    }
  }

  async function saveDiscordToken() {
    const raw = discordToken.trim();
    if (!raw) return;
    try {
      const s = await backend().call<DiscordStatus>("discord_set_token", { token: raw });
      if (s) discordStatus = s;
      discordToken = "";
    } catch (e) {
      app.toast(String(e));
    }
  }

  async function clearDiscordToken() {
    try {
      const s = await backend().call<DiscordStatus>("discord_clear_token");
      if (s) discordStatus = s;
      discordToken = "";
    } catch (e) {
      app.toast(String(e));
    }
  }

  async function openDiscordLogin() {
    try {
      await backend().call("discord_login");
    } catch (e) {
      app.toast(String(e));
    }
  }

  onMount(() => {
    if (!onWeb()) backend().call<ServerInfo>("server_info").then((s) => (builtin = !!s?.discord_builtin));
    else builtin = true;
    loadDiscord();
    loadInfo();
    loadSessions();
    const id = setInterval(() => {
      loadInfo();
      if (remoteClient || desktopDiscordMode === "direct") loadDiscord();
    }, 2000);
    const sid = setInterval(loadSessions, 5000);
    const unsubDiscord = backend().on("discord", (s) => { if (s) discordStatus = s; });
    return () => {
      clearInterval(id);
      clearInterval(sid);
      unsubDiscord?.();
    };
  });

  $effect(() => {
    if (signedIn && mcp.enabled && (!local || onWeb())) {
      loadSessions();
    }
  });

  // A phone that had the assistant on in "this computer" mode moves to the server.
  $effect(() => {
    if (phone && mcp.enabled && mcp.mode !== "server") app.setConfig((c) => { c.mcp.mode = "server"; });
  });

  const custom = $derived(app.config.integrations.discord_client_id.trim() !== "");
  const idDesc = $derived(!custom && builtin ? t("sp.discord.id.builtin") : t("sp.discord.id.desc"));
  const desktopDiscordMode = $derived(app.config.integrations.discord_desktop_mode === "direct" ? "direct" : "local");
  const mobileDiscordMode = $derived(app.config.integrations.discord_mobile_mode === "direct" ? "direct" : "relay");
  const directDiscord = $derived(remoteClient ? mobileDiscordMode === "direct" : desktopDiscordMode === "direct");
  const discordDirectStatusText = $derived.by(() => {
    if (!discordStatus.has_token) return t("sp.discord.direct.not_signed_in");
    if (discordStatus.state === "connected") {
      return discordStatus.username
        ? tf("sp.discord.direct.connected_as", { user: discordStatus.username })
        : t("sp.discord.direct.connected");
    }
    if (discordStatus.state === "connecting") return t("sp.discord.direct.connecting");
    if (discordStatus.state === "auth_failed") return t("sp.discord.direct.auth_failed");
    return discordStatus.error ? `${t("sp.mcp.problem")} ${discordStatus.error}` : t("sp.discord.direct.disconnected");
  });
  // Phones always go through the server (no assistant runs on the phone).
  const local = $derived(!onWeb() && !phone && mcp.mode !== "server");
  const modeDesc = $derived(!local ? (signedIn ? t("sp.mcp.server.desc") : t("sp.mcp.server.signin")) : t("sp.mcp.local.desc"));
  const access = (area: string): Access => mcp.access?.[area] ?? DEFAULTS[area];
  const status = $derived(info.error ? `${t("sp.mcp.problem")} ${info.error}` : !local && info.relay_running ? t("sp.mcp.relay_on") : local ? t("sp.mcp.running") : !local && !signedIn ? t("sp.mcp.server.signin") : t("sp.mcp.idle"));

  async function copy(text: string | null) {
    if (text && (await copyText(text))) app.copied(t("sp.mcp.copied"));
  }

  async function rotate() {
    if (local) {
      await backend().call("mcp_rotate_token");
    } else {
      await backend().call("mcp_server_token", { name: tokenName.trim() || undefined });
      tokenName = "";
    }
    await loadInfo();
    await loadSessions();
  }

  async function create() {
    info.token_loading = true;
    await backend().call("mcp_server_token", { name: tokenName.trim() || undefined });
    tokenName = "";
    await loadInfo();
    await loadSessions();
  }

  function openWeb() {
    const origin = info.url ? new URL(info.url).origin : (app.config.server_url?.trim() || svc(""));
    openUrl(`${origin}/web#settings/integrations`);
  }

  function startRename(s: McpSession) {
    editingId = s.id;
    editName = s.name;
  }

  async function saveRename(id: string) {
    const name = editName.trim();
    if (!name) return;
    try {
      // The list shows the new name: no toast on top.
      await backend().call("mcp_rename_session", { id, name });
      editingId = null;
      await loadSessions();
    } catch (e) {
      app.toast(String(e));
    }
  }

  async function revoke(id: string) {
    try {
      // The session leaves the list: no toast on top.
      await backend().call("mcp_revoke_session", { id });
      await loadSessions();
    } catch (e) {
      app.toast(String(e));
    }
  }

  // Icons (by address) that did not load: the bot icon shows instead.
  let badIcon = $state<Record<string, boolean>>({});

  function siteHost(site?: string | null): string | null {
    const host = (site ?? "").trim().replace(/^[a-z]+:\/\//i, "").split(/[/?#:]/)[0].replace(/\.+$/, "").toLowerCase();
    return /^[a-z0-9.-]+\.[a-z]{2,}$/.test(host) && !host.includes("..") ? host : null;
  }
  // Icons fetched and cached via the server + local cache (same path as profile links).
  let siteIcons = $state<Record<string, string>>({});
  const askedIcons = new Set<string>();
  $effect(() => {
    for (const s of sessions ?? []) {
      const host = siteHost(s.site);
      if (!host || askedIcons.has(host)) continue;
      askedIcons.add(host);
      siteFavicon(host).then((u) => {
        if (u) siteIcons[host] = u;
        else askedIcons.delete(host);
      });
    }
  });
  /** The cached/server icon for the site, or null while loading / when none. */
  function favicon(site?: string | null): string | null {
    const host = siteHost(site);
    if (!host) return null;
    return siteIcons[host] ?? cachedFavicon(host) ?? null;
  }

  function sessionStatus(s: McpSession): string {
    const parts: string[] = [];
    if (s.client_name && s.client_name !== s.name) {
      parts.push(s.client_name);
    }
    if (s.site) {
      parts.push(s.site);
    }
    parts.push(s.kind === "oauth" ? t("sp.mcp.sessions.oauth") : t("sp.mcp.sessions.token"));
    const ts = s.last_used_at ?? s.created_at;
    if (ts) {
      parts.push(whenMs(ts, t, tf));
    }
    return parts.join(" · ");
  }
</script>

<PluginHost page="integrations">
  <div class="col">
    {#if tab === 1 && onWeb() && !signedIn}
      <div class="out">
        <p class="notice">{t("sp.mcp.signed_out_notice")}</p>
        <Button onclick={() => app.openSettings("account")}>{t("account.signin.button")}</Button>
      </div>
    {:else if tab === 0}
      <Rows>
        <Row label={t("sp.discord")} info={t("sp.discord.desc")}>
          <Tog on={app.config.integrations.discord_presence} onchange={(v) => app.setConfig((c) => { c.integrations.discord_presence = v; })} label={t("sp.discord")} />
        </Row>
        {#if app.config.integrations.discord_presence}
          {#if !remoteClient}
            <Row label={t("sp.discord.mode")} info={desktopDiscordMode === "direct" ? t("sp.discord.mode.direct_desktop.desc") : t("sp.discord.mode.local.desc")}>
              <Segmented
                value={desktopDiscordMode}
                options={[
                  { value: "local", label: t("sp.discord.mode.local") },
                  { value: "direct", label: t("sp.discord.mode.direct") }
                ]}
                onpick={(v) => {
                  app.setConfig((c) => { c.integrations.discord_desktop_mode = v; });
                  loadDiscord();
                }}
              />
            </Row>
          {:else}
            <Row label={t("sp.discord.mode")} info={mobileDiscordMode === "direct" ? t("sp.discord.mode.direct.desc") : t("sp.discord.mode.relay.desc")}>
              <Segmented
                value={mobileDiscordMode}
                options={[
                  { value: "relay", label: t("sp.discord.mode.relay") },
                  { value: "direct", label: t("sp.discord.mode.direct") }
                ]}
                onpick={(v) => {
                  app.setConfig((c) => { c.integrations.discord_mobile_mode = v; });
                  loadDiscord();
                }}
              />
            </Row>
            {#if mobileDiscordMode === "relay"}
              {#if !signedIn}
                <Row label={t("sp.discord.relay.status")} info={t("sp.discord.relay.signin")}>
                  <Button onclick={() => app.openSettings("account")}>{t("account.signin.button")}</Button>
                </Row>
              {:else}
                <div class="srow stat">
                  {discordStatus.desktop_name
                    ? tf("sp.discord.relay.online", { device: discordStatus.desktop_name })
                    : t("sp.discord.relay.waiting")}
                </div>
              {/if}
            {/if}
          {/if}
          {#if directDiscord && !phone}
            {#if discordStatus.has_token || discordStatus.can_login}
              <Row label={t("sp.discord.account")} info={discordDirectStatusText}>
                {#if discordStatus.has_token}
                  <Button onclick={clearDiscordToken}>{t("sp.discord.disconnect")}</Button>
                {/if}
                {#if discordStatus.can_login && (!discordStatus.has_token || discordStatus.state === "auth_failed")}
                  <Button onclick={openDiscordLogin}>{discordStatus.has_token ? t("sp.discord.relogin") : t("sp.discord.login")}</Button>
                {/if}
              </Row>
            {/if}
            {#if (!discordStatus.can_login && (!discordStatus.has_token || discordStatus.state === "auth_failed")) || adv.on}
              <Row label={t("sp.discord.token")} info={t("sp.discord.token.desc")}>
                <div class="row-controls">
                  <Field
                    bind:value={discordToken}
                    masked={true}
                    placeholder={discordStatus.has_token ? t("sp.discord.token.saved_placeholder") : t("sp.discord.token.placeholder")}
                    width={190}
                    onenter={saveDiscordToken}
                    label={t("sp.discord.token")}
                  />
                  <Button onclick={saveDiscordToken} disabled={!discordToken.trim()}>{t("sp.discord.token.save")}</Button>
                </div>
              </Row>
            {/if}
            {#if signedIn && (discordStatus.has_token || app.config.integrations.discord_sync_token)}
              <Row label={t("sp.discord.sync_token")} info={t("sp.discord.sync_token.desc")}>
                <Tog
                  on={Boolean(app.config.integrations.discord_sync_token)}
                  onchange={(v) => app.setConfig((c) => { c.integrations.discord_sync_token = v; })}
                  label={t("sp.discord.sync_token")}
                />
              </Row>
            {/if}
          {/if}
          {#if !remoteClient}
            <Row label={t("sp.discord.relay")} info={t("sp.discord.relay.desc")}>
              <Tog on={app.config.integrations.discord_relay ?? true} onchange={(v) => app.setConfig((c) => { c.integrations.discord_relay = v; })} label={t("sp.discord.relay")} />
            </Row>
          {/if}
          <!-- Phones too: direct, or through Desktop relay (the desktop shows this phone's button). -->
          {#if !remoteClient || !onWeb()}
            <Row label={t("sp.discord.jam")} info={t("sp.discord.jam.desc")}>
              <Tog on={app.config.integrations.discord_jam_invite} onchange={(v) => app.setConfig((c) => { c.integrations.discord_jam_invite = v; })} label={t("sp.discord.jam")} />
            </Row>
          {/if}
        {/if}
        {#if !remoteClient || mobileDiscordMode === "direct"}
          <Row label={t("sp.discord.id")} info={idDesc}>
            <Field bind:value={discordId} onenter={(v) => app.setConfig((c) => { c.integrations.discord_client_id = v.trim(); })} onblur={(v) => v.trim() !== app.config.integrations.discord_client_id && app.setConfig((c) => { c.integrations.discord_client_id = v.trim(); })} label={t("sp.discord.id")} />
          </Row>
        {/if}
      </Rows>
      <AdvHint global />
    {:else if tab === 2}
      <Rows>
        <Row label={t("sp.deck")} info={t("sp.deck.desc")}>
          <Tog on={app.config.desktop.stream_deck ?? false} onchange={(v) => app.setConfig((c) => { c.desktop.stream_deck = v; })} label={t("sp.deck")} />
        </Row>
      </Rows>
    {:else}
      <Rows>
        <Row label={t("sp.mcp")} info={onWeb() || phone ? modeDesc : t("sp.mcp.desc")}>
          <Tog
            on={mcp.enabled}
            onchange={(v) => app.setConfig((c) => {
              c.mcp.enabled = v;
              if (phone || (v && signedIn && !c.mcp.local_override)) {
                c.mcp.mode = "server";
                c.mcp.local_override = false;
              }
            })}
            label={t("sp.mcp")}
          />
        </Row>
      </Rows>
      {#if mcp.enabled}
        {#if !adv.on}
          <div class="simple-mcp" transition:advGrow>
            <Rows spaced>
              {#if info.url}
                <Row label={t("sp.mcp.url")} info={!local ? `${info.url}: ${t("sp.mcp.url.quick")}` : info.url}>
                  <Button onclick={() => copy(info.url)}>{t("sp.mcp.copy")}</Button>
                </Row>
              {/if}
              {#if info.url && info.token}
                <Row label={t("sp.mcp.token")} info={t("sp.mcp.token.desc")}>
                  <Button onclick={() => copy(info.config)}>{t("sp.mcp.copy_config")}</Button>
                  <Button onclick={() => copy(info.token)}>{t("sp.mcp.copy_token")}</Button>
                </Row>
              {:else if !local && signedIn}
                <Row label={t("sp.mcp.token")} info={t("sp.mcp.token.server_desc")}>
                  <Button onclick={create}>{info.token_loading ? t("sp.mcp.creating") : t("sp.mcp.create_token")}</Button>
                </Row>
              {/if}
              <div class="srow stat" class:warn={!!info.error}>{status}</div>
            </Rows>
          </div>
        {:else}
          {#if !onWeb() && !phone}
            <div class="vis" transition:advGrow>
              <McpModeVisual />
            </div>
          {/if}

          <SectionLabel text={t("sp.mcp.access")} />
          <Rows>
            {#each AREAS as [area, label, desc, write] (area)}
              <Row label={t(label)} info={t(desc)}>
                {#if area === "settings"}
                  <div class="row-controls">
                    <Tog
                      on={access("settings") !== "none"}
                      onchange={(on) => {
                        const next = on ? lastNonNoneSettings : "none";
                        app.setConfig((c) => {
                          const m = c.mcp as typeof mcp;
                          m.access = { ...(m.access ?? {}), settings: next };
                        });
                      }}
                      label={t("sp.mcp.access.settings")}
                    />
                    <Segmented
                      value={access(area)}
                      options={[
                        { value: "none" as Access, label: t("sp.mcp.access.none") },
                        { value: "read" as Access, label: t("sp.mcp.access.read") },
                        { value: "write" as Access, label: t("sp.mcp.access.write") }
                      ]}
                      onpick={(v) => {
                        if (v !== "none") lastNonNoneSettings = v;
                        app.setConfig((c) => {
                          const m = c.mcp as typeof mcp;
                          m.access = { ...(m.access ?? {}), [area]: v };
                        });
                      }}
                    />
                  </div>
                {:else}
                  <Segmented
                    value={access(area)}
                    options={[
                      { value: "none" as Access, label: t("sp.mcp.access.none") },
                      { value: "read" as Access, label: t("sp.mcp.access.read") },
                      ...(write ? [{ value: "write" as Access, label: t("sp.mcp.access.write") }] : [])
                    ]}
                    onpick={(v) =>
                      app.setConfig((c) => {
                        const m = c.mcp as typeof mcp;
                        m.access = { ...(m.access ?? {}), [area]: v };
                      })}
                  />
                {/if}
              </Row>
            {/each}
          </Rows>
          <!-- Through the server, MCP enabled + permissions sync across all devices; "On this computer" stays separate. -->
          {#if !local && signedIn}
            <div class="srow stat">{t("sp.mcp.access.synced")}</div>
          {:else if local && signedIn}
            <div class="srow stat">{t("sp.mcp.access.local_only")}</div>
          {/if}
          {#if !onWeb() && access("plugins") === "write"}<RiskNote />{/if}

          <SectionLabel text={t("sp.mcp.connection")} />
          <Rows>
            {#if info.url}
              <Row label={t("sp.mcp.url")} info={!local ? `${info.url}: ${t("sp.mcp.url.quick")}` : info.url}>
                <Button onclick={() => copy(info.url)}>{t("sp.mcp.copy")}</Button>
              </Row>
            {/if}
            {#if info.url && info.token}
              <Row label={t("sp.mcp.token")} info={t("sp.mcp.token.desc")}>
                <Button onclick={() => copy(info.token)}>{t("sp.mcp.copy_token")}</Button>
                <Button onclick={() => copy(info.config)}>{t("sp.mcp.copy_config")}</Button>
                {#if !local && signedIn}
                  <Field bind:value={tokenName} placeholder={t("sp.mcp.token.name_placeholder")} width={180} />
                {/if}
                <Button onclick={rotate}>{t("sp.mcp.rotate")}</Button>
                {#if !onWeb() && !local}
                  <Button onclick={openWeb}>{t("sp.mcp.open_web")}</Button>
                {/if}
              </Row>
            {:else if !local && signedIn}
              <Row label={t("sp.mcp.token")} info={t("sp.mcp.token.server_desc")}>
                <Field bind:value={tokenName} placeholder={t("sp.mcp.token.name_placeholder")} width={180} />
                <Button onclick={create}>{info.token_loading ? t("sp.mcp.creating") : t("sp.mcp.create_token")}</Button>
                {#if !onWeb()}
                  <Button onclick={openWeb}>{t("sp.mcp.open_web")}</Button>
                {/if}
              </Row>
            {/if}
            <div class="srow stat" class:warn={!!info.error}>{status}</div>
          </Rows>

          {#if signedIn && (!local || onWeb())}
            <SectionLabel text={t("sp.mcp.sessions")} />
            <Rows>
              {#if sessions === null}
                <div class="srow pad"><Spin label={t("sp.mcp.sessions.loading")} /></div>
              {:else if sessions.length === 0}
                <div class="srow dim13">{t("sp.mcp.sessions.empty")}</div>
              {:else}
                {#each sessions as s (s.id)}
                  <div class="srow">
                    {#if editingId === s.id}
                      <div class="inline-edit">
                        <Field bind:value={editName} placeholder={t("sp.mcp.sessions.rename")} width={180} onenter={() => saveRename(s.id)} />
                        <Button onclick={() => saveRename(s.id)}>{t("sp.mcp.sessions.save")}</Button>
                        <Button onclick={() => (editingId = null)}>{t("dialog.cancel")}</Button>
                      </div>
                    {:else}
                      <RowBase label={s.name} status={sessionStatus(s)}>
                        {#snippet leading()}
                          <span class="dicon">
                            {#if favicon(s.site) && !badIcon[favicon(s.site) ?? ""]}
                              <img src={favicon(s.site)} alt="" width="22" height="22" loading="lazy" referrerpolicy="no-referrer" onerror={(e) => (badIcon[(e.currentTarget as HTMLImageElement).getAttribute("src") ?? ""] = true)} />
                            {:else}
                              <Icon name="bot" size={20} color="rgba(255,255,255,.55)" />
                            {/if}
                          </span>
                        {/snippet}
                        <IconButton name="pencil" size={14} label={t("sp.mcp.sessions.rename")} onclick={() => startRename(s)} />
                        <IconButton name="trash-2" size={15} color="var(--danger)" label={t("sp.mcp.sessions.revoke")} onclick={() => revoke(s.id)} />
                      </RowBase>
                    {/if}
                  </div>
                {/each}
              {/if}
            </Rows>
          {/if}
        {/if}
      {/if}
      <AdvHint global />
    {/if}
  </div>
</PluginHost>

<style>
  .col { display: flex; flex-direction: column; }
  .vis { margin-top: 8px; }
  .stat { padding: 8px 2px; font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .55); }
  .stat.warn { color: var(--warn); }
  .row-controls { display: flex; align-items: center; gap: 12px; }
  .out { display: flex; flex-direction: column; align-items: flex-start; gap: 12px; padding: 20px 0; }
  .notice { font-size: calc(13.5px * var(--k)); color: rgba(255, 255, 255, .7); margin: 0; line-height: 1.5; }
  .dicon { width: 40px; height: 40px; border-radius: 8px; background: rgba(255, 255, 255, .04); display: grid; place-items: center; overflow: hidden; }
  .dicon img { width: 22px; height: 22px; object-fit: contain; border-radius: 4px; }
  .pad { padding: 14px 0; font-size: calc(13px * var(--k)); }
  .dim13 { font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .55); padding: 10px 0; }
  .inline-edit { display: flex; align-items: center; gap: 8px; padding: 10px 0; width: 100%; }
</style>
