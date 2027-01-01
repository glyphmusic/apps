import { mount } from "svelte";
import "./app.css";
import "./lib/glass/glass.css";
import "./lib/glass/widgets.css";
import "./lib/glass/controls.css";
import "./lib/glass/system.css";
import { installGlassPress } from "./lib/glass/press";
import App from "./App.svelte";
import { installAndroidBack } from "./lib/compact/cstate.svelte";
import { isTauri } from "./lib/api/backend";
import { installBrowserKeyBlocker } from "./lib/keys";
import { installImgFade } from "./lib/img-fade";
import { loadStartFonts } from "./lib/start-fonts";

loadStartFonts();
installAndroidBack();
installImgFade();
installGlassPress();
if (isTauri()) installBrowserKeyBlocker();

// Recover once if an open web tab tries to load a stale lazy chunk after a deploy.
if (!isTauri() && typeof window !== "undefined") {
  window.addEventListener("vite:preloadError", (event) => {
    const key = "glyph.preload_reloaded";
    try {
      const prev = Number(sessionStorage.getItem(key) || 0);
      if (Date.now() - prev < 15_000) return;
      sessionStorage.setItem(key, String(Date.now()));
    } catch {
      return;
    }
    event.preventDefault();
    window.location.reload();
  });
}

// Right click belongs to Glyph's own menus, not the webview's.
addEventListener("contextmenu", (e) => {
  const el = e.target as HTMLElement;
  if (!el.closest("input, textarea, [contenteditable]")) e.preventDefault();
});

mount(App, { target: document.getElementById("app")! });
