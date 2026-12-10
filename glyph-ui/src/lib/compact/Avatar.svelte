<script lang="ts">
  // The own profile picture (profile.rs own_avatar): the account's picture,
  // else a round placeholder with the user icon.
  import Icon from "../components/Icon.svelte";
  import Crown from "../components/Crown.svelte";
  import { app } from "../state.svelte";
  let { size = 40 }: { size?: number } = $props();
  const crown = $derived(app.account?.supporter_tier ?? null);
</script>

<span class="av-wrap" style:width="{size}px" style:height="{size}px">
  {#if app.account?.avatar}
    <img src={app.account.avatar} alt="" />
  {:else}
    <span class="ph"><Icon name="user-round" size={size * 0.48} color="rgba(255,255,255,.7)" /></span>
  {/if}
  {#if crown && crown >= 1}
    <span class="crown-hat" aria-hidden="true">
      <Crown tier={crown} size={Math.max(12, Math.round(size * 0.36))} />
    </span>
  {/if}
</span>

<style>
  .av-wrap { flex: none; position: relative; display: inline-flex; }
  img, .ph { width: 100%; height: 100%; border-radius: 50%; object-fit: cover; }
  .ph { display: grid; place-items: center; background: #202022; }
  .crown-hat { position: absolute; top: -3%; right: -12%; transform: rotate(42deg); transform-origin: center; pointer-events: none; line-height: 0; z-index: 2; }
</style>
