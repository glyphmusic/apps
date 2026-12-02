<script lang="ts">
  // Animated & clickable mini Now Playing switcher:
  // Cycles cleanly between Cover (with ASCII art accent), Synced Lyrics, and Music Video.
  import Icon from "../../components/Icon.svelte";
  import { t } from "../../i18n.svelte";

  let { s, still = false }: { s: number; still?: boolean } = $props();

  let picked = $state<number | null>(null);
  const autoMode = $derived(still ? 0 : Math.floor((s % 7.5) / 2.5));
  const mode = $derived(picked ?? autoMode);

  const MODES = [
    { icon: "disc-3", key: "guide.modes.cover" },
    { icon: "mic-vocal", key: "guide.modes.lyrics" },
    { icon: "tv", key: "guide.modes.video" },
  ] as const;

  const ASCII_ROWS = [
    " .:-=+*#%@#*=:. ",
    ":=+*%@@@@@@%*+-:",
    "+*%@@@#++#@@@%*+",
    "*@@@%+ .. +%@@@*",
    "+*%@@@#++#@@@%*+",
    ":=+*%@@@@@@%*+-:",
  ];
</script>

<div class="scene">
  <div class="card">
    <div class="seg" role="tablist" aria-label={t("guide.modes.title")}>
      {#each MODES as m, i (m.key)}
        <button
          type="button"
          class="tab"
          class:on={mode === i}
          role="tab"
          aria-selected={mode === i}
          onclick={() => (picked = i)}
        >
          <Icon name={m.icon} size={12} color={mode === i ? "rgba(0,0,0,.9)" : "rgba(255,255,255,.72)"} />
          <span>{t(m.key)}</span>
        </button>
      {/each}
    </div>

    <div class="viewport">
      {#if mode === 0}
        <div class="mode cover-mode">
          <div class="cover-split">
            <div class="cover-solid">
              <Icon name="disc-3" size={28} color="var(--accent)" />
            </div>
            <div class="cover-ascii mono" aria-hidden="true">
              {#each ASCII_ROWS as row, r (r)}
                <div>{row}</div>
              {/each}
            </div>
          </div>
          <div class="caption">
            <div class="c-title">Starlight Echoes</div>
            <div class="c-sub">{t("guide.modes.ascii_hint")}</div>
          </div>
        </div>
      {:else if mode === 1}
        <div class="mode lyrics-mode">
          <div class="l-dim">Hold the static in the dark</div>
          <div class="l-on">Follow every word in real time</div>
          <div class="l-dim">Until the chorus fades away</div>
        </div>
      {:else}
        <div class="mode video-mode">
          <div class="vid-frame">
            <div class="vid-glow"></div>
            <div class="vid-play"><Icon name="play" size={16} color="#fff" /></div>
            <div class="vid-bar"><div class="vid-fill"></div></div>
          </div>
          <div class="vid-label">{t("guide.modes.video_hint")}</div>
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .scene {
    width: 100%; height: 100%; padding: 16px 20px;
    display: flex; align-items: center; justify-content: center;
  }
  .card {
    width: 100%; max-width: 440px; padding: 12px 14px;
    border-radius: 12px; background: #141416;
    display: flex; flex-direction: column; gap: 12px;
  }
  .seg {
    align-self: center; display: flex; gap: 4px; padding: 4px;
    border-radius: 10px; background: rgba(255, 255, 255, .05);
  }
  .tab {
    display: inline-flex; align-items: center; gap: 6px;
    height: 28px; padding: 0 11px; border-radius: 7px;
    font-size: 11.5px; font-weight: 600; color: rgba(255, 255, 255, .72);
    transition: background-color .18s var(--ease), color .18s var(--ease);
  }
  .tab:hover { background: rgba(255, 255, 255, .07); color: #fff; }
  .tab.on { background: var(--accent); color: rgba(0, 0, 0, .9); }

  .viewport {
    height: 118px; border-radius: 10px; background: #0c0c0e;
    display: flex; align-items: center; justify-content: center; overflow: hidden;
    padding: 12px 16px;
  }
  .mode { width: 100%; display: flex; align-items: center; justify-content: center; animation: m-in .22s var(--ease); }
  @keyframes m-in { from { opacity: 0; transform: translateY(5px); } to { opacity: 1; transform: none; } }

  .cover-mode { gap: 16px; justify-content: flex-start; }
  .cover-split {
    display: flex; width: 156px; height: 84px; flex: none;
    border-radius: 9px; overflow: hidden; background: #18181c;
  }
  .cover-solid {
    width: 72px; display: grid; place-items: center;
    background: color-mix(in srgb, var(--accent) 18%, #18181c);
  }
  .cover-ascii {
    flex: 1; padding: 6px 5px; display: flex; flex-direction: column; justify-content: center;
    font-size: 7.5px; line-height: 1.25; color: color-mix(in srgb, var(--accent) 85%, #fff);
    background: #101013; white-space: pre;
  }
  .caption { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .c-title { font-size: 13.5px; font-weight: 700; color: rgba(255, 255, 255, .94); }
  .c-sub { font-size: 11.5px; color: rgba(255, 255, 255, .52); line-height: 1.4; }

  .lyrics-mode { flex-direction: column; gap: 8px; text-align: center; }
  .l-dim { font-size: 12.5px; color: rgba(255, 255, 255, .34); font-weight: 500; }
  .l-on { font-size: 15px; color: var(--accent); font-weight: 700; }

  .video-mode { flex-direction: column; gap: 8px; }
  .vid-frame {
    position: relative; width: 180px; height: 74px; border-radius: 8px;
    background: #17171b; overflow: hidden; display: grid; place-items: center;
  }
  .vid-glow {
    position: absolute; inset: 0;
    background: radial-gradient(circle at 30% 40%, color-mix(in srgb, var(--accent) 32%, transparent), transparent 65%);
  }
  .vid-play {
    position: relative; width: 32px; height: 32px; border-radius: 50%;
    background: rgba(0, 0, 0, .55); display: grid; place-items: center;
  }
  .vid-bar { position: absolute; left: 8px; right: 8px; bottom: 7px; height: 3px; border-radius: 2px; background: rgba(255, 255, 255, .2); }
  .vid-fill { width: 58%; height: 100%; border-radius: 2px; background: var(--accent); }
  .vid-label { font-size: 11px; color: rgba(255, 255, 255, .54); }
</style>
