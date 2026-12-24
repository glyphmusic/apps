//! Profile pages, visibility settings and images.

use super::*;

/// Songs and picture links of a profile as the UI shows it.
async fn profile_value(core: &Arc<Core>, acc: &Arc<Acct>, handle: &str) -> Res<Value> {
    let b = need_backend(core)?;
    let h = handle.trim().trim_start_matches('@').to_ascii_lowercase();
    let p = b.profile(&h).await.map_err(err)?;
    let avatar = match &p.avatar {
        Some(sha) => acc.image_url(&b, &p.handle, sha).await,
        None => None,
    };
    let banner = match &p.banner {
        Some(sha) => acc.image_url(&b, &p.handle, sha).await,
        None => None,
    };
    let mut playlists = Vec::new();
    for pl in &p.playlists {
        // Own playlists come from the library; others show what the server sent.
        let local = p.own.then(|| core.st().library.playlist(&pl.id).map(|l| l.tracks.clone())).flatten();
        let mut tracks = local.unwrap_or_else(|| pl.preview.clone());
        if !p.own && (tracks.len() as u32) < pl.songs && playlists.len() < 8 {
            if let Ok(full) = b.profile_playlist(&p.handle, &pl.id).await {
                tracks = full.tracks;
            }
        }
        let cover = match &pl.cover {
            Some(sha) => acc.image_url(&b, &p.handle, sha).await,
            None => None,
        };
        playlists.push(json!({ "id": pl.id, "owner_id": pl.owner_id, "created_at": pl.created_at, "name": pl.name, "tracks": tracks, "cover": cover }));
    }
    let mut mutual_friends = Vec::new();
    for m in &p.mutual_friends {
        mutual_friends.push(person_value(acc, &b, m).await);
    }
    let sections = if !p.sections.is_empty() {
        glyph_core::config::normalize_profile_sections(&p.sections)
    } else if p.own {
        glyph_core::config::normalize_profile_sections(&core.st().config.sharing.profile_sections)
    } else {
        glyph_core::config::default_profile_sections()
    };
    Ok(json!({
        "handle": p.handle,
        "name": p.display_name.as_deref().unwrap_or(&p.handle),
        "avatar": avatar,
        "banner": banner,
        "bio": null,
        "created_at": p.created_at,
        "followers": p.followers,
        "following": p.following,
        "badges": p.badges,
        "badge_info": p.badge_info,
        "supporter_tier": p.supporter_tier,
        "links": p.links,
        "color": p.color,
        "now": p.now,
        "playlists": playlists,
        "top_artists": p.artists,
        "top_tracks": p.top,
        "is_me": p.own,
        "follows": p.follows,
        "requested": p.requested,
        "follow_requests": p.follow_requests,
        "mutual_friends": mutual_friends,
        "mutual_count": p.mutual_count,
        "can_match": p.can_match,
        "match_percent": p.match_percent,
        "private": p.private,
        "recent": p.recent,
        "sections": sections,
    }))
}

/// `{ handle, avatar, at }` with the picture as a link the UI can show.
async fn person_value(acc: &Arc<Acct>, b: &Arc<Backend>, p: &glyph_protocol::ProfilePerson) -> Value {
    let avatar = match &p.avatar {
        Some(sha) => acc.image_url(b, &p.handle, sha).await,
        None => None,
    };
    json!({ "handle": p.handle, "avatar": avatar, "at": p.at })
}

/// `{ incoming, sent }`: people who asked to follow me, and people I asked.
pub async fn follow_requests(core: C<'_>) -> Res<Value> {
    let acc = need_acct(core)?;
    let b = need_backend(core)?;
    let r = b.follow_requests().await.map_err(err)?;
    let (mut incoming, mut sent) = (Vec::new(), Vec::new());
    for p in &r.incoming {
        incoming.push(person_value(&acc, &b, p).await);
    }
    for p in &r.sent {
        sent.push(person_value(&acc, &b, p).await);
    }
    Ok(json!({ "incoming": incoming, "sent": sent }))
}

/// Accepts or declines someone's request to follow me.
pub async fn follow_request_answer(core: C<'_>, handle: String, accept: bool) -> Res {
    need_acct(core)?;
    let b = need_backend(core)?;
    b.follow_request_answer(handle.trim().trim_start_matches('@'), accept).await.map_err(err)
}

