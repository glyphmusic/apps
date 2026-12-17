/* tslint:disable */
/* eslint-disable */

/**
 * One device, font atlas and animation context for the entire WebView.
 */
export class Widgets {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Start a frame. Pointer coordinates are in atlas points.
     */
    begin(w: number, h: number, scale: number, time: number, x: number, y: number, active: number, liquidity: number, tint: number, reduce: boolean): void;
    /**
     * Create the renderer offscreen. Until ready, native DOM controls stay visible.
     */
    static create(canvas: HTMLCanvasElement): Promise<Widgets>;
    /**
     * Present once, even if several controls changed together.
     */
    end(): boolean;
    /**
     * Tiles keep their interaction ID while their last frame is cached.
     */
    remove(id: number): void;
    /**
     * Segmented pickers with equal or label-sized cells.
     */
    segments(id: number, x: number, cy: number, width: number, index: number, labels: string, fit: boolean): void;
    /**
     * Draw the showcase slider at its native height, or scaled for transport.
     */
    slider(id: number, x: number, cy: number, width: number, scale: number, value: number, rgb: number): void;
    /**
     * Use the showcase icons in the order configured by Glyph.
     */
    tabs(id: number, cx: number, cy: number, index: number, labels: string, views: string): void;
    /**
     * The switch uses the same lifted thumb as the slider.
     */
    toggle(id: number, x: number, cy: number, on: boolean): void;
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_widgets_free: (a: number, b: number) => void;
    readonly widgets_begin: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => void;
    readonly widgets_create: (a: any) => any;
    readonly widgets_end: (a: number) => number;
    readonly widgets_remove: (a: number, b: number) => void;
    readonly widgets_segments: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly widgets_slider: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
    readonly widgets_tabs: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly widgets_toggle: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly wasm_bindgen_51f7911d78740528___convert__closures_____invoke___js_sys_76df0efa7711b979___Function_fn_wasm_bindgen_51f7911d78740528___JsValue_____wasm_bindgen_51f7911d78740528___sys__Undefined___js_sys_76df0efa7711b979___Function_fn_wasm_bindgen_51f7911d78740528___JsValue_____wasm_bindgen_51f7911d78740528___sys__Undefined_______true_: (a: number, b: number, c: any, d: any) => void;
    readonly wasm_bindgen_51f7911d78740528___convert__closures_____invoke___wasm_bindgen_51f7911d78740528___JsValue__core_ed718c3d60ebd546___result__Result_____wasm_bindgen_51f7911d78740528___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_51f7911d78740528___convert__closures_____invoke___wasm_bindgen_51f7911d78740528___sys__JsNullable_wgpu_d039cd6b4ca23738___backend__webgpu__webgpu_sys__gen_GpuError__GpuError___core_ed718c3d60ebd546___result__Result_____wasm_bindgen_51f7911d78740528___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_51f7911d78740528___convert__closures_____invoke___wasm_bindgen_51f7911d78740528___sys__JsNullable_wgpu_d039cd6b4ca23738___backend__webgpu__webgpu_sys__gen_GpuError__GpuError___core_ed718c3d60ebd546___result__Result_____wasm_bindgen_51f7911d78740528___JsError___true__11: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_51f7911d78740528___convert__closures_____invoke___wasm_bindgen_51f7911d78740528___sys__JsNullable_wgpu_d039cd6b4ca23738___backend__webgpu__webgpu_sys__gen_GpuError__GpuError___core_ed718c3d60ebd546___result__Result_____wasm_bindgen_51f7911d78740528___JsError___true__12: (a: number, b: number, c: any) => [number, number];
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_destroy_closure: (a: number, b: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
