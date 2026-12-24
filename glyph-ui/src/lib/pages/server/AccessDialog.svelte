<script lang="ts">
  // Server dashboard: ban someone (account, device or address) or give an
  // exception from the automatic limits. Same choices as `glyph ban` and
  // `glyph grace`. A ban of an account first asks the server what it covers.
  import DetailDialog from "../lists/DetailDialog.svelte";
  import Button from "../../components/Button.svelte";
  import Field from "../../settings/Field.svelte";
  import Segmented from "../../settings/Segmented.svelte";
  import Tog from "../../settings/Tog.svelte";
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { adminCall } from "../../admin/admin.svelte";
  import type { AccessAsk, Ban, BanRequest, GraceRequest } from "../../admin/api";

  let { ask, busy, close, ban, grace }: {
    ask: AccessAsk; busy: boolean; close: () => void;
    ban: (b: BanRequest) => void; grace: (g: GraceRequest) => void;
  } = $props();

  const H = 60, D = 1440;
  /** Minutes; 0 = no end (bans only). */
  let banFor = $state(0);
  let graceFor = $state(D);
  let note = $state("");
  let value = $state("");
  let ip = $state(true);
  let hardware = $state(true);
  let who = $state<"me" | "account" | "ip">("me");
  const isBan = $derived(ask.mode === "ban");
  const banTimes = $derived([
    { value: D, label: tf("admin.dur.h", { n: 24 }) }, { value: 7 * D, label: tf("admin.dur.d", { n: 7 }) },
    { value: 30 * D, label: tf("admin.dur.d", { n: 30 }) }, { value: 0, label: t("admin.dur.forever") },
  ]);
  const graceTimes = $derived([
    { value: 2 * H, label: tf("admin.dur.h", { n: 2 }) }, { value: D, label: tf("admin.dur.h", { n: 24 }) },
    { value: 7 * D, label: tf("admin.dur.d", { n: 7 }) }, { value: 30 * D, label: tf("admin.dur.d", { n: 30 }) },
  ]);
  const whoOptions = $derived([
    { value: "me" as const, label: t("admin.grace.who.me") },
    { value: "account" as const, label: t("admin.grace.who.account") },
    { value: "ip" as const, label: t("admin.grace.who.ip") },
  ]);
  const needsIp = $derived(ask.mode === "ban" ? ask.who === "ip" : !ask.handle && who === "ip");
  const needsHandle = $derived(ask.mode === "grace" && !ask.handle && who === "account");
  const typed = $derived(value.trim().replace(/^@/, ""));
  const ready = $derived(needsIp ? /^[0-9a-f:.]{2,45}(\/\d{1,3})?$/i.test(typed) : needsHandle ? /^[a-z0-9_]{3,20}$/i.test(typed) : true);
  const title = $derived(
    ask.mode === "grace" ? (ask.handle ? tf("admin.grace.title", { handle: ask.handle }) : t("admin.grace.add"))
    : ask.who === "account" ? tf("admin.ban.title", { handle: ask.handle })
    : ask.who === "device" ? tf("admin.ban.device.title", { device: ask.device.name })
    : t("admin.bans.add"),
  );
  const info = $derived(
    ask.mode === "grace" ? t("admin.grace.note")
    : ask.who === "account" ? t("admin.ban.body")
    : ask.who === "device" ? t("admin.ban.device.body")
    : t("admin.ban.ip.info"),
  );

  // What an account ban covers, asked from the server without saving.
  let preview = $state<string | null>(null);
  let seq = 0;
  $effect(() => {
    if (ask.mode !== "ban" || ask.who !== "account") return;
    const id = ++seq;
    adminCall<{ changed: Ban[] }>("POST", "bans", { target: "account", value: ask.handle, ip, hardware, dry_run: true }).then((r) => {
      if (id !== seq) return;
      const of = (k: string) => r.changed.filter((b) => b.kind === k).length;
      preview = r.changed.length ? tf("admin.ban.preview", { a: of("account"), i: of("ip_hash"), d: of("hardware") }) : t("admin.ban.nothing");
    }, () => { if (id === seq) preview = null; });
  });

  function submit() {
    if (!ready || busy) return;
    const text = note.trim() || null;
    if (ask.mode === "grace") {
      grace({ target: ask.handle ? "account" : who, value: ask.handle ?? (who === "me" ? "" : typed), minutes: graceFor, note: text });
      return;
    }
    const rest = { reason: text, days: banFor ? banFor / D : null };
    if (ask.who === "account") ban({ target: "account", value: ask.handle, ip, hardware, ...rest });
    else if (ask.who === "device") ban({ target: "device", value: ask.handle, device: ask.device.id, ...rest });
    else ban({ target: "ip", value: typed, ...rest });
  }