pub async fn profile(core: C<'_>, handle: String) -> Res<Value> {
    let acc = need_acct(core)?;
    profile_value(core, &acc, &handle).await
}

/// Fetches a profile picture or banner (by handle + sha256) as a data URL
/// with account authorization when signed in, cached on disk and in memory.
pub async fn profile_image(core: C<'_>, handle: String, sha: String) -> Res<Option<String>> {
    let acc = need_acct(core)?;
    let b = need_backend(&core)?;
    let h = handle.trim().trim_start_matches('@').to_ascii_lowercase();
    if h.is_empty() || sha.len() != 64 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Ok(None);
    }
    Ok(acc.image_url(&b, &h, &sha).await)
}

/// `{ tracks, avatar, members: [{ handle, avatar }], added_by: { songId: handle } }`: the songs of a shown
/// playlist, the owner's avatar and who edits it with the owner.
pub async fn profile_playlist(core: C<'_>, handle: String, id: String) -> Res<Value> {
    let b = need_backend(&core)?;
    let p = b.profile_playlist(handle.trim().trim_start_matches('@'), &id).await.map_err(err)?;
    Ok(json!({ "tracks": p.tracks, "avatar": p.avatar, "members": p.members, "added_by": p.added_by }))
}

/// A website's small icon as a data URL (the server fetches it, so the site
/// never sees who looks at a profile; kept on disk locally too). `None`: no
/// icon; the app shows its own.
pub async fn profile_favicon(core: C<'_>, host: String) -> Res<Option<String>> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return Ok(None);
    }
    if let Ok(acc) = need_acct(core) {
        if let Some(v) = acc.g().favicons.get(&host) {
            return Ok(v.clone());
        }
    }
    let bytes = match need_backend(core) {
        Ok(b) => match b.favicon(&host).await {
            Ok(v) => v,
            Err(e) => match glyph_core::account::cached_favicon_bytes(&host) {
                Some(v) => Some(v),
                None => return Err(err(e)),
            },
        },
        Err(_) => glyph_core::account::cached_favicon_bytes(&host),
    };
    let url = bytes.map(|b| format!("data:image/webp;base64,{}", b64_encode(&b)));
    if let Ok(acc) = need_acct(core) {
        let mut g = acc.g();
        if g.favicons.len() > 256 {
            g.favicons.clear();
        }
        g.favicons.insert(host, url.clone());
    }
    Ok(url)
}

pub async fn profile_block(core: C<'_>, handle: String, on: bool) -> Res {
    need_acct(core)?;
    let b = need_backend(core)?;
    b.profile_block(handle.trim().trim_start_matches('@'), on).await.map_err(err)
}

pub async fn profile_discover(core: C<'_>, targets: Value) -> Res<Value> {
    need_acct(core)?;
    need_backend(core)?.profile_discover(targets).await.map_err(err)
}

pub async fn profile_activity(core: C<'_>) -> Res<Value> {
    need_acct(core)?;
    let b = need_backend(core)?;
    let value = b.profile_activity().await.map_err(err)?;
    crate::notify::post_activity(core, &b, &value).await;
    Ok(value)
}

/// A short link to a Taste Match picture (`image`: PNG as base64).
pub async fn share_match(core: C<'_>, with: String, score: u32, image: String) -> Res<String> {
    need_acct(core)?;
    let b = need_backend(core)?;
    let png = super::b64_decode(image.trim()).filter(|p| !p.is_empty()).ok_or_else(|| err(anyhow::anyhow!("not a picture")))?;
    b.share_match(&with, score.min(100), png).await.map_err(err)
}

/// Follows a person (or stops); answers the new counts.
pub async fn profile_follow(core: C<'_>, handle: String, on: bool) -> Res<Value> {
    need_acct(core)?;
    let b = need_backend(core)?;
    let f = b.profile_follow(handle.trim().trim_start_matches('@'), on).await.map_err(err)?;
    Ok(json!(f))
}

fn effective_sections(core: &Core, remote: &[String]) -> Vec<String> {
    if !remote.is_empty() {
        glyph_core::config::normalize_profile_sections(remote)
    } else {
        glyph_core::config::normalize_profile_sections(&core.st().config.sharing.profile_sections)
    }
}

