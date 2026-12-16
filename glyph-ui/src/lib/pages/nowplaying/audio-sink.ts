// Routes music-video sound to the output the user picked for songs.
// Songs play through the Rust engine, which knows devices by name; the video
// plays in the WebView, which needs a browser device id for setSinkId. The
// browser only shows device names after audio permission, which the desktop
// app grants to its own pages on its own (see harden_webview).

type SinkElement = HTMLMediaElement & { setSinkId?: (id: string) => Promise<void> };

export const canPickSink = (): boolean =>
  typeof HTMLMediaElement !== "undefined" && "setSinkId" in HTMLMediaElement.prototype && !!navigator.mediaDevices?.enumerateDevices;

async function outputs(): Promise<MediaDeviceInfo[]> {
  const md = navigator.mediaDevices;
  let list = (await md.enumerateDevices()).filter((d) => d.kind === "audiooutput");
  if (list.length && list.every((d) => !d.label)) {
    try {
      const s = await md.getUserMedia({ audio: true });
      s.getTracks().forEach((t) => t.stop());
      list = (await md.enumerateDevices()).filter((d) => d.kind === "audiooutput");
    } catch {
      // No permission: keep the system default.
    }
  }
  return list;
}

const norm = (s: string) => s.toLowerCase().replace(/\s+/g, " ").trim();

/** Browser sink id for an engine device name; "" means system default. */
export async function sinkIdFor(name: string | null): Promise<string> {
  if (!name) return "";
  const want = norm(name);
  const list = (await outputs()).filter((d) => d.deviceId !== "default" && d.deviceId !== "communications");
  const hit =
    list.find((d) => norm(d.label) === want) ??
    list.find((d) => norm(d.label).includes(want) || (d.label && want.includes(norm(d.label))));
  return hit?.deviceId ?? "";
}

export async function applySink(els: (HTMLMediaElement | undefined)[], id: string): Promise<void> {
  for (const el of els as (SinkElement | undefined)[]) {
    if (!el?.setSinkId || (el as unknown as { sinkId?: string }).sinkId === id) continue;
    try {
      await el.setSinkId(id);
    } catch {
      // Device gone: the element keeps playing on its current output.
    }
  }
}
