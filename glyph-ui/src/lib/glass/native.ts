import { isTauri } from "../api/backend";
import "./native.css";

let requested: boolean | undefined;
let pending = Promise.resolve();

// Keep AppKit in sync across rapid toggles. A webview reload can retain
// the previous window effect, so also send the initial disabled state.
export function syncNativeGlass(enabled: boolean): void {
  if (!isTauri() || !navigator.platform.startsWith("Mac") || requested === enabled) return;
  requested = enabled;
  const root = document.documentElement;
  if (!enabled) root.classList.remove("native-glass");
  pending = pending.then(async () => {
    if (requested !== enabled) return;
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("set_native_glass", { enabled });
    root.classList.toggle("native-glass", enabled && requested);
  }).catch(() => {
    // Keep the normal WebKit material when the native host is unavailable.
    root.classList.remove("native-glass");
  });
}
