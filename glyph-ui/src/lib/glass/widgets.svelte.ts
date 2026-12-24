import { fx } from "../ui.svelte";
import { app } from "../state.svelte";
import { glass, glassActive } from "./glass.svelte";
import type { Widgets } from "./runtime/rust_glass";

type Control =
  | { kind: "slider"; value: number; disabled: boolean; vertical: boolean }
  | { kind: "toggle"; value: boolean; disabled: boolean }
  | { kind: "tabs"; value: number; labels: string[]; views: string[] };

// Each DOM control keeps its own focus, input and accessibility semantics.
// The Rust widgets share a WebGPU surface, device and font atlas. Copy the
// corresponding tile into each control, so scrolling and clipping stay local.
type Tile = {
  id: number;
  node: HTMLElement;
  ctx: CanvasRenderingContext2D;
  control: Control;
  width: number;
  height: number;
  top: number;
  visible: boolean;
  dirty: boolean;
  accent: number;
  /** A seek bar: playback moves its value all the time. */
  seek: boolean;
  /** Only playback moves the thumb: one frame per pixel, no spring in between. */
  drift: boolean;
  /** Value of the last frame. */
  drawn: number;
  /** After a jump the spring keeps every frame until then, even while playback goes on. */
  glideUntil: number;
  settle?: ReturnType<typeof setTimeout>;
};
const tiles = new Set<Tile>();
const pad = 24;
let nextId = 0;
let atlas: HTMLCanvasElement | undefined;
let renderer: Widgets | undefined;
let loading = false;
let failed = false;
let frame = 0;
let active: { tile: Tile; pointer: PointerEvent; start?: PointerEvent } | undefined;
let losses = 0, lastLoss = -Infinity;
let probe: CanvasRenderingContext2D | null | undefined;

/** Any CSS color as 0xRRGGBB. A plugin look may write its accent as oklch() or color-mix(). */
function toRgb(color: string) {
  if (!probe) {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 1;
    probe = canvas.getContext("2d", { willReadFrequently: true });
    if (!probe) return 0xff5fd2;
  }
  probe.fillStyle = color.trim();
  probe.fillRect(0, 0, 1, 1);
  const [r, g, b] = probe.getImageData(0, 0, 1, 1).data;
  return r << 16 | g << 8 | b;
}

function readAccent(tile: Tile) {
  if (tile.control.kind === "slider") tile.accent = toRgb(getComputedStyle(tile.node).getPropertyValue("--accent"));
}

function disposeRenderer() {
  cancelAnimationFrame(frame);
  frame = 0;
  const old = renderer;
  renderer = undefined;
  if (atlas) atlas.width = atlas.height = 0;
  atlas = undefined;
  try { old?.free(); } catch { /* Its device may be gone already. */ }
}

/** The Rust side keeps its WebGPU device to itself. Catch it on the way in. */
async function watchDevice<T>(create: () => Promise<T>, lost: () => void): Promise<T> {
  type Adapter = { requestDevice(...args: unknown[]): Promise<{ lost: Promise<unknown> }> };
  const adapter = (globalThis as { GPUAdapter?: { prototype: Adapter } }).GPUAdapter?.prototype;
  if (!adapter) return create();
  const request = adapter.requestDevice;
  adapter.requestDevice = async function (...args) {
    const device = await request.apply(this, args);
    void device.lost.then(lost);
    return device;
  };
  try {
    return await create();
  } finally {
    adapter.requestDevice = request;
  }
}

/** Standby, a driver update or a graphics reset takes the device away. It draws
 *  empty frames from then on, without an error: every slider and switch would
 *  vanish. Show the DOM controls at once and start over with a new device. */
function recover() {
  active = undefined;
  for (const tile of tiles) {
    delete tile.node.dataset.rustGlass;
    tile.ctx.canvas.width = 0;
  }
  disposeRenderer();
  const now = performance.now();
  losses = now - lastLoss < 60_000 ? losses + 1 : 1;
  lastLoss = now;
  if (losses > 3) return fallback(new Error("WebGPU device lost repeatedly"));
  setTimeout(() => { if (tiles.size) void load(); }, 1000);
}

function fallback(error: unknown) {
  failed = true;
  active = undefined;
  for (const tile of tiles) {
    delete tile.node.dataset.rustGlass;
    tile.ctx.canvas.remove();
  }
  tiles.clear();
  disposeRenderer();
  console.warn("Rust Glass unavailable, using DOM controls", error);
}

async function load() {
  if (loading || renderer || failed) return;
  loading = true;
  try {
    const { default: init, Widgets } = await import("./runtime/rust_glass");
    if (!tiles.size) return;
    await init();
    if (!tiles.size) return;
    const surface = atlas = document.createElement("canvas");
    let lost = false;
    renderer = await watchDevice(() => Widgets.create(surface), () => {
      lost = true;
      // disposeRenderer() ends a device as well. That one is no longer in use.
      if (renderer && atlas === surface) recover();
    });
    if (lost) return recover();
    if (tiles.size) for (const tile of tiles) glide(tile);
    else disposeRenderer();
  } catch (error) {
    fallback(error);
  } finally {
    loading = false;
  }
}

