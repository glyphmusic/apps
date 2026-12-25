<script lang="ts">
  // Server > Messages: writes to every Glyph app. The message opens there as a
  // dialog, right away in open apps and, if wanted, once for everyone who
  // opens Glyph later.
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { adminCall } from "../../admin/admin.svelte";
  import type { AnnouncementsResponse, KeptAnnouncement } from "../../admin/api";
  import Button from "../../components/Button.svelte";
  import SectionTitle from "../../components/SectionTitle.svelte";
  import Field from "../../settings/Field.svelte";
  import Segmented from "../../settings/Segmented.svelte";
  import Tog from "../../settings/Tog.svelte";

  let { kept = $bindable(), busy, act }: {
    kept: KeptAnnouncement[] | null; busy: boolean; act: <T>(run: () => Promise<T>, ok?: string) => Promise<T | null>;
  } = $props();

  let title = $state("");
  let text = $state("");
  let keep = $state(false);
  let days = $state(30);
  const DAYS = $derived([7, 30, 90].map((n) => ({ value: n, label: tf("admin.messages.days", { n }) })));
  const ready = $derived(!!text.trim() && title.trim().length <= 120 && !busy);

  function send() {
    const body = { title: title.trim(), text: text.trim(), keep, ...(keep ? { days } : {}) };
    app.ask({
      title: t("admin.messages.ask"),
      body: `${body.title ? `${body.title}\n` : ""}${body.text}\n\n${t(keep ? "admin.messages.keep.info" : "admin.messages.now.info")}`,
      ok: t("admin.messages.send"),
      run: async () => {
        const r = await act(() => adminCall<AnnouncementsResponse>("POST", "announcements", body));
        if (!r) return;
        kept = r.announcements;
        title = text = "";
        app.toast(tf("admin.messages.sent", { n: r.sent ?? 0 }));
      },
    });
  }
  async function remove(m: KeptAnnouncement) {
    const r = await act(() => adminCall<AnnouncementsResponse>("POST", "announcements/remove", { id: m.id }), t("admin.done"));
    if (r) kept = r.announcements;
  }
</script>

<div class="wrap">
  <section class="sec">
    <SectionTitle icon="message-square-more" title={t("admin.messages.new")} />
    <Field bind:value={title} width="100%" height={40} mono={false} placeholder={t("admin.messages.title")} />
    <textarea bind:value={text} rows={5} maxlength={2000} placeholder={t("admin.messages.text")} aria-label={t("admin.messages.text")}></textarea>
    <div class="row">
      <span class="lt">
        <span>{t("admin.messages.keep")}</span>
        <span class="info">{t(keep ? "admin.messages.keep.info" : "admin.messages.now.info")}</span>
      </span>
      <Tog on={keep} onchange={(v) => (keep = v)} label={t("admin.messages.keep")} />
    </div>
    <div class="foot">
      {#if keep}<Segmented value={days} options={DAYS} onpick={(v) => (days = v)} />{/if}
      <span class="send"><Button kind="primary" onclick={send} disabled={!ready}>{t("admin.messages.send")}</Button></span>
    </div>
  </section>

  <section class="sec">
    <SectionTitle icon="clock" title={t("admin.messages.kept")} />
    {#each kept ?? [] as m (m.id)}
      <div class="row">
        <span class="lt">
          <span>{m.title || m.text}</span>
          <span class="info">{#if m.title}{m.text}<br />{/if}{tf("admin.bans.until", { d: new Date(m.until).toLocaleDateString() })}</span>
        </span>
        <Button kind="text" onclick={() => void remove(m)} disabled={busy}>{t("admin.messages.remove")}</Button>
      </div>
    {:else}
      <div class="info">{t("admin.messages.none")}</div>
    {/each}
  </section>
</div>

<style>
  .wrap { display: flex; flex-direction: column; gap: 26px; max-width: 640px; }
  .sec { min-width: 0; display: flex; flex-direction: column; gap: 10px; }
  textarea { width: 100%; padding: 10px; border: 0; outline: 0; border-radius: 8px; background: rgba(255, 255, 255, .06); color: #fff; font-family: inherit; font-size: calc(13px * var(--k)); line-height: 1.45; resize: vertical; transition: background-color .15s ease-out; }
  textarea:focus { background: rgba(255, 255, 255, .1); }
  textarea::placeholder { color: rgba(255, 255, 255, .3); }
  .row { display: flex; align-items: center; gap: 14px; min-height: 48px; font-size: var(--sm); }
  .lt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; overflow-wrap: anywhere; }
  .info { font-size: var(--xs); line-height: 1.4; color: var(--dim); }
  .foot { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .send { margin-left: auto; }
</style>
