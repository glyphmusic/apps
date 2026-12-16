import { mount } from "svelte";
import "./app.css";
import "./lib/glass/glass.css";
import "./lib/glass/widgets.css";
import "./lib/glass/controls.css";
import { installGlassPress } from "./lib/glass/press";
import App from "./App.svelte";
import { installAndroidBack } from "./lib/compact/cstate.svelte";
import { isTauri } from "./lib/api/backend";
import { installBrowserKeyBlocker } from "./lib/keys";
import { installImgFade } from "./lib/img-fade";

installAndroidBack();
installImgFade();
installGlassPress();
if (isTauri()) installBrowserKeyBlocker();

// Right click belongs to Glyph's own menus, not the webview's.
addEventListener("contextmenu", (e) => {
  const el = e.target as HTMLElement;
  if (!el.closest("input, textarea, [contenteditable]")) e.preventDefault();
});

mount(App, { target: document.getElementById("app")! });