</script>

<DetailDialog {title} {close}>
  <div class="body">
    <p class="info">{info}</p>
    {#if ask.mode === "grace" && !ask.handle}
      <div class="block">
        <span class="l">{t("admin.grace.who")}</span>
        <Segmented value={who} options={whoOptions} onpick={(v) => { who = v; value = ""; }} fill={app.compact} />
        {#if who === "me"}<span class="s">{t("admin.grace.me.info")}</span>{/if}
      </div>
    {/if}
    {#if needsIp}
      <div class="block">
        <span class="l">{t("admin.form.ip")}</span>
        <Field bind:value width="100%" placeholder="203.0.113.7" label={t("admin.form.ip")} onenter={submit} />
      </div>
    {:else if needsHandle}
      <Field bind:value width="100%" placeholder="@handle" label={t("admin.grace.who.account")} onenter={submit} />
    {/if}
    <div class="block">
      <span class="l">{t("admin.form.duration")}</span>
      {#if isBan}
        <Segmented value={banFor} options={banTimes} onpick={(v) => (banFor = v)} fill={app.compact} />
      {:else}
        <Segmented value={graceFor} options={graceTimes} onpick={(v) => (graceFor = v)} fill={app.compact} />
      {/if}
    </div>
    {#if ask.mode === "ban" && ask.who === "account"}
      <div class="tr">
        <span class="tx"><span class="l">{t("admin.ban.with_ip")}</span><span class="s">{t("admin.ban.with_ip.info")}</span></span>
        <Tog on={ip} onchange={(v) => (ip = v)} label={t("admin.ban.with_ip")} />
      </div>
      <div class="tr">
        <span class="tx"><span class="l">{t("admin.ban.with_hw")}</span><span class="s">{t("admin.ban.with_hw.info")}</span></span>
        <Tog on={hardware} onchange={(v) => (hardware = v)} label={t("admin.ban.with_hw")} />
      </div>
    {/if}
    <div class="block">
      <span class="l">{t("admin.form.note")}</span>
      <Field bind:value={note} width="100%" mono={false} label={t("admin.form.note")} onenter={submit} />
      <span class="s">{t("admin.form.note.info")}</span>
    </div>
    {#if preview}<div class="preview">{preview}</div>{/if}
  </div>
  <div class="foot">
    <Button kind="text" onclick={close}>{t("common.cancel")}</Button>
    <Button kind={isBan ? "danger" : "primary"} icon={isBan ? "ban" : undefined} disabled={busy || !ready} onclick={submit}>{t(isBan ? "admin.ban.ok" : "admin.grace.give")}</Button>
  </div>
</DetailDialog>

<style>
  .body { min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding: 0 20px 4px; display: flex; flex-direction: column; gap: 16px; }
  .info { margin: 0; font-size: var(--sm); line-height: 1.45; color: var(--dim); }
  .block { display: flex; flex-direction: column; align-items: flex-start; gap: 7px; }
  .l { font-size: var(--sm); font-weight: 500; color: var(--text); }
  .s { font-size: var(--xs); color: var(--faint); }
  .tr { display: flex; align-items: center; gap: 16px; }
  .tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .preview { padding: 10px 12px; border-radius: 8px; background: rgba(255, 255, 255, .05); font-size: var(--sm); color: var(--dim); }
  .foot { flex: none; display: flex; justify-content: flex-end; align-items: center; gap: 8px; padding: 16px 20px 20px; }
  :global(html.compact) .foot :global(.btn) { flex: 1; height: 40px; }
</style>