function schedule(tile?: Tile) {
  if (tile) tile.dirty = true;
  if (renderer && !failed && !frame) frame = requestAnimationFrame(draw);
}

/** Draw every frame until the spring rests. */
function glide(tile: Tile) {
  clearTimeout(tile.settle);
  tile.settle = undefined;
  tile.drift = false;
  tile.glideUntil = performance.now() + 1000;
  schedule(tile);
}

/** A new slider value. Playback moves the seek thumb a few pixels per second,
 *  but in more steps than its spring can finish, which kept WebGPU drawing at
 *  the full display rate. Draw a frame per pixel instead, about a pixel behind,
 *  and let the spring rest once the values stop (pause). */
function follow(tile: Tile, from: number, to: number) {
  const px = Math.abs(to - from) * tile.width;
  // Seek, song change, drag, or a redraw for another reason than the value.
  if (!tile.seek || tile === active?.tile || !px || px > 3) return glide(tile);
  // A single step (the clock of an unfocused window) has time to finish.
  const stream = tile.settle !== undefined;
  clearTimeout(tile.settle);
  tile.settle = setTimeout(() => {
    tile.settle = undefined;
    tile.drift = false;
    schedule(tile);
  }, 300);
  tile.drift = stream && performance.now() >= tile.glideUntil;
  // draw() caps the pixel ratio at 2 as well.
  if (!tile.drift || Math.abs(to - tile.drawn) * tile.width * Math.min(devicePixelRatio, 2) >= 1) schedule(tile);
}

function draw(now: number) {
  frame = 0;
  if (!renderer || !atlas || failed) return;
  // Keep the last frame in each canvas. Animating one slider should not
  // re-render every other slider, label and switch in the settings window.
  const rows = [...tiles].filter(t => (t.dirty || t === active?.tile) && t.visible && t.width && t.height);
  if (!rows.length) return;
  if (active && rows.includes(active.tile)) {
    // Keep the pressed row at the same origin when other tiles settle.
    rows.splice(rows.indexOf(active.tile), 1);
    rows.unshift(active.tile);
  }
  let w = 0, h = 0;
  for (const tile of rows) {
    tile.top = h;
    w = Math.max(w, tile.width + pad * 2);
    h += tile.height + pad * 2;
  }
  const dpr = Math.min(devicePixelRatio, 2, 8192 / Math.max(w, h));
  const width = Math.ceil(w * dpr), height = Math.ceil(h * dpr);
  if (atlas.width !== width) atlas.width = width;
  if (atlas.height !== height) atlas.height = height;
  let x = -1, y = -1;
  if (active && active.tile.visible) {
    const { tile } = active;
    // A flick can generate several moves before the press gets a frame.
    // Rust needs the initial grab position before it can follow the drag.
    const pointer = active.start ?? active.pointer;
    active.start = undefined;
    if (pointer !== active.pointer) schedule();
    const box = tile.node.getBoundingClientRect();
    const vertical = tile.control.kind === "slider" && tile.control.vertical;
    const u = (pointer.clientX - box.left) / box.width;
    const v = (pointer.clientY - box.top) / box.height;
    x = pad + (vertical ? 1 - v : u) * tile.width;
    y = tile.top + pad + (vertical ? u : v) * tile.height;
  }
  try {
    renderer.begin(width, height, dpr, now / 1000, x, y, active?.tile.visible ? active.tile.id : 0,
      glass.liquidity / 100, glass.tint / 100, fx.reduce);
    for (const { id, top, width, height, control, accent } of rows) {
      const cy = top + pad + height / 2;
      switch (control.kind) {
        case "slider":
          renderer.slider(id, pad, cy, width, height >= 32 ? 1 : 20 / 37, control.value, accent);
          break;
        case "toggle":
          renderer.toggle(id, pad, cy, control.value);
          break;
        case "tabs":
          renderer.tabs(id, pad + width / 2, cy, control.value, control.labels.join("\n"), control.views.join("\n"));
          break;
      }
    }
    const moving = renderer.end();
    for (const tile of rows) {
      // end() answers for the whole frame. A drifting seek thumb waits for its
      // next pixel, also while a switch next to it still glides.
      tile.dirty = moving && !tile.drift;
      if (tile.dirty) schedule();
      const { node, ctx, width, height, top, control } = tile;
      if (control.kind === "slider") tile.drawn = control.value;
      const w = Math.round((width + 2 * pad) * dpr);
      const h = Math.round((height + 2 * pad) * dpr);
      if (ctx.canvas.width !== w) ctx.canvas.width = w;
      if (ctx.canvas.height !== h) ctx.canvas.height = h;
      ctx.globalCompositeOperation = "copy";
      ctx.drawImage(atlas, 0, Math.round(top * dpr), w, h, 0, 0, w, h);
      if (!node.dataset.rustGlass) node.dataset.rustGlass = control.kind;
    }
  } catch (error) {
    fallback(error);
  }
}

