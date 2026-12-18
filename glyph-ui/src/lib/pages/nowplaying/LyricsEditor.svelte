<script lang="ts">
  import Button from "../../components/Button.svelte";
  import Icon from "../../components/Icon.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { lyr, lyricsToLrc, formatLrcTime, saveEditedLyrics } from "./lyrics-state.svelte";

  let draft = $state(lyricsToLrc(app.lyrics.lyrics));
  let ta: HTMLTextAreaElement | undefined = $state();

  const detectedKind = $derived.by(() => {
    const trimmed = draft.trim();
    if (!trimmed) return "plain";
    const hasLineTag = /^\s*\[\d{1,3}:\d{2}(?:[.:]\d{1,3})?\]/m.test(trimmed);
    if (!hasLineTag) return "plain";
    const hasWordTag = /<\d{1,3}:\d{2}(?:[.:]\d{1,3})?>/.test(trimmed);
    return hasWordTag ? "word" : "line";
  });

  function stampCurrentTime() {
    if (!ta) return;
    const ms = app.positionMsNow();
    const tag = `[${formatLrcTime(ms)}]`;
    const start = ta.selectionStart ?? 0;
    const lineStart = draft.lastIndexOf("\n", Math.max(0, start - 1)) + 1;
    const lineEndIdx = draft.indexOf("\n", start);
    const lineEnd = lineEndIdx === -1 ? draft.length : lineEndIdx;
    const line = draft.slice(lineStart, lineEnd);
    const stripped = line.replace(/^\s*(?:\[\d{1,3}:\d{2}(?:[.:]\d{1,3})?\]\s*)+/, "");
    const nextLine = stripped ? `${tag} ${stripped}` : tag;
    draft = draft.slice(0, lineStart) + nextLine + draft.slice(lineEnd);

    // Advance cursor to the next line so tapping along syncs line by line.
    const nextPos = lineStart + nextLine.length + (lineEndIdx === -1 ? 0 : 1);
    requestAnimationFrame(() => {
      if (!ta) return;
      ta.focus();
      ta.setSelectionRange(nextPos, nextPos);
    });
  }

  async function onSave() {
    await saveEditedLyrics(draft);
  }

  function onKey(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
      e.preventDefault();
      e.stopPropagation();
      void onSave();
    } else if (e.key === "Escape") {
      e.stopPropagation();
      lyr.editing = false;
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="ed" role="region" aria-label={t("lyrics.editor.title")} onkeydown={onKey}>
  <div class="head">
    <div class="hl">
      <span class="title">{t("lyrics.editor.title")}</span>
      <span class="pill mono">
        {detectedKind === "word"
          ? t("lyrics.word_synced")
          : detectedKind === "line"
            ? t("lyrics.synced")
            : t("lyrics.plain")}
      </span>
    </div>
    <button type="button" class="stamp" onclick={stampCurrentTime}>
      <Icon name="clock" size={13} />
      <span>{t("lyrics.editor.stamp")}</span>
    </button>
  </div>

  <p class="hint">{t("lyrics.editor.hint")}</p>

  <textarea
    bind:this={ta}
    bind:value={draft}
    class="area mono scroll"
    spellcheck={false}
    placeholder="[00:12.50] First line&#10;[00:16.00] Second line"
  ></textarea>

  {#if lyr.error}
    <div class="err">{lyr.error}</div>
  {/if}

  <div class="foot">
    <Button kind="text" onclick={() => (lyr.editing = false)}>{t("common.cancel")}</Button>
    <Button kind="primary" onclick={onSave} disabled={lyr.saving}>
      {lyr.saving ? t("common.saving") : t("common.save")}
    </Button>
  </div>
</div>

<style>
  .ed {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 16px;
    border-radius: var(--corner-md);
    background: var(--panel);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .hl {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .title {
    font-size: calc(15px * var(--k));
    font-weight: 600;
    color: var(--text);
  }
  .pill {
    padding: 2px 8px;
    border-radius: var(--corner-control);
    background: var(--active);
    font-size: calc(11px * var(--k));
    color: var(--dim);
  }
  .stamp {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 10px;
    border-radius: var(--corner-control);
    background: var(--active);
    font-size: calc(12px * var(--k));
    font-weight: 500;
    color: var(--text);
    transition: background-color .12s ease-out;
  }
  .stamp:hover { background: var(--hover); }
  .hint {
    margin: 0;
    font-size: calc(12px * var(--k));
    color: var(--dim);
    line-height: 1.4;
  }
  .area {
    flex: 1;
    min-height: 220px;
    width: 100%;
    resize: none;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--corner-control);
    background: rgba(0, 0, 0, .28);
    color: var(--text);
    font-size: calc(13px * var(--k));
    line-height: 1.55;
  }
  .area:focus { border-color: rgba(var(--accent-rgb, 255, 95, 210), .6); }
  .err { font-size: calc(12px * var(--k)); color: var(--danger); }
  .foot {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
