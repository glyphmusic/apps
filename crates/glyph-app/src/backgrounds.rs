//! Background pictures (Settings › Appearance › Background): the user's own
//! (`glyph_core::backgrounds`) and those of enabled plugins' looks. The UI
//! picks one by setting `config.visuals.bg_image` to the id listed here.

use crate::controller::Core;
use serde_json::{json, Value};
use std::sync::Arc;

type Res<T = ()> = Result<T, String>;
type C<'a> = &'a Arc<Core>;

/// `{ items: [{ id, url, plugin, kind }] }`: own backgrounds (newest first), then the
/// plugins' (`plugin` = the plugin's name, `kind` = `"video"` or `"image"`).
pub fn backgrounds_list(core: C<'_>) -> Value {
    let own = glyph_core::backgrounds::list().into_iter().filter_map(|n| {
        let p = glyph_core::backgrounds::path(&n)?;
        let kind = if glyph_core::backgrounds::is_video_name(&n) { "video" } else { "image" };
        Some(json!({ "id": format!("own:{n}"), "url": crate::host::asset_url(&p), "plugin": Value::Null, "kind": kind }))
    });
    let theirs = crate::plugins::look_backgrounds(core).into_iter().map(|(id, p, name)| {
        let kind = if glyph_core::backgrounds::is_video_name(&p.to_string_lossy()) { "video" } else { "image" };
        json!({ "id": id, "url": crate::host::asset_url(&p), "plugin": name, "kind": kind })
    });
    json!({ "items": own.chain(theirs).collect::<Vec<_>>() })
}

/// Stores a picture the UI sends (base64, already scaled down); returns its id
/// and uploads it to the user's account in the background if signed in.
pub async fn background_add(core: C<'_>, data: String) -> Res<String> {
    let name = crate::rt::spawn_blocking(move || glyph_core::backgrounds::add_base64(&data).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())??;
    if let Ok(b) = core.backend_or_err() {
        let nm = name.clone();
        crate::rt::spawn(async move {
            if let Err(e) = b.upload_background(&nm).await {
                tracing::debug!("background upload skipped: {e:#}");
            }
        });
    }
    Ok(format!("own:{name}"))
}

/// Deletes one of the user's own pictures (plugins' go with the plugin)
/// and removes it from the synced account storage if signed in.
pub fn background_remove(core: C<'_>, id: String) -> Res {
    let name = id.strip_prefix("own:").ok_or_else(|| "only own pictures can be removed".to_string())?;
    glyph_core::backgrounds::remove(name).map_err(|e| e.to_string())?;
    if let Ok(b) = core.backend_or_err() {
        let nm = name.to_string();
        crate::rt::spawn(async move {
            let _ = b.delete_background(&nm).await;
        });
    }
    Ok(())
}
