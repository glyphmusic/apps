<script lang="ts">
  // settings/sources.rs content: Playback > Content. Shuffle style, skip
  // unplayable, patient search, statistics, private listening, explicit, radio (off + tip when
  // the server has no Last.fm key) and, under a hairline, the artists hidden
  // with "Don't show this artist" as chips (h 28, pl 10, pr 6, radius 8,
  // white 6 %, border white 8 %, 12.5 px) with an eye to show them again.
  import { onMount } from "svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { t, tf } from "../i18n.svelte";
  import Icon from "../components/Icon.svelte";
  import Button from "../components/Button.svelte";
  import { tip } from "../ui.svelte";
  import Row from "./Row.svelte";
  import Rows from "./Rows.svelte";
  import Tog from "./Tog.svelte";
  import Segmented from "./Segmented.svelte";
  import Select from "./Select.svelte";
  import { PRIVATE_MINUTES, setPrivate } from "../overlays/private.svelte";
  import { sleepLabel } from "../overlays/sleep.svelte";
  import ShuffleVisual from "./ShuffleVisual.svelte";
  import PluginHost from "./PluginHost.svelte";
  import AppOnly from "./AppOnly.svelte";
  import AdvHint from "./AdvHint.svelte";
  import { onWeb } from "../web";
  import { errText, pickFiles, saveText } from "./util";
  import type { MediaButton } from "../api/types";

  let radio = $state<{ on: boolean; ok: boolean | null }>({ on: false, ok: null });
  let hidden = $state<string[]>([]);
  onMount(() => {
    backend().call<typeof radio>("radio_state").then((r) => r && (radio = r));
    loadHidden();
  });
  async function loadHidden() { hidden = (await backend().call<string[]>("hidden_artists")) ?? []; }
  async function show(name: string) {
    // The row leaves the list: that is the confirmation.
    await backend().call("toggle_hidden_artist", { name });
    loadHidden();
  }
  function setRadio(on: boolean) { radio.on = on; backend().call("set_radio", { on }); }
  const mediaButtonOptions = $derived<{ value: MediaButton; label: string }[]>([
    { value: "like", label: t("sp.media_buttons.like") },
    { value: "download", label: t("sp.media_buttons.download") },
    { value: "shuffle", label: t("sp.media_buttons.shuffle") },
    { value: "repeat", label: t("sp.media_buttons.repeat") },
    { value: "speed", label: t("sp.media_buttons.speed") },
  ]);
  function mediaButtons(): MediaButton[] {
    const value = app.config.playback.media_buttons;
    if (Array.isArray(value)) return value as MediaButton[];
    if (value === "modes") return ["shuffle", "repeat"];
    return ["like"];
  }
  function toggleMediaButton(button: MediaButton) {
    const selected = mediaButtons();
    if (!selected.includes(button) && selected.length >= 2) return;
    const next = selected.includes(button) ? selected.filter((item) => item !== button) : [...selected, button];
    app.setConfig((c) => { c.playback.media_buttons = next; });
  }
  const tasteOn = $derived(app.config.taste?.enabled !== false);
  const serverCollab = $derived(app.config.taste?.server_collab !== false);
  const metaEnrich = $derived(app.config.taste?.metadata_enrichment !== false);
  const drift = $derived(app.config.taste?.drift_radio === true);
  function setTaste(patch: Partial<{ enabled: boolean; server_collab: boolean; metadata_enrichment: boolean; drift_radio: boolean }>) {
    app.setConfig((c) => {
      c.taste = {
        ...c.taste,
        enabled: c.taste?.enabled ?? true,
        server_collab: c.taste?.server_collab ?? true,
        metadata_enrichment: c.taste?.metadata_enrichment ?? true,
        ...patch,
      };
    });
  }
  // Taste file: the Taste Profile to keep or to bring to another device.
  async function exportTaste() {
    const file = await backend().call<{ name: string; text: string }>("taste_export");
    if (file) { saveText(file.name, file.text, "application/json"); app.toast(t("toast.taste_exported")); }
  }
  async function importTaste() {
    const [f] = await pickFiles(".json");
    if (!f) return;
    try {
      const r = await backend().call<{ imported: number }>("taste_import", { text: f.text });
      if (r) app.toast(tf("toast.taste_imported", { n: r.imported }));
    } catch (e) { app.toastProblem(`${t("toast.taste_import_failed")} · ${errText(e)}`); }
  }
  // Private listening: off, the next song, or a while (not saved).
  const privateValue = $derived(app.privateListen?.nextSong ? "song" : app.privateListen?.indefinite ? "always" : app.privateListen?.mins ? String(app.privateListen.mins) : "off");
  const privateOptions = $derived([
    { value: "off", label: t("private.setting.off") },
    { value: "song", label: t("private.next_song") },
    { value: "always", label: t("private.always") },
    ...PRIVATE_MINUTES.map((m) => ({ value: String(m), label: sleepLabel(m) })),
  ]);
  function pickPrivate(v: string) { setPrivate(v === "off" ? null : v === "song" ? "song" : v === "always" ? "always" : Number(v)); }
  function openTasteProfile() {
    app.settingsOpen = false;
    app.navigate("taste");
  }
