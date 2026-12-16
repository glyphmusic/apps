//! AppKit draws behind the webview. Tauri replaces the previous effect on
//! the main thread and falls back to NSVisualEffectView before macOS 26.

use tauri::window::{Color, Effect, EffectsBuilder};
use tauri::{Manager, Window};

#[tauri::command]
pub fn set_native_glass(window: Window, enabled: bool) -> tauri::Result<()> {
    let mini = match window.label() {
        "main" => false,
        "mini" => true,
        _ => return Ok(()),
    };

    let effects = enabled.then(|| {
        EffectsBuilder::new()
            .effects([Effect::LiquidGlassRegular, Effect::HudWindow])
            .radius(if mini { 12.0 } else { 0.0 })
            .build()
    });
    window.set_effects(effects)?;

    // The mini window is already transparent around its rounded card.
    if !mini {
        let background = if enabled {
            Some(Color(0, 0, 0, 0))
        } else {
            window.config().app.windows[0].background_color
        };
        window.set_background_color(background)?;
    }
    Ok(())
}
