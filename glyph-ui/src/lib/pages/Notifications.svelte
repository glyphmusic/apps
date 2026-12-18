<script lang="ts">
  // Full-page Notification Center (opened from the Titlebar bell popover's
  // "View all" button or on phones from the Home header).
  import { untrack } from "svelte";
  import { fade } from "svelte/transition";
  import Button from "../components/Button.svelte";
  import IconButton from "../components/IconButton.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import NotifRow from "../components/NotifRow.svelte";
  import UpcomingReleases from "./lists/UpcomingReleases.svelte";
  import { pendingReminders } from "../release-reminders.svelte";
  import { app } from "../state.svelte";
  import { fadeEdges, fx } from "../ui.svelte";
  import { leave } from "../motion";
  import { t } from "../i18n.svelte";
  import {
    dismissNotification,
    markAllRead,
    notificationItems,
    openNotification,
    refreshNotifications,
    unreadCount,
    notifUi,
    NOTIF_GROUP,
    type NotifItem,
  } from "../notifications.svelte";

  type Filter = typeof notifUi.filter;
  const inGroup = (item: NotifItem, f: Filter) => {
    const g = NOTIF_GROUP[item.kind];
    return f === "all" || g === f || (f === "releases" && g === "updates");
  };

  $effect(() => {
    void app.pageRefresh;
    untrack(() => { if (app.account) void refreshNotifications(); });
  });

  // Rows the user dismissed fold away; rows hidden by a filter tab just go.
  const gone = new Set<string>();
  function dismiss(it: NotifItem) {
    gone.add(it.id);
    dismissNotification(it.id);
  }

  const all = $derived(notificationItems());
  const unread = $derived(unreadCount());
  const visible = $derived(all.filter((item) => inGroup(item, notifUi.filter)));
  const upcoming = $derived(notifUi.filter === "releases" ? pendingReminders() : []);
  const tabs: { id: Filter; label: string }[] = [
    { id: "all", label: "notif.filter.all" },
    { id: "invites", label: "notif.filter.invites" },
    { id: "activity", label: "notif.filter.activity" },
    { id: "releases", label: "notif.filter.releases" },
  ];
</script>

<div class="pg-notif">
  {#if !app.compact}
    <div class="head">
      <h1 class="title">{t("notif.title")}</h1>
      <div class="acts">
        {#if unread > 0}
          <Button onclick={markAllRead}>{t("notif.mark_all")}</Button>
        {/if}
        <IconButton name="settings" size={17} box={36} label={t("sp.notify")} onclick={() => app.openSettings("notifications")} />
      </div>
    </div>
  {/if}

  <div class="bar">
    <div class="tabs" role="tablist" aria-label={t("notif.title")} use:fadeEdges={{ axis: "x" }}>
      {#each tabs as tab (tab.id)}
        {@const n = all.filter((x) => inGroup(x, tab.id)).length}
        <button
          type="button"
          class="tab"
          class:on={notifUi.filter === tab.id}
          role="tab"
          aria-selected={notifUi.filter === tab.id}
          onclick={() => (notifUi.filter = tab.id)}
        >
          <span>{t(tab.label)}</span>
          {#if n > 0}<span class="cnt">{n}</span>{/if}
        </button>
      {/each}
    </div>
    {#if app.compact}
      <IconButton name="check" size={17} box={34} label={t("notif.mark_all")} disabled={unread === 0} onclick={markAllRead} />
      <IconButton name="settings" size={17} box={34} label={t("sp.notify")} onclick={() => app.openSettings("notifications")} />
    {/if}
  </div>

  <UpcomingReleases releases={upcoming} showArtist />
  {#if visible.length}
    <div class="list" in:fade={{ duration: 150 }} out:leave={{ duration: fx.reduce ? 0 : 200, x: 0 }}>
      {#each visible as item (item.id)}
        <div out:leave={{ duration: fx.reduce || !gone.has(item.id) ? 0 : 220 }}>
          <NotifRow
            {item}
            onopen={openNotification}
            ondismiss={dismiss}
          />
        </div>
      {/each}
    </div>
  {:else if !upcoming.length}
    <div class="empty-wrap" in:fade={{ duration: 180, delay: fx.reduce ? 0 : 160 }}>
      <EmptyState icon="bell" title={t("notif.empty")} sub={t("notif.empty.sub")} />
    </div>
  {/if}
</div>

<style>
  .pg-notif { max-width: 760px; margin: 0 auto; display: flex; flex-direction: column; gap: 16px; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .title { margin: 0; font-size: calc(24px * var(--k)); font-weight: 700; color: rgba(255, 255, 255, .96); }
  .acts { display: flex; align-items: center; gap: 8px; flex: none; }
  .bar { display: flex; align-items: center; gap: 4px; }
  .tabs { flex: 1; min-width: 0; display: flex; gap: 6px; overflow-x: auto; scrollbar-width: none; }
  .tabs::-webkit-scrollbar { display: none; }
  .tab { flex: none; white-space: nowrap; display: inline-flex; align-items: center; gap: 6px; height: 32px; padding: 0 12px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .05); font-size: calc(13px * var(--k)); font-weight: 500; color: var(--dim); transition: background-color .14s ease-out, color .14s ease-out; }
  .tab:hover { background: rgba(255, 255, 255, .09); color: #fff; }
  .tab.on { background: rgba(255, 255, 255, .14); color: #fff; font-weight: 600; }
  .cnt { font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .55); }
  .tab.on .cnt { color: rgba(255, 255, 255, .82); }
  .list { --notif-ring: #141416; display: flex; flex-direction: column; gap: 2px; padding: 4px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .035); }
  :global(html.compact) .list { margin: 0 -8px; }
  .empty-wrap { padding: 36px 0; }
</style>
