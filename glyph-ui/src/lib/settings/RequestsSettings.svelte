<script lang="ts">
  // Settings > Account > Requests: people who asked to follow me (accept /
  // decline) and the requests I sent (withdraw). The switch that turns
  // follow requests on stays in Profile.
  import { onMount } from "svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { t } from "../i18n.svelte";
  import Button from "../components/Button.svelte";
  import Avatar from "../pages/profile/Avatar.svelte";
  import { answerFollowRequest } from "../notifications.svelte";
  import Row from "./Row.svelte";
  import Rows from "./Rows.svelte";
  import SectionLabel from "./SectionLabel.svelte";
  import { errText } from "./util";

  type Ask = { handle: string; avatar?: string | null; at: number };
  let asks = $state<{ incoming: Ask[]; sent: Ask[] } | null>(null);

  async function load() {
    try { asks = await backend().call<{ incoming: Ask[]; sent: Ask[] }>("follow_requests"); }
    catch { asks = { incoming: [], sent: [] }; }
  }
  onMount(load);

  async function answer(target: string, accept: boolean) {
    if (asks) asks = { ...asks, incoming: asks.incoming.filter((a) => a.handle !== target) };
    await answerFollowRequest(target, accept);
    void load();
  }

  async function withdraw(target: string) {
    if (asks) asks = { ...asks, sent: asks.sent.filter((a) => a.handle !== target) };
    try {
      await backend().call("profile_follow", { handle: target, on: false });
      app.discoveryRevision++;
    } catch (e) { app.toastProblem(errText(e)); }
    void load();
  }

  function open(handle: string) { app.settingsOpen = false; app.openProfilePage(handle); }
</script>

<SectionLabel text={t("profile.requests.incoming")} />
{#if asks?.incoming.length}
  <Rows>
    {#each asks.incoming as a (a.handle)}
      <Row label={"@" + a.handle}>
        {#snippet leading()}<button class="who" onclick={() => open(a.handle)} aria-label={"@" + a.handle}><Avatar src={a.avatar ?? null} size={28} /></button>{/snippet}
        <div class="btns">
          <Button onclick={() => answer(a.handle, false)}>{t("profile.request.decline")}</Button>
          <Button kind="primary" onclick={() => answer(a.handle, true)}>{t("profile.request.accept")}</Button>
        </div>
      </Row>
    {/each}
  </Rows>
{:else if asks}
  <div class="none">{t("profile.requests.none")}</div>
{/if}

<SectionLabel text={t("profile.requests.sent")} />
{#if asks?.sent.length}
  <Rows>
    {#each asks.sent as a (a.handle)}
      <Row label={"@" + a.handle}>
        {#snippet leading()}<button class="who" onclick={() => open(a.handle)} aria-label={"@" + a.handle}><Avatar src={a.avatar ?? null} size={28} /></button>{/snippet}
        <Button onclick={() => withdraw(a.handle)}>{t("profile.request.cancel")}</Button>
      </Row>
    {/each}
  </Rows>
{:else if asks}
  <div class="none">{t("profile.requests.sent.none")}</div>
{/if}

<style>
  .btns { display: flex; gap: 8px; }
  .who { display: flex; padding: 0; border: 0; background: none; border-radius: 50%; cursor: pointer; }
  .none { padding: 4px 0 18px; font-size: var(--sm); color: var(--dim); }
</style>
