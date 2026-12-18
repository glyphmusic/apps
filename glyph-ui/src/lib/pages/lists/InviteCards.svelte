<script lang="ts">
  // Library: invites to help edit someone's playlist, one banner each (the
  // look of the import banner). A tap opens "Join playlist" (CollabAccept).
  import { slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Icon from "../../components/Icon.svelte";
  import Avatar from "../profile/Avatar.svelte";
  import { app } from "../../state.svelte";
  import { tf, t } from "../../i18n.svelte";
  import { avatarOf, collab, openAccept, refreshCollab } from "../../collab.svelte";

  $effect(() => { if (app.account) void refreshCollab(); });
</script>

{#if app.account && collab.invites.length}
  <div class="invites" transition:slide={{ duration: 180, easing: cubicOut }}>
    {#each collab.invites as inv (inv.code)}
      <button class="inv" transition:slide={{ duration: 160, easing: cubicOut }} onclick={() => openAccept(inv.code)}>
        <Avatar src={avatarOf(inv.owner)} size={28} flat />
        <span class="tx trunc">{tf("collab.invite_card", { who: `@${inv.owner.handle}`, name: inv.name })}</span>
        <span class="go">{t("collab.view")}<Icon name="arrow-right" size={12} color="var(--accent)" /></span>
      </button>
    {/each}
  </div>
{/if}

<style>
  .invites { display: flex; flex-direction: column; gap: 8px; }
  .inv {
    display: flex; align-items: center; gap: 10px; min-width: 0; padding: 9px 14px; border-radius: var(--corner-control);
    background: rgba(255, 255, 255, .045); border: 1px solid rgba(255, 255, 255, .07);
    text-align: left; transition: background-color .14s ease-out, border-color .14s ease-out;
  }
  .inv:hover { background: rgba(255, 255, 255, .075); border-color: rgba(255, 255, 255, .13); }
  .tx { flex: 1; min-width: 0; font-size: calc(13px * var(--k)); font-weight: 500; color: #fff; }
  .go { display: inline-flex; align-items: center; gap: 4px; font-size: calc(12px * var(--k)); font-weight: 500; color: var(--accent); flex: none; }
</style>
