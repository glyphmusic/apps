//! Glyph's transparent WebGPU widget atlas. The DOM owns focus and accessibility.
use crate::app::Display;
use crate::gpu::Gpu;
use crate::input::Event;
use crate::prelude::*;
use serde::Serializer;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

pub(crate) fn serialize_id<S: Serializer>(id: &Id, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&id.0)
}

/// This embedder has no standalone window.
pub fn run(_: Options, _: impl App + 'static) -> Result<(), String> {
    Err("Use Widgets::create for embedded controls".into())
}

/// One device, font atlas and animation context for the entire WebView.
#[wasm_bindgen]
pub struct Widgets {
    ctx: Context,
    display: Display,
    controls: HashMap<u32, Id>,
}

#[wasm_bindgen]
impl Widgets {
    /// Create the renderer offscreen. Until ready, native DOM controls stay visible.
    pub async fn create(canvas: HtmlCanvasElement) -> Result<Widgets, JsValue> {
        console_error_panic_hook::set_once();
        let instance = Gpu::instance();
        let surface = instance.create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| e.to_string())?;
        let gpu = Gpu::request(instance, Some(&surface), true).await?;
        let validation = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let display = Display::new(gpu, surface, 1, 1, true)?;
        if let Some(error) = validation.pop().await {
            return Err(error.to_string().into());
        }
        let mut ctx = Context::new();
        ctx.clear_color = Color::TRANSPARENT;
        ctx.theme.dark = true;
        ctx.theme.adaptive = false;
        Ok(Widgets { ctx, display, controls: HashMap::new() })
    }

    /// Start a frame. Pointer coordinates are in atlas points.
    pub fn begin(&mut self, w: u32, h: u32, scale: f32, time: f64, x: f32, y: f32, active: u32,
                 liquidity: f32, tint: f32, reduce: bool) {
        self.display.resize(w, h);
        let ctx = &mut self.ctx;
        ctx.theme.lens.liquidity = liquidity;
        ctx.theme.blob.liquidity = liquidity;
        ctx.theme.glass_tint = tint;
        ctx.theme.reduce_motion = reduce;
        let mut events = vec![Event::PointerMoved(vec2(x, y))];
        let held = active != 0;
        if held != ctx.input.down {
            events.push(if held { Event::PointerDown } else { Event::PointerUp });
        }
        ctx.begin_frame(vec2(w as f32, h as f32) / scale, scale, time, &events);
        // The atlas can repack between frames, e.g. when a slider edit
        // deselects a preset. Use the DOM hit instead of last frame's bounds.
        if ctx.input.pressed && let Some(&id) = self.controls.get(&active) {
            ctx.grab(id);
        }
        // The DOM already applied the click or cancellation. A second
        // release in the widget would briefly toggle the new value back.
        ctx.input.released = false;
    }

    /// Tiles keep their interaction ID while their last frame is cached.
    pub fn remove(&mut self, id: u32) {
        self.controls.remove(&id);
    }

    /// Draw the showcase slider at its native height, or scaled for transport.
    pub fn slider(&mut self, id: u32, x: f32, cy: f32, width: f32, scale: f32, value: f32, rgb: u32) {
        let mut fraction = value;
        let response = region(&mut self.ctx, id, rect(x, cy - 16.0, width, 32.0), |ui| {
            ui.add(Slider::new(&mut fraction, 0.0..=1.0).width(width).scale(scale).tint(Color::hex(rgb)))
        });
        self.controls.insert(id, response.id);
    }

    /// The switch uses the same lifted thumb as the slider.
    pub fn toggle(&mut self, id: u32, x: f32, cy: f32, mut on: bool) {
        let response = region(&mut self.ctx, id, rect(x, cy - 15.5, 60.0, 31.0), |ui| {
            ui.add(Toggle::new(&mut on))
        });
        self.controls.insert(id, response.id);
    }

    /// Segmented pickers with equal or label-sized cells.
    pub fn segments(&mut self, id: u32, x: f32, cy: f32, width: f32, mut index: usize, labels: &str, fit: bool) {
        let names: Vec<_> = labels.split('\n').collect();
        let response = region(&mut self.ctx, id, rect(x, cy - 17.0, width, 34.0), |ui| {
            let picker = Segmented::new(&mut index, &names).width(width);
            ui.add(if fit { picker.fit() } else { picker })
        });
        self.controls.insert(id, response.id);
    }

    /// Use the showcase icons in the order configured by Glyph.
    pub fn tabs(&mut self, id: u32, cx: f32, cy: f32, mut index: usize, labels: &str, views: &str) {
        let icons = views.split('\n').map(|view| match view {
            "new" => Icon::Grid,
            "radio" => Icon::Wifi,
            "library" => Icon::Music,
            "search" => Icon::Search,
            _ => Icon::Home,
        });
        let items: Vec<_> = icons.zip(labels.split('\n')).collect();
        self.controls.insert(id, Id::new(id));
        TabBar::new(&mut index, &items).show_at(&mut self.ctx, Id::new(id), vec2(cx, cy));
    }

    /// Present once, even if several controls changed together.
    pub fn end(&mut self) -> bool {
        self.ctx.end_frame();
        self.display.upload(&mut self.ctx);
        if let Some(frame) = self.display.acquire() {
            self.display.present(&self.ctx, frame, || {});
        } else {
            self.ctx.request_repaint();
        }
        self.ctx.wants_repaint()
    }
}
