<script lang="ts">
  import CoachMark, { type GuideStep } from "../../components/CoachMark.svelte";

  const steps: GuideStep[] = [
    {
      selector: '[data-guide="np-back"]',
      titleKey: "np.guide.back.title",
      bodyKey: "np.guide.back.body",
      placement: "bottom",
    },
    {
      selector: '[data-guide="np-dock"]',
      titleKey: "np.guide.dock.title",
      bodyKey: "np.guide.dock.body",
      placement: "bottom",
    },
  ];
</script>

<CoachMark storageKey="glyph.np_guide_v1" {steps} />