async fn settings_value(core: &Arc<Core>, acc: &Arc<Acct>, s: &ProfileSettings) -> Value {
    let (mut avatar_url, mut banner_url) = (None, None);
    if let (Some(b), Some(me)) = (core.backend(), stored(core)) {
        if let Some(sha) = &s.avatar {
            avatar_url = acc.image_url(&b, &me.account.handle, sha).await;
        }
        if let Some(sha) = &s.banner {
            banner_url = acc.image_url(&b, &me.account.handle, sha).await;
        }
    }
    json!({
        "avatar": s.avatar, "banner": s.banner, "public": s.public, "show_recent": s.show_recent, "show_top": s.show_top,
        "taste_match": s.taste_match, "blocked": s.blocked, "follow_requests": s.follow_requests,
        "show_now": s.show_now, "show_artists": s.show_artists,
        "playlists": s.playlists, "sections": effective_sections(core, &s.sections),
        "display_name": s.display_name, "setup_done": s.setup_done,
        "links": s.links, "color": s.color, "supporter_tier": s.supporter_tier,
        "avatar_url": avatar_url, "banner_url": banner_url,
    })
}

pub async fn profile_settings(core: C<'_>) -> Res<Value> {
    let acc = need_acct(core)?;
    let core = core.clone();
    let b = need_backend(&core)?;
    let s = b.profile_settings().await.map_err(err)?;
    {
        let mut g = acc.g();
        g.settings = Some(s.clone());
        g.settings_checked = Some(Instant::now());
    }
    Ok(settings_value(&core, &acc, &s).await)
}

