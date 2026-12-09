<script lang="ts">
  // Settings > Notifications. "Notify me" says which kinds pop up (an OS
  // notification on Android, a short pop-up in the app elsewhere); "In the
  // notification center" says which kinds show behind the bell.
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import type { NotificationsConfig } from "../api/types";
  import Row from "./Row.svelte";
  import Rows from "./Rows.svelte";
  import Tog from "./Tog.svelte";
  import SectionLabel from "./SectionLabel.svelte";
  import PluginHost from "./PluginHost.svelte";

  let {}: { sub?: number } = $props();
  const DEF: Required<NotificationsConfig> = {
    app_updates: true, new_releases: true, invites: true, activity: true, bell: true,
    center_invites: true, center_activity: true, center_releases: true, center_updates: true,
    read: [], dismissed: [],
  };
  const n = $derived({ ...DEF, ...(app.config.notifications ?? {}) });
  function set(key: keyof NotificationsConfig, on: boolean) {
    app.setConfig((c) => { c.notifications = { ...DEF, ...(c.notifications ?? {}), [key]: on }; });
  }

  // One line per kind: the label, what "notify me" turns on, and its center field.
  const KINDS = [
    { label: "sp.notify.invites", desc: "sp.notify.invites.desc", push: "invites", center: "center_invites" },
    { label: "sp.notify.activity", desc: "sp.notify.activity.desc", push: "activity", center: "center_activity" },
    { label: "sp.notify.releases", desc: "sp.notify.releases.desc", push: "new_releases", center: "center_releases" },
    { label: "sp.notify.updates", desc: "sp.notify.updates.desc", push: "app_updates", center: "center_updates" },
  ] as const;
</script>

<PluginHost page="notifications">
  <div class="col">
    <SectionLabel text={t("sp.notify.push")} />
    <Rows>
      {#each KINDS as k (k.push)}
        <Row label={t(k.label)} info={t(k.desc)}>
          <Tog on={n[k.push]} onchange={(on) => set(k.push, on)} label={t(k.label)} />
        </Row>
      {/each}
    </Rows>

    <SectionLabel text={t("sp.notify.center")} />
    <Rows>
      <Row label={t("sp.notify.bell")} info={t("sp.notify.bell.desc")}>
        <Tog on={n.bell} onchange={(on) => set("bell", on)} label={t("sp.notify.bell")} />
      </Row>
      {#each KINDS as k (k.center)}
        <Row label={t(k.label)} info={t("sp.notify.center.desc")}>
          <Tog on={n[k.center]} onchange={(on) => set(k.center, on)} label={t(k.label)} />
        </Row>
      {/each}
    </Rows>
  </div>
</PluginHost>

<style>
  .col { display: flex; flex-direction: column; gap: 6px; }
</style>
