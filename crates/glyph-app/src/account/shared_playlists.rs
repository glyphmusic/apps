//! Shared playlists, invitations and collaborative edits.

use super::*;

/// Owner handle and owner-side playlist id of library playlist `id` (my own
/// playlist when it has no `collab` link yet).
fn collab_target(core: &Core, id: &str) -> Res<(String, String, bool)> {
    let collab = {
        let st = core.st();
        st.library.playlist(id).ok_or_else(|| "no such playlist".to_string())?.collab.clone()
    };
    match collab {
        Some(c) => Ok((c.owner.clone(), c.id.clone(), c.is_member())),
        None => {
            let me = core.backend().and_then(|b| b.account()).ok_or_else(|| "account not ready".to_string())?;
            Ok((me.account.handle, id.to_string(), false))
        }
    }
}

/// Puts a shared-playlist fetch into the library and tells the UI.
fn collab_apply(core: &Core, m: &glyph_core::collab::CollabMirror) {
    let changed = glyph_core::collab::apply(&mut core.st().library, m);
    if changed {
        core.library_changed();
    }
}

/// Puts a fresh copy of one joined playlist into the library.
fn collab_apply_one(core: &Core, p: &glyph_core::server_client::CollabPlaylist) {
    if p.role != "member" || !p.ready {
        return;
    }
    let id = glyph_core::collab::mirror_id(&p.owner.id, &p.id);
    {
        let mut st = core.st();
        let Some(pos) = st.library.playlists.iter().position(|x| x.id == id) else { return };
        let pl = glyph_core::collab::to_playlist(p, Some(&st.library.playlists[pos]));
        if st.library.playlists[pos] == pl {
            return;
        }
        st.library.playlists[pos] = pl;
    }
    core.library_changed();
}

/// Reads the shared playlists again and updates the joined ones.
async fn collab_reload(core: &Arc<Core>) -> Res<glyph_core::collab::CollabMirror> {
    let b = need_backend(core)?;
    let m = b.collab_refresh().await.map_err(err)?;
    collab_apply(core, &m);
    Ok(m)
}

/// A song change on a joined playlist (already made locally): sends it to
/// the owner's playlist; on failure reloads it and says so.
pub(crate) fn collab_push_edit(core: &Arc<Core>, id: &str, add: Vec<Track>, remove: Vec<String>) {
    if add.is_empty() && remove.is_empty() {
        return;
    }
    collab_send(core, id, glyph_core::server_client::CollabEdit { add, remove, ..Default::default() });
}

/// A rename or reorder of a joined playlist (already made locally).
pub(crate) fn collab_push_details(core: &Arc<Core>, id: &str, name: Option<String>, order: Option<Vec<String>>) {
    if name.is_none() && order.is_none() {
        return;
    }
    collab_send(core, id, glyph_core::server_client::CollabEdit { name, order, ..Default::default() });
}

fn collab_send(core: &Arc<Core>, id: &str, edit: glyph_core::server_client::CollabEdit) {
    let Ok((owner, pid, true)) = collab_target(core, id) else { return };
    let Some(b) = core.backend() else { return };
    let core = core.clone();
    crate::rt::spawn(async move {
        match b.collab_edit(&owner, &pid, edit).await {
            Ok(p) => collab_apply_one(&core, &p),
            Err(e) => {
                tracing::info!("shared playlist edit: {e:#}");
                let _ = collab_reload(&core).await;
                core.toast_key("toast.collab_failed", "error");
            }
        }
    });
}

/// Leaves a joined playlist (deleting it from the library).
pub(crate) fn collab_leave(core: &Arc<Core>, id: &str) {
    let Ok((owner, pid, true)) = collab_target(core, id) else { return };
    let Some(b) = core.backend() else { return };
    let Some(me) = b.account() else { return };
    {
        let mut st = core.st();
        st.library.playlists.retain(|p| p.id != id);
    }
    core.library_changed();
    let core = core.clone();
    crate::rt::spawn(async move {
        if let Err(e) = b.collab_remove_member(&owner, &pid, &me.account.handle).await {
            tracing::info!("leave shared playlist: {e:#}");
            let _ = collab_reload(&core).await;
            core.toast_key("toast.collab_failed", "error");
        }
    });
}

/// `collab_refresh` {} -> CollabList
pub async fn collab_refresh(core: C<'_>) -> Res<glyph_core::server_client::CollabList> {
    need_acct(core)?;
    Ok(collab_reload(core).await?.list)
}

/// Whether the server copy of an owned collaborative playlist has changes
/// that the owner's local library does not have yet.
fn owner_playlist_differs(core: &Core, id: &str, p: &glyph_core::server_client::CollabPlaylist) -> bool {
    if p.role != "owner" || !p.ready {
        return false;
    }
    let st = core.st();
    let Some(pl) = st.library.playlist(id) else { return false };
    let local_ids: Vec<String> = pl.tracks.iter().map(glyph_core::sync::track_id).collect();
    let remote_ids: Vec<String> = p.tracks.iter().map(glyph_core::sync::track_id).collect();
    local_ids != remote_ids
        || (!p.name.trim().is_empty() && pl.name != glyph_core::library::clean_playlist_name(&p.name))
        || pl.description != glyph_core::library::clean_description(&p.description)
        || pl.track_added_by != p.added_by
}

