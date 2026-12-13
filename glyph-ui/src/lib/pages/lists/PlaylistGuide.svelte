<script lang="ts">
  // First-time guided tour of your own playlist (desktop ListView and phone
  // PhoneListView): the date line, play / shuffle, edit, pick songs, more.
  // Steps whose button is not on screen are skipped (CoachMark). Replayable
  // from Settings > About with the other guides (guides.svelte.ts).
  import CoachMark, { type GuideStep } from "../../components/CoachMark.svelte";
  import { t } from "../../i18n.svelte";
  import { app } from "../../state.svelte";
  let { phone = false }: { phone?: boolean } = $props();

  const by = (scope: string, key: string) => `${scope} [aria-label="${t(key).replace(/["\\]/g, "\\$&")}"]`;

  const steps = $derived<GuideStep[]>([
    { selector: '.lv [data-guide="pl-date"]', titleKey: "guide.pl.info.title", bodyKey: "guide.pl.info.body", placement: "bottom" },
    { selector: phone ? ".lv .acts .play, .lv .pacts .play" : ".lv .acts-play", titleKey: "guide.pl.play.title", bodyKey: "guide.pl.play.body", placement: phone ? "top" : "bottom" },
    { selector: by(".lv .acts", "list.edit"), titleKey: "guide.pl.edit.title", bodyKey: "guide.pl.edit.body", placement: "bottom" },
    { selector: by(".lv .acts", "pick.select"), titleKey: "guide.pl.pick.title", bodyKey: "guide.pl.pick.body", placement: "bottom" },
    { selector: phone ? by(".backbar", "ctx.more") : by(".lv .acts", "ctx.more"), titleKey: "guide.pl.more.title", bodyKey: "guide.pl.more.body", placement: "bottom" },
  ]);
</script>

{#if !app.onboarding && !app.splash}
  <CoachMark storageKey="glyph.guide.playlist_v1" delay={700} {steps} paused={!!app.playlistCheckId} />
{/if}
