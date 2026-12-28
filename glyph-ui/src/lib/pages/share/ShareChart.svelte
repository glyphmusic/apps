<script lang="ts">
  // Shows a chart (stats, taste, server dashboard) as a picture, to save, copy or share.
  import { backend } from "../../api/backend";
  import Button from "../../components/Button.svelte";
  import Skeleton from "../../components/Skeleton.svelte";
  import { t } from "../../i18n.svelte";
  import { saveBlob } from "../../settings/util";
  import { app } from "../../state.svelte";
  import DetailDialog from "../lists/DetailDialog.svelte";
  import { chartImage, type ChartCard } from "./chart-card";
  let { card }: { card: ChartCard } = $props();
  function close() { app.chartCard = null; }

  let file = $state.raw<File | null>(null);
  let url = $state("");
  let busy = $state(false);
  // The Android app's web view can neither download nor share files itself.
  const native = "__GLYPH_ANDROID__" in window;
  const canCopy = !native && typeof ClipboardItem !== "undefined" && !!navigator.clipboard?.write;
  const canShare = $derived(native || (!!file && !!navigator.canShare?.({ files: [file] })));

  $effect(() => {
    let gone = false, made = "";
    chartImage(card).then((f) => {
      if (gone) return;
      file = f;
      url = made = URL.createObjectURL(f);
    }, () => {
      if (gone) return;
      app.toastProblem(t("chart.share.failed"));
      close();
    });
    return () => { gone = true; if (made) URL.revokeObjectURL(made); };
  });

  async function handOver(f: File, save: boolean) {
    const data = await new Promise<string>((done, fail) => {
      const r = new FileReader();
      r.onload = () => done(String(r.result).split(",")[1]);
      r.onerror = () => fail(r.error);
      r.readAsDataURL(f);
    });
    await backend().call("share_image", { name: f.name, data, save });
  }
  async function run(what: (f: File) => Promise<string | null>) {
    if (!file || busy) return;
    busy = true;
    try {
      const done = await what(file);
      if (done) app.toast(done, "ok");
    } catch (e) {
      if ((e as DOMException)?.name !== "AbortError") app.toastProblem(t("chart.share.failed"));
    } finally { busy = false; }
  }
  const save = () => run(async (f) => {
    if (native) await handOver(f, true);
    else saveBlob(f.name, f);
    // Android 8 and 9 open the share sheet instead (MainActivity.gpuiShareImage).
    return native && /Android [89]\b/.test(navigator.userAgent) ? null : t("chart.share.saved");
  });
  const copy = () => run(async (f) => {
    await navigator.clipboard.write([new ClipboardItem({ "image/png": f })]);
    return t("chart.share.copied");
  });
  const share = () => run(async (f) => {
    if (native) await handOver(f, false);
    else await navigator.share({ files: [f] });
    return null;
  });
</script>

<DetailDialog title={t("chart.share")} {close}>
  <div class="body">
    <div class="pic">{#if url}<img src={url} alt={card.title} />{:else}<Skeleton w="100%" h={240} radius={12} id="chart-picture" />{/if}</div>
    <div class="acts">
      {#if canCopy}<Button icon="copy" disabled={!file || busy} onclick={copy}>{t("chart.share.copy")}</Button>{/if}
      {#if canShare}<Button icon="share-2" disabled={!file || busy} onclick={share}>{t("share.title")}</Button>{/if}
      <Button kind="primary" icon="download" disabled={!file || busy} onclick={save}>{t("common.save")}</Button>
    </div>
  </div>
</DetailDialog>

<style>
  .body { min-height: 0; overflow-y: auto; padding: 0 20px 20px; display: flex; flex-direction: column; gap: 16px; }
  .pic { min-height: 200px; }
  /* A tall picture (top lists) shows whole, with the buttons in sight. */
  img { display: block; max-width: 100%; max-height: min(470px, 100vh - 280px); margin: 0 auto; border-radius: 12px; }
  .acts { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }
  :global(html.compact) .acts > :global(.btn) { flex: 1 1 auto; height: 44px; }
</style>
