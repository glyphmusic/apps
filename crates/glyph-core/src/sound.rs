//! Device-local acoustic embedding cache, hydrated by the active UI profile.
use glyph_protocol::{ProviderId, Track};
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

type Embedding = [f32; 20];
type Profiles = HashMap<(ProviderId, String), Embedding>;
static PROFILES: LazyLock<RwLock<Profiles>> = LazyLock::new(Default::default);

pub fn update(reset: bool, rows: Vec<(ProviderId, String, Embedding)>) {
    let mut profiles = PROFILES.write().unwrap();
    if reset {
        profiles.clear();
    }
    for (source, id, vector) in rows.into_iter().take(2000) {
        if profiles.len() >= 2000 {
            profiles.clear();
        }
        if !id.is_empty() && vector.iter().all(|n| (0.0..=1.0).contains(n)) {
            profiles.insert((source, id), vector);
        }
    }
}

/// Mirrors audioSimilarity in the web client. A missing tempo is neutral.
pub fn similarity(a: &Track, b: &Track) -> Option<f32> {
    let profiles = PROFILES.read().unwrap();
    if profiles.is_empty() {
        return None;
    }
    let a = profiles.get(&(a.source, a.id.clone()))?;
    let b = profiles.get(&(b.source, b.id.clone()))?;
    let mut distance = 0.0;
    for i in 0..20 {
        if i == 19 && (a[i] == 0.0 || b[i] == 0.0) {
            continue;
        }
        distance += (a[i] - b[i]).powi(2) * if i < 16 { 1.0 } else { 0.5 };
    }
    Some((-3.0 * distance).exp())
}