/// Sends a change and keeps the server's answer.
async fn patch_profile(core: &Arc<Core>, acc: &Arc<Acct>, mut patch: ProfilePatch) -> Res {
    let b = need_backend(core)?;
    let recent_on = patch.public == Some(true) || patch.taste_match.is_some()
        || patch.show_recent == Some(true) || patch.show_top == Some(true) || patch.show_artists == Some(true) || patch.show_now == Some(true);
    if let Some(sec) = patch.sections.take() {
        let norm = glyph_core::config::normalize_profile_sections(&sec);
        let cfg = {
            let mut st = core.st();
            st.config.sharing.profile_sections = norm.clone();
            st.config.clone()
        };
        adopt_config(core, cfg, false).await;
        patch.sections = Some(norm);
    }
    // Shown at once; the server's answer replaces it.
    if let Some(s) = acc.g().settings.as_mut() {
        if let Some(v) = patch.public {
            s.public = v;
        }
        if let Some(v) = patch.show_recent {
            s.show_recent = v;
        }
        if let Some(v) = patch.show_top {
            s.show_top = v;
        }
        if let Some(v) = patch.show_now {
            s.show_now = v;
        }
        if let Some(v) = patch.show_artists {
            s.show_artists = v;
        }
        if let Some(v) = patch.follow_requests {
            s.follow_requests = v;
        }
        if let Some(v) = patch.playlists.clone() {
            s.playlists = v;
        }
        if let Some(v) = patch.sections.clone() {
            s.sections = v;
        }
        if let Some(v) = patch.links.clone() {
            s.links = v;
        }
        if let Some(v) = patch.color.clone() {
            s.color = (!v.is_empty()).then_some(v);
        }
    }
    match b.profile_update(patch).await {
        Ok(p) => {
            acc.g().settings = Some(p);
            if recent_on {
                {
                    let mut g = acc.g();
                    g.recent_sent.clear();
                    g.top_sent = None;
                    g.now_sent = None;
                    g.artists_sent.clear();
                }
                acc.profile_recent_changed();
            }
            Ok(())
        }
        Err(e) => {
            acc.g().settings = None;
            Err(err(e))
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn profile_update(
    core: C<'_>,
    public: Option<bool>,
    show_recent: Option<bool>,
    show_top: Option<bool>,
    show_now: Option<bool>,
    show_artists: Option<bool>,
    taste_match: Option<String>,
    playlists: Option<Vec<String>>,
    sections: Option<Vec<String>>,
    links: Option<Vec<ProfileLink>>,
    color: Option<String>,
    display_name: Option<String>,
    setup_done: Option<bool>,
    follow_requests: Option<bool>,
) -> Res {
    let acc = need_acct(core)?;
    patch_profile(core, &acc, ProfilePatch { public, show_recent, show_top, show_now, show_artists, taste_match, follow_requests, playlists, sections, links, color, display_name, setup_done }).await
}

async fn current_settings(core: &Arc<Core>, acc: &Arc<Acct>) -> Res<ProfileSettings> {
    if let Some(s) = acc.g().settings.clone() {
        return Ok(s);
    }
    let s = need_backend(core)?.profile_settings().await.map_err(err)?;
    {
        let mut g = acc.g();
        g.settings = Some(s.clone());
        g.settings_checked = Some(Instant::now());
    }
    Ok(s)
}

pub async fn profile_reorder_playlist(core: C<'_>, order: Vec<String>, from: usize, to: usize) -> Res {
    let acc = need_acct(core)?;
    let core = core.clone();
    let s = current_settings(&core, &acc).await?;
    if from == to || from >= order.len() || to >= order.len() {
        return Ok(());
    }
    let mut order = order;
    let id = order.remove(from);
    order.insert(to, id);
    let ids: Vec<String> = order.into_iter().filter(|i| s.playlists.contains(i)).collect();
    if ids != s.playlists {
        patch_profile(&core, &acc, ProfilePatch { playlists: Some(ids), ..Default::default() }).await?;
    }
    Ok(())
}

pub async fn profile_toggle_playlist(core: C<'_>, id: String) -> Res {
    let acc = need_acct(core)?;
    let core = core.clone();
    if core.st().library.playlist(&id).is_none_or(|p| p.local_only) {
        return Ok(());
    }
    let s = current_settings(&core, &acc).await?;
    let mut ids = s.playlists.clone();
    match ids.iter().position(|x| *x == id) {
        Some(i) => {
            ids.remove(i);
        }
        None => ids.push(id),
    }
    // Playlists deleted meanwhile drop out.
    {
        let st = core.st();
        ids.retain(|i| st.library.playlist(i).is_some());
    }
    patch_profile(&core, &acc, ProfilePatch { playlists: Some(ids), ..Default::default() }).await
}

/// Cuts a picture from the UI (already cropped) down to the upload limit.
fn prepare_upload(bytes: &[u8], banner: bool) -> Result<Vec<u8>, String> {
    if bytes.len() as u64 > glyph_core::profile_images::MAX_SOURCE_BYTES {
        return Err("too_big".into());
    }
    let img = image::load_from_memory(bytes).map_err(|_| "generic".to_string())?;
    let img = if banner { img.thumbnail(1500, 500) } else { img.thumbnail(512, 512) };
    for quality in [82.0, 70.0, 58.0] {
        let out = glyph_core::profile_images::encode_webp(&img, quality).map_err(|_| "generic".to_string())?;
        if out.len() <= glyph_core::profile_images::MAX_UPLOAD_BYTES {
            return Ok(out);
        }
    }
    Err("too_big".into())
}

async fn set_image(core: &Arc<Core>, acc: &Arc<Acct>, banner: bool, bytes: Option<Vec<u8>>) -> Res {
    let b = need_backend(core)?;
    let p = b.profile_set_image(banner, bytes).await.map_err(err)?;
    acc.g().settings = Some(p);
    acc.refresh_avatar();
    Ok(())
}

/// `image`: the cropped picture as a data URL; `null` removes it.
pub async fn profile_set_image(core: C<'_>, banner: bool, image: Option<String>) -> Res {
    let acc = need_acct(core)?;
    let bytes = match image {
        None => None,
        Some(url) => {
            let raw = b64_decode(url.split_once(',').map_or(url.as_str(), |x| x.1)).ok_or_else(|| "generic".to_string())?;
            let out = crate::rt::spawn_blocking(move || prepare_upload(&raw, banner)).await.map_err(|e| e.to_string())??;
            Some(out)
        }
    };
    set_image(core, &acc, banner, bytes).await
}

pub async fn profile_remove_image(core: C<'_>, banner: bool) -> Res {
    let acc = need_acct(core)?;
    set_image(core, &acc, banner, None).await
}

/// File dialog, then the picture is centred, cut and uploaded.
pub async fn profile_pick_image(core: C<'_>, banner: bool) -> Res {
    let acc = need_acct(core)?;
    let core = core.clone();
    let Some(path) = core.host.pick_file(None, "Images", &["jpg", "jpeg", "png", "webp"]).await? else {
        return Ok(());
    };
    let bytes = crate::rt::spawn_blocking(move || glyph_core::profile_images::prepare(&path, banner).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())??;
    set_image(&core, &acc, banner, Some(bytes)).await
}
