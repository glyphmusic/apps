import { refreshFollowActivity } from "../../notifications.svelte";
import { backend } from "../../api/backend";
import { refreshCollab } from "../../collab.svelte";
import { t, tf } from "../../i18n.svelte";
import { app } from "../../state.svelte";
import { profileError } from "./crop.svelte";

export function profileLinks(handle: string) {
  const title = "@" + handle;
  const base = backend().kind === "web" ? location.origin : "https://glyph.my";
  const text = base + "/web/profile/" + encodeURIComponent(handle);
  async function copy() {
    try {
      await backend().call("copy_text", { text });
      app.toast(t("toast.link_copied_plain"), "ok");
    } catch { app.toast(t("share.failed")); }
  }
  return [
    { icon: "share-2", label: t("share.title"), run: () => backend().call("share_system", { text, title }).catch(copy) },
    { icon: "link-2", label: t("ctx.copy_link"), run: copy },
  ];
}

export function confirmBlock(handle: string, pending: (busy: boolean) => void, blocked: () => void) {
  app.ask({
    title: tf("profile.block.title", { handle }),
    body: t("profile.block.body"),
    ok: t("profile.block"),
    danger: true,
    run: async () => {
      pending(true);
      try {
        await backend().call("profile_block", { handle, on: true });
        void refreshFollowActivity();
        blocked();
        app.toast(tf("profile.block.done", { handle }), "ok");
        void refreshCollab();
      } catch (e) {
        app.toastProblem(profileError(e));
      } finally { pending(false); }
    },
  });
}