function measure(tile: Tile) {
  const { node, control, ctx } = tile;
  const vertical = control.kind === "slider" && control.vertical;
  const width = vertical ? node.offsetHeight : node.offsetWidth;
  const height = vertical ? node.offsetWidth : node.offsetHeight;
  // tab_bar.rs uses a 77 point pitch with 8.5 points at either end.
  tile.width = control.kind === "tabs" ? control.labels.length * 77 + 17 : width;
  tile.height = height;
  const scale = width / (tile.width || 1);
  const style = ctx.canvas.style;
  style.width = `${width + 2 * pad * scale}px`;
  style.height = `${height + 2 * pad}px`;
  style.left = `${(node.offsetWidth - width) / 2 - pad * scale}px`;
  style.top = `${(node.offsetHeight - height) / 2 - pad}px`;
  style.rotate = vertical ? "-90deg" : "";
  readAccent(tile);
  glide(tile);
}

export function rustWidget(node: HTMLElement, state: () => Control | false) {
  $effect(() => {
    // Phones keep the DOM controls. They look alike, and a single slider would
    // load 4 MB of WebAssembly and a WebGPU device, redrawn while music plays.
    if (!glassActive() || app.compact || !("gpu" in navigator && navigator.gpu) || failed) return;
    const canvas = document.createElement("canvas");
    canvas.className = "rust-widget";
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    canvas.setAttribute("aria-hidden", "true");
    const tile: Tile = { id: ++nextId, node, ctx, width: 0, height: 0, top: 0, visible: false, dirty: true,
      // ThinBar marks the bars that only seek on release with this class.
      accent: 0, seek: !!node.querySelector(".fill.seek"), drift: false, drawn: 0, glideUntil: 0,
      control: { kind: "toggle", value: false, disabled: true } };
    const resize = new ResizeObserver(() => measure(tile));
    const visibility = new IntersectionObserver(([entry]) => {
      tile.visible = entry.isIntersecting;
      if (tile.visible && tiles.has(tile)) void load();
      glide(tile);
    });
    const events = new AbortController();
    const opts = { capture: true, passive: true, signal: events.signal };
    // widgets.css gives the canvas the accent as its text color. A theme, a look
    // or the music style that changes it starts a transition there.
    canvas.addEventListener("transitionrun", e => {
      if (e.propertyName !== "color") return;
      readAccent(tile);
      glide(tile);
    }, opts);
    function release() {
      if (active?.tile !== tile) return;
      active = undefined;
      glide(tile);
    }
    function detach() {
      release();
      clearTimeout(tile.settle);
      tile.settle = undefined;
      resize.disconnect();
      visibility.disconnect();
      if (tiles.delete(tile) && renderer) {
        renderer.remove(tile.id);
        // A view change may mount replacements in the same Svelte flush.
        // Otherwise release the WebGPU surface and font atlas with the last control.
        if (!tiles.size) queueMicrotask(() => { if (!tiles.size) disposeRenderer(); });
      }
      delete node.dataset.rustGlass;
      canvas.remove();
    }
    node.addEventListener("pointerdown", e => {
      if (!e.isPrimary || e.button || !node.dataset.rustGlass || ("disabled" in tile.control && tile.control.disabled)) return;
      active = { tile, pointer: e, start: e };
      glide(tile);
    }, opts);
    // Small steps by key or wheel keep the full spring as well.
    if (tile.seek) for (const type of ["keydown", "wheel"]) node.addEventListener(type, () => glide(tile), opts);
    // Switches can capture the pointer on their enclosing button.
    const owner: HTMLElement = node.closest("button") ?? node;
    owner.addEventListener("pointermove", e => {
      if (active?.tile !== tile || active.pointer.pointerId !== e.pointerId) return;
      active.pointer = e;
      schedule(tile);
    }, opts);
    for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) owner.addEventListener(type, release, opts);
    // Without capture: that would also hear the focus leave another element,
    // which every press causes, and let go of the thumb at once.
    window.addEventListener("blur", release, { signal: events.signal });
    $effect(() => {
      const control = state();
      if (!control || failed) return detach();
      const previous = tile.control;
      tile.control = control;
      if (!tiles.has(tile)) {
        node.append(canvas);
        tiles.add(tile);
        // Device pixels also change with the zoom level and the monitor.
        try { resize.observe(node, { box: "device-pixel-content-box" }); }
        catch { resize.observe(node); /* WebKit */ }
        visibility.observe(node);
        measure(tile);
      } else if (control.kind === "tabs" || (control.kind === "slider" &&
        previous.kind === "slider" && control.vertical !== previous.vertical)) {
        measure(tile);
      }
      if (control.kind === "tabs") void glass.tint;
      void fx.reduce;
      if (control.kind === "slider" && previous.kind === "slider") follow(tile, previous.value, control.value);
      else glide(tile);
    });
    return () => {
      events.abort();
      detach();
    };
  });
}