/// `collab_get` { id } -> CollabPlaylist | null (id: library playlist id).
pub async fn collab_get(core: C<'_>, id: String) -> Res<Option<glyph_core::server_client::CollabPlaylist>> {
    let acc = need_acct(core)?;
    let b = need_backend(core)?;
    let (owner, pid, _) = collab_target(core, &id)?;
    match b.collab_get(&owner, &pid).await {
        Ok(p) => {
            collab_apply_one(core, &p);
            if p.role == "owner" && (!p.members.is_empty() || !p.pending.is_empty() || p.link.is_some()) {
                let marked = {
                    let mut st = core.st();
                    match st.library.playlist_mut(&id) {
                        Some(pl) if pl.collab.is_none() => {
                            pl.collab = Some(glyph_core::library::CollabRef {
                                owner: p.owner.handle.clone(),
                                owner_id: p.owner.id.clone(),
                                id: p.id.clone(),
                                role: "owner".into(),
                            });
                            true
                        }
                        _ => false,
                    }
                };
                if marked {
                    core.library_changed();
                }
            }
            if owner_playlist_differs(core, &id, &p) {
                let acc2 = acc.clone();
                crate::rt::spawn(async move { acc2.sync_now().await });
            }
            Ok(Some(p))
        }
        Err(e) if matches!(server_error(&e), Some((404, _))) => Ok(None),
        Err(e) => Err(err(e)),
    }
}

/// `collab_invite` { id, handle? } -> { code?, url? }
pub async fn collab_invite(core: C<'_>, id: String, handle: Option<String>) -> Res<glyph_core::server_client::CollabInviteLink> {
    let acc = need_acct(core)?;
    let b = need_backend(core)?;
    let (owner, pid, member) = collab_target(core, &id)?;
    if member {
        return Err("only the owner invites".into());
    }
    let name = core.st().library.playlist(&id).map(|p| p.name.clone());
    let handle = handle.map(|h| h.trim().trim_start_matches('@').to_string()).filter(|h| !h.is_empty());
    let link = b.collab_invite(&owner, &pid, handle.as_deref(), name.as_deref()).await.map_err(err)?;
    // Readable from now on, so the people invited can see it.
    b.sync_collab_playlist(&pid);
    {
        let changed = {
            let mut st = core.st();
            match st.library.playlist_mut(&id) {
                Some(p) if p.collab.is_none() => {
                    p.collab = Some(glyph_core::library::CollabRef { owner: owner.clone(), owner_id: b.account().map(|a| a.account.id).unwrap_or_default(), id: pid.clone(), role: "owner".into() });
                    true
                }
                _ => false,
            }
        };
        if changed {
            core.library_changed();
        }
    }
    glyph_core::collab::request_refresh();
    let acc2 = acc.clone();
    crate::rt::spawn(async move { acc2.sync_now().await });
    Ok(link)
}

/// `collab_revoke_link` { id }
pub async fn collab_revoke_link(core: C<'_>, id: String) -> Res {
    need_acct(core)?;
    let b = need_backend(core)?;
    let (owner, pid, _) = collab_target(core, &id)?;
    b.collab_revoke_link(&owner, &pid).await.map_err(err)?;
    let _ = collab_reload(core).await;
    Ok(())
}

/// `collab_remove_member` { id, member } (own handle: leave).
pub async fn collab_remove_member(core: C<'_>, id: String, member: String) -> Res {
    need_acct(core)?;
    let b = need_backend(core)?;
    let (owner, pid, _) = collab_target(core, &id)?;
    b.collab_remove_member(&owner, &pid, member.trim().trim_start_matches('@')).await.map_err(err)?;
    let _ = collab_reload(core).await;
    Ok(())
}

/// `collab_invite_info` { code } -> InviteInfo
pub async fn collab_invite_info(core: C<'_>, code: String) -> Res<glyph_core::server_client::InviteInfo> {
    need_acct(core)?;
    let b = need_backend(core)?;
    b.collab_invite_info(code.trim()).await.map_err(err)
}

/// `collab_accept` { code } -> CollabSummary
pub async fn collab_accept(core: C<'_>, code: String) -> Res<glyph_core::server_client::CollabSummary> {
    need_acct(core)?;
    let b = need_backend(core)?;
    let s = b.collab_accept(code.trim()).await.map_err(err)?;
    let _ = collab_reload(core).await;
    Ok(s)
}

/// `collab_decline` { code }
pub async fn collab_decline(core: C<'_>, code: String) -> Res {
    need_acct(core)?;
    let b = need_backend(core)?;
    b.collab_decline(code.trim()).await.map_err(err)?;
    Ok(())
}

/// `playlist_search` { q } -> PublicSearch
pub async fn playlist_search(core: C<'_>, q: String) -> Res<glyph_core::server_client::PublicSearch> {
    need_acct(core)?;
    let b = need_backend(core)?;
    let q = q.trim().to_string();
    if q.is_empty() {
        return Ok(Default::default());
    }
    b.playlist_search(&q).await.map_err(err)
}