</script>

<PluginHost page="playback.content">
  <div class="col">
    <ShuffleVisual />
    <Rows>
      {#if app.platform === "android"}
      <Row label={t("sp.other_apps")} info={t("sp.other_apps.desc")}>
        <Tog on={app.config.playback.pause_for_others !== false} onchange={(v) => app.setConfig((c) => { c.playback.pause_for_others = v; })} label={t("sp.other_apps")} />
      </Row>
      {/if}
      <Row label={t("sp.explicit")} info={t("sp.explicit.desc")}>
        <Tog on={app.config.audio.hide_explicit} onchange={(v) => app.setConfig((c) => { c.audio.hide_explicit = v; })} label={t("sp.explicit")} />
      </Row>
      <Row label={t("sp.radio")} info={radio.ok === false && !drift ? t("radio.off") : t("sp.radio.desc")}>
        <Tog on={radio.on} disabled={radio.ok === false && !drift} why={t("radio.off")} onchange={setRadio} label={t("sp.radio")} />
      </Row>
      <Row label={t("sp.recommendations")} info={t("sp.recommendations.desc")}>
        <Tog on={app.config.ui.recommendations !== false} onchange={(v) => app.setConfig((c) => { c.ui.recommendations = v; })} label={t("sp.recommendations")} />
      </Row>
      <Row label={t("sp.taste")} info={t("sp.taste.desc")}>
        <Tog on={tasteOn} onchange={(v) => setTaste({ enabled: v })} label={t("sp.taste")} />
      </Row>
      <Row label={t("sp.taste_profile")} info={t("sp.taste_profile.desc")}>
        <Button icon="sparkles" onclick={openTasteProfile}>{t("taste.title")}</Button>
      </Row>
      <Row label={t("private.title")} info={t("private.setting.desc")}>
        <Select value={privateValue} options={privateOptions} onpick={pickPrivate} />
      </Row>
    </Rows>
    <Rows>
      <Row label={t("sp.hidden")} info={hidden.length ? t("sp.hidden.desc") : t("sp.hidden.none")}>
        <div class="chips">
          {#each hidden as name (name)}
            <span class="chip">
              <span>{name}</span>
              <button class="eye" onclick={() => show(name)} use:tip={t("ctx.show_artist")} aria-label={t("ctx.show_artist")}><Icon name="eye" size={12} color="rgba(255,255,255,.7)" /></button>
            </span>
          {/each}
        </div>
      </Row>
    </Rows>
    {#if onWeb()}<AppOnly />{/if}
    <AdvHint>
      <Rows>
        <Row label={t("sp.skip_unplayable")} info={t("sp.skip_unplayable.desc")}>
          <Tog on={app.config.playback.skip_unplayable} onchange={(v) => app.setConfig((c) => { c.playback.skip_unplayable = v; })} label={t("sp.skip_unplayable")} />
        </Row>
        {#if app.platform === "android"}
        <Row label={t("sp.other_apps_resume")} info={t("sp.other_apps_resume.desc")}>
          <Tog on={app.config.playback.resume_after_others !== false} disabled={app.config.playback.pause_for_others === false} why={t("sp.other_apps.off_why")} onchange={(v) => app.setConfig((c) => { c.playback.resume_after_others = v; })} label={t("sp.other_apps_resume")} />
        </Row>
        <Row label={t("sp.media_buttons")} info={t("sp.media_buttons.desc")}>
          <div class="media-button-picker">
            {#each mediaButtonOptions as option (option.value)}
              {@const selected = mediaButtons()}
              <button class:selected={selected.includes(option.value)} aria-pressed={selected.includes(option.value)} disabled={!selected.includes(option.value) && selected.length >= 2} type="button" onclick={() => toggleMediaButton(option.value)}>{option.label}</button>
            {/each}
          </div>
        </Row>
        {/if}
        {#if !onWeb()}
        <Row label={t("sp.patient_search")} info={t("sp.patient_search.desc")}>
          <Tog on={app.config.playback.patient_search} onchange={(v) => app.setConfig((c) => { c.playback.patient_search = v; })} label={t("sp.patient_search")} />
        </Row>
        {/if}
        <Row label={t("sp.stats")} info={t("sp.stats.desc")}>
          <Tog on={app.config.stats.enabled} onchange={(v) => app.setConfig((c) => { c.stats.enabled = v; })} label={t("sp.stats")} />
        </Row>
        <Row label={t("sp.drift")} info={t("sp.drift.desc")}>
          <Tog on={drift} disabled={!tasteOn} why={t("sp.taste.off_why")} onchange={(v) => { setTaste({ drift_radio: v }); if (v) setRadio(true); }} label={t("sp.drift")} />
        </Row>
        <Row label={t("sp.taste_server")} info={t("sp.taste_server.desc")}>
          <Tog on={serverCollab} disabled={!tasteOn} why={t("sp.taste.off_why")} onchange={(v) => setTaste({ server_collab: v })} label={t("sp.taste_server")} />
        </Row>
        <Row label={t("sp.taste_meta")} info={t("sp.taste_meta.desc")}>
          <Tog on={metaEnrich} disabled={!tasteOn} why={t("sp.taste.off_why")} onchange={(v) => setTaste({ metadata_enrichment: v })} label={t("sp.taste_meta")} />
        </Row>
        <Row label={t("sp.taste_file")} info={t("sp.taste_file.desc")}>
          <div class="btns">
            <Button onclick={exportTaste}>{t("sp.taste_file.export")}</Button>
            <Button onclick={importTaste}>{t("sp.taste_file.import")}</Button>
          </div>
        </Row>
      </Rows>
    </AdvHint>
  </div>
</PluginHost>

<style>
  .col { display: flex; flex-direction: column; gap: 10px; }
  .btns { display: flex; gap: 8px; }
  .media-button-picker { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 6px; max-width: min(540px, 100%); }
  .media-button-picker button { border: 1px solid transparent; border-radius: 8px; padding: 7px 10px; color: rgba(255,255,255,.7); background: rgba(255,255,255,.05); cursor: pointer; }
  .media-button-picker button.selected { color: #fff; background: var(--accent, rgba(255,255,255,.2)); border-color: transparent; }
  .media-button-picker button:disabled { opacity: .38; cursor: not-allowed; }
  .chips { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 6px; max-width: 320px; }
  .chip { height: 28px; padding: 0 5px 0 10px; display: flex; align-items: center; gap: 6px; border-radius: 8px; background: rgba(255, 255, 255, .07); font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .85); }
  .eye { width: 18px; height: 18px; border-radius: 4px; display: grid; place-items: center; transition: background-color .12s; }
  .eye:hover { background: rgba(255, 255, 255, .12); }
</style>
