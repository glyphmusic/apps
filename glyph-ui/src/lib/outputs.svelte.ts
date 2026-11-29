// Audio outputs of this device (phone speaker, Bluetooth, headphones) for
// the Connect view and the phone player (backend `audio_outputs`).
import { backend } from "./api/backend";
import { t } from "./i18n.svelte";
import { thisIcon, thisName } from "./connect";


/** One audio output of this device (`audio_outputs`). */
export type AudioOutput = { name: string; kind: "speaker" | "bluetooth" | "wired" | "usb" | "hdmi" | "other" };

/** The outputs last read from the backend. */
export const outputs = $state<{ list: AudioOutput[] }>({ list: [] });

export async function loadAudioOutputs(): Promise<AudioOutput[]> {
  try {
    const list = await backend().call<AudioOutput[] | undefined>("audio_outputs");
    if (Array.isArray(list)) outputs.list = list;
  } catch { /* older backend */ }
  return outputs.list;
}

export function outputIcon(kind: AudioOutput["kind"]): string {
  switch (kind) {
    case "speaker": return thisIcon();
    case "bluetooth": return "bluetooth";
    case "wired": case "usb": return "headphones";
    case "hdmi": return "tv";
    default: return "speaker";
  }
}

/** A name people know: "Phone speaker" instead of "Pixel 7 (Speaker)". */
export function outputLabel(name: string | null | undefined): string {
  if (!name) return thisName();
  const o = outputs.list.find((x) => x.name === name);
  if (o?.kind === "speaker") return t("connect.output.speaker");
  if (o?.kind === "wired") return t("connect.output.wired");
  return name;
}

/** The output music plays on now: the chosen one, or (following the
 *  system) the Bluetooth / cable one Android switches to, else the speaker. */
export function activeOutput(chosen: string | null | undefined): AudioOutput | null {
  const list = outputs.list;
  if (chosen) return list.find((o) => o.name === chosen) ?? null;
  return list.find((o) => o.kind !== "speaker") ?? list.find((o) => o.kind === "speaker") ?? null;
}
