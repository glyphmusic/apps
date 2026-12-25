use super::*;

#[tokio::test]
async fn configured_server_resolves_and_downloads_without_fallback() {
    use std::io::{Read, Write};
    let _g = paths::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("GLYPH_DATA_DIR", dir.path().join("data"));
    std::env::set_var("GLYPH_CACHE_DIR", dir.path().join("cache"));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let track = Track {
        id: "known".into(), source: ProviderId::Audius, title: "Song".into(), artist: "Artist".into(),
        album: None, duration_ms: None, cover_url: None, isrc: None, permalink: None, external_ids: Default::default(), explicit: false, explicit_rating: None,
        popularity: None,
    };
    let resolved = serde_json::json!({"matched":track,"source":{"kind":"stream","provider":"audius","url":"/v1/audio/audius/known"},"confidence":1.0}).to_string();
    let video = Track { id: "abcdefghijk".into(), source: ProviderId::YouTube, ..track.clone() };
    let legacy = serde_json::json!({"matched":video,"source":{"kind":"stream","provider":"youtube","url":"/v1/audio/youtube/abcdefghijk"},"confidence":1.0}).to_string();
    let fixture = std::thread::spawn(move || {
        let mut targets = Vec::new();
        let replies = [
            (200, serde_json::json!({"server_version":"test","protocol_version":1,"providers":["audius","youtube"]}).to_string()),
            (200, resolved),
            (200, legacy),
            (503, serde_json::json!({"code":"unavailable","message":"test outage"}).to_string()),
            (200, serde_json::json!({"provider":"youtube","url":"/v1/download/youtube/abcdefghijk"}).to_string()),
        ];
        for (status,body) in replies {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let mut socket = loop {
                match listener.accept() {
                    Ok((s,_)) => break s,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(5)),
                    Err(e) => panic!("missing server request: {e}"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
            let mut request = Vec::new();
            loop {
                let mut chunk = [0;4096];
                let n = socket.read(&mut chunk).unwrap();
                if n == 0 { break; }
                request.extend_from_slice(&chunk[..n]);
                if let Some(end) = request.windows(4).position(|v| v == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                    let len = headers.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0);
                    if request.len() >= end + 4 + len { break; }
                }
            }
            targets.push(String::from_utf8_lossy(&request).lines().next().unwrap().to_string());
            write!(socket, "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
        targets
    });
    let mut config = Config::default();
    config.server_url = base.clone();
    config.providers.youtube_mode = crate::config::YouTubeMode::Server;
    config.providers.extractor = crate::config::Extractor::YtDlp;
    let backend = Backend::new(config).await.unwrap();
    assert!(backend.active_providers().contains(&ProviderId::YouTube));
    let result = backend.resolve(&track).await.unwrap().unwrap();
    assert!(matches!(result.source, PlaybackSource::Stream { url, .. } if url == format!("{base}/v1/audio/audius/known")));
    assert!(matches!(backend.resolve(&video).await.unwrap().unwrap().source,
        PlaybackSource::Embed { embed_id, .. } if embed_id == video.id));
    assert!(backend.download(&video).await.unwrap().is_none());
    assert!(backend.cur().download_url(&track).await.unwrap().is_none());
    assert!(backend.cur().video_resolve(&video.id).await.is_err());
    // The answer from above is still kept for a replay.
    backend.clear_stream_cache_for(&track);
    assert!(backend.resolve(&track).await.is_err(), "server errors must not use cached direct URLs");
    let _session = account::test_access(&base, "valid");
    // A server match for a track without a known video id must be remembered
    // so the next download does not repeat either search.
    let mut unknown = track.clone();
    unknown.source = ProviderId::Deezer;
    unknown.title = "Server match".into();
    unknown.id = "1234".into();
    for _ in 0..2 {
        let hit = backend.cur().download_url(&unknown).await.unwrap().unwrap();
        assert_eq!(hit, (ProviderId::YouTube, format!("{base}/v1/download/youtube/abcdefghijk?quality=standard")));
    }
    assert_eq!(fixture.join().unwrap(), ["GET /v1/health HTTP/1.1", "POST /v1/resolve HTTP/1.1", "POST /v1/resolve HTTP/1.1", "POST /v1/resolve HTTP/1.1", "POST /v1/download HTTP/1.1"]);

    // Known or cached YouTube ID skips /v1/download roundtrip.
    let inner = backend.cur();
    let mut deezer = Track {
        id: "3845609381".into(), source: ProviderId::Deezer, title: "s".into(), artist: "yungalligator".into(),
        album: None, duration_ms: Some(170_000), cover_url: None, isrc: None, permalink: None, external_ids: Default::default(), explicit: false, explicit_rating: None,
        popularity: None,
    };
    let yt = Track {
        id: "vEa2biPJuRg".into(), source: ProviderId::YouTube, title: "s".into(), artist: "yungalligator".into(),
        album: None, duration_ms: Some(170_000), cover_url: None, isrc: None, permalink: None, external_ids: Default::default(), explicit: false, explicit_rating: None,
        popularity: None,
    };
    inner.resolver.remember(&deezer, &yt, 0.9);
    let job = downloads::Job { progress: Arc::default(), quality: crate::config::AudioQuality::High };
    let (provider, url) = downloads::run_job(job, inner.download_url(&deezer)).await.unwrap().unwrap();
    assert_eq!((provider, url), (ProviderId::YouTube, format!("{base}/v1/download/youtube/vEa2biPJuRg?quality=high")));
    deezer.external_ids.insert(ProviderId::YouTube, "abcdefghijk".into());
    let job2 = downloads::Job { progress: Arc::default(), quality: crate::config::AudioQuality::Standard };
    let (provider2, url2) = downloads::run_job(job2, inner.download_url(&deezer)).await.unwrap().unwrap();
    assert_eq!((provider2, url2), (ProviderId::YouTube, format!("{base}/v1/download/youtube/abcdefghijk?quality=standard")));

    // Saved audio wins before warm-cache or resolver lookups.
    let source = dir.path().join("saved.mp3");
    std::fs::write(&source, b"saved audio").unwrap();
    let saved = backend.downloads.store_copy(&track, ProviderId::Audius, &source).unwrap();
    backend.warm(vec![track.clone()]);
    for _ in 0..2 {
        let result = backend.resolve(&track).await.unwrap().unwrap();
        assert!(matches!(result.source, PlaybackSource::Stream { url, .. } if url == saved.to_string_lossy()));
    }
    std::env::remove_var("GLYPH_DATA_DIR");
    std::env::remove_var("GLYPH_CACHE_DIR");
}

#[tokio::test]
async fn set_config_reevaluates_providers_priority_and_server() {
    let _g = paths::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("GLYPH_DATA_DIR", dir.path().join("data"));
    std::env::set_var("GLYPH_CACHE_DIR", dir.path().join("cache"));

    let mut direct = Config::default();
    direct.server_url = "off".into();
    direct.providers.youtube_mode = crate::config::YouTubeMode::Server;
    direct.providers.extractor = crate::config::Extractor::YtDlp;
    let b = Backend::new(direct.clone()).await.unwrap();
    assert_eq!(b.mode(), BackendMode::Direct);
    assert_eq!(b.active_providers().contains(&ProviderId::YouTube), ytdlp::locate(None).is_some());
    assert!(!b.active_providers().contains(&ProviderId::Jamendo));

    let mut cfg = direct;
    cfg.keys.youtube = Some("k".into());
    cfg.keys.jamendo_client_id = Some("j".into());
    cfg.providers.enabled.push(ProviderId::YouTube);
    cfg.providers.priority = vec![ProviderId::YouTube, ProviderId::Audius];
    cfg.language = "de".into();
    b.provider_cooling_down(ProviderId::Audius);
    b.set_config(cfg).await.unwrap();
    let active = b.active_providers();
    assert!(active.contains(&ProviderId::YouTube) && active.contains(&ProviderId::Jamendo));
    assert_eq!(b.config().resolved_language(), "de");
    assert_eq!(b.config().providers.priority[0], ProviderId::YouTube);

    // Unreachable configured server stays in server mode; no silent direct traffic.
    let mut cfg2 = Config::clone(&b.config());
    cfg2.server_url = "http://127.0.0.1:9".into();
    b.set_config(cfg2).await.unwrap();
    assert!(matches!(b.mode(), BackendMode::Server { .. }));

    std::env::remove_var("GLYPH_DATA_DIR");
    std::env::remove_var("GLYPH_CACHE_DIR");
}

#[test]
fn offline_audio_and_disabled_provider_filtering() {
    let dir = tempfile::tempdir().unwrap();
    let streams = dir.path().join("streams");
    let youtube = dir.path().join("youtube");
    std::fs::create_dir_all(&streams).unwrap();
    std::fs::create_dir_all(&youtube).unwrap();
    let song = dedupe::test_track(ProviderId::Archive, "saved", "Saved", "Artist", Some(200));
    let partial = dedupe::test_track(ProviderId::Archive, "partial", "Partial", "Artist", Some(200));
    let empty = dedupe::test_track(ProviderId::Archive, "empty", "Empty", "Artist", Some(200));
    std::fs::write(streams.join(format!("{}.mp3", stream_cache_name(&song))), b"audio").unwrap();
    std::fs::write(streams.join(format!("{}.part", stream_cache_name(&partial))), b"partial").unwrap();
    std::fs::write(streams.join(format!("{}.mp3", stream_cache_name(&empty))), b"").unwrap();
    let video = dedupe::test_track(ProviderId::YouTube, "abcdefghijk", "Video", "Artist", Some(200));
    std::fs::write(youtube.join("abcdefghijk.webm"), b"audio").unwrap();
    let cached = OfflineAudio::scan_dirs(streams, youtube);
    assert!(cached.contains(&song));
    assert!(cached.contains(&video));
    assert!(!cached.contains(&partial));
    assert!(!cached.contains(&empty));
    let mut other_provider = video;
    other_provider.source = ProviderId::Archive;
    assert!(!cached.contains(&other_provider));

    let mut merged = dedupe::test_track(ProviderId::Deezer, "dz-1", "Merged", "Artist", Some(180));
    merged.external_ids.insert(ProviderId::YouTube, "yt-1".into());
    merged.external_ids.insert(ProviderId::Deezer, "dz-1".into());
    let dz_only = dedupe::test_track(ProviderId::Deezer, "dz-2", "DZ Only", "Artist", Some(180));
    let enabled = [ProviderId::YouTube];

    let Some(SearchEvent::Results { provider, tracks }) = filter_search_event(
        SearchEvent::Results { provider: ProviderId::Deezer, tracks: vec![merged, dz_only] },
        &enabled,
    ) else {
        panic!("expected filtered results");
    };
    assert_eq!(provider, ProviderId::YouTube);
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].source, ProviderId::YouTube);
    assert_eq!(tracks[0].id, "yt-1");
    assert_eq!(tracks[0].permalink.as_deref(), Some("https://www.youtube.com/watch?v=yt-1"));
    assert!(!tracks[0].external_ids.contains_key(&ProviderId::Deezer));
    assert!(filter_search_event(
        SearchEvent::ProviderError { provider: ProviderId::Deezer, message: "err".into() },
        &enabled,
    ).is_none());
}

#[tokio::test]
async fn refresh_server_recovers_from_offline_after_server_update() {
    use std::io::{Read, Write};
    let _g = paths::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("GLYPH_DATA_DIR", dir.path().join("data"));
    std::env::set_var("GLYPH_CACHE_DIR", dir.path().join("cache"));

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());

    let fixture = std::thread::spawn(move || {
        // Initial Backend::new retries /v1/health 3 times while the server restarts,
        // then subsequent refresh_server() probes succeed with the updated version.
        let replies = [
            (503, serde_json::json!({"code":"unavailable","message":"restarting"}).to_string()),
            (503, serde_json::json!({"code":"unavailable","message":"restarting"}).to_string()),
            (503, serde_json::json!({"code":"unavailable","message":"restarting"}).to_string()),
            (200, serde_json::json!({"server_version":"0.2.0","protocol_version":1,"providers":["audius","youtube"],"playlist_max_tracks":7000,"capabilities":[glyph_protocol::capability::TASTE_ENGINE]}).to_string()),
        ];
        for (status, body) in replies {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let mut socket = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && std::time::Instant::now() < deadline => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(e) => panic!("missing server request: {e}"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
            let mut request = Vec::new();
            loop {
                let mut chunk = [0; 4096];
                let n = socket.read(&mut chunk).unwrap();
                if n == 0 { break; }
                request.extend_from_slice(&chunk[..n]);
                if request.windows(4).any(|v| v == b"\r\n\r\n") { break; }
            }
            write!(
                socket,
                "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ).unwrap();
        }
    });

    let mut config = Config::default();
    config.server_url = base;
    let backend = Backend::new(config).await.unwrap();
    assert!(matches!(backend.mode(), BackendMode::Server { ref server_version, .. } if server_version == "offline"));
    assert!(backend.active_providers().is_empty());

    let before = backend.cur();
    assert!(backend.refresh_server().await.unwrap());
    assert!(Arc::ptr_eq(&before.covers, &backend.cur().covers));
    assert!(backend.cur().server_taste_engine);
    assert_eq!(library::playlist_track_limit(), 7000);
    library::set_playlist_track_limit(library::MAX_PLAYLIST_TRACKS);
    assert!(matches!(backend.mode(), BackendMode::Server { ref server_version, .. } if server_version == "0.2.0"));
    assert!(backend.active_providers().contains(&ProviderId::YouTube));

    fixture.join().unwrap();
    std::env::remove_var("GLYPH_DATA_DIR");
    std::env::remove_var("GLYPH_CACHE_DIR");
}

#[tokio::test]
async fn multi_playlist_1050_song_migration_defers_matching_without_server_flood() {
    use crate::import::accounts::{Collection, Fetched, LibrarySource, Migrated, MigrationEvent, Overview, Service};
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct FifteenLists;
    #[async_trait::async_trait]
    impl LibrarySource for FifteenLists {
        fn service(&self) -> Service { Service::Spotify }
        async fn overview(&self) -> anyhow::Result<Overview> { Ok(Overview { account: "test".into(), collections: vec![], notes: vec![] }) }
        async fn fetch(&self, c: &Collection) -> anyhow::Result<Fetched> {
            let tracks = (0..70)
                .map(|i| Track {
                    id: format!("{}-{i}", c.id),
                    source: ProviderId::Spotify,
                    title: format!("Song {i}"),
                    artist: "Artist".into(),
                    album: None,
                    duration_ms: Some(180_000),
                    cover_url: None,
                    isrc: None,
                    permalink: None,
                    external_ids: Default::default(),
                    explicit: false, explicit_rating: None,
                    popularity: None,
                })
                .collect();
            Ok(Fetched::Tracks(tracks))
        }
    }

    let _g = paths::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("GLYPH_DATA_DIR", dir.path().join("data"));
    std::env::set_var("GLYPH_CACHE_DIR", dir.path().join("cache"));

    // Mock glyph-server that counts EVERY non-health API call.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let stop_srv = stop.clone();
    let api_calls = Arc::new(AtomicUsize::new(0));
    let calls_srv = api_calls.clone();
    let srv = std::thread::spawn(move || {
        let health = serde_json::json!({"server_version":"test","protocol_version":1,"providers":["youtube"]}).to_string();
        while !stop_srv.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut s, _)) => {
                    let _ = s.set_nonblocking(false);
                    let mut buf = [0u8; 4096];
                    let n = s.read(&mut buf).unwrap_or(0);
                    let first = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or("").to_string();
                    if first.starts_with("GET /v1/health") {
                        let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{health}", health.len());
                    } else {
                        calls_srv.fetch_add(1, Ordering::SeqCst);
                        let err = r#"{"code":"rate_limited","message":"unexpected api call","retry_after_s":60}"#;
                        let _ = write!(s, "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{err}", err.len());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(5)),
                Err(_) => break,
            }
        }
    });

    let mut cfg = Config::default();
    cfg.server_url = base;
    cfg.providers.enabled = vec![ProviderId::YouTube];
    cfg.providers.youtube_only = true;
    cfg.providers.youtube_mode = crate::config::YouTubeMode::Server;
    let backend = Backend::new(cfg).await.unwrap();

    // Case 1: 15 playlists × 70 songs = 1,050 songs with known counts -> ALL 15 defer immediately (0 server calls!).
    let cols: Vec<Collection> = (0..15)
        .map(|i| Collection::playlist(&format!("pl{i}"), &format!("Playlist {i}"), Some(70), None, None))
        .collect();
    let (tx, mut rx) = crate::flume_like::channel();
    backend.migrate(Arc::new(FifteenLists), cols, tx, Arc::new(AtomicBool::new(false))).await.unwrap();
    let mut total_songs = 0usize;
    let mut deferred_lists = 0usize;
    while let Some(ev) = rx.recv().await {
        if let MigrationEvent::Done { result: Migrated::Tracks(res), .. } = ev {
            total_songs += res.ordered.len();
            if res.sure.is_empty() && res.unsure.is_empty() && res.not_found.is_empty() {
                deferred_lists += 1;
            }
        }
    }
    assert_eq!(total_songs, 1050);
    assert_eq!(deferred_lists, 15, "all 15 playlists must defer when known total > 100");
    assert_eq!(api_calls.load(Ordering::SeqCst), 0, "1,050-song transfer must make 0 server resolve/hint calls");

    // Case 2: 15 playlists × 70 songs with UNKNOWN counts -> only playlist 1 (70 <= 100) runs matching,
    // and playlists 2..15 defer immediately; server fallback halts on the very first 429 (<= 4 calls!).
    let cols_unknown: Vec<Collection> = (0..15)
        .map(|i| Collection::playlist(&format!("u{i}"), &format!("Unknown {i}"), None, None, None))
        .collect();
    let (tx2, mut rx2) = crate::flume_like::channel();
    backend.migrate(Arc::new(FifteenLists), cols_unknown, tx2, Arc::new(AtomicBool::new(false))).await.unwrap();
    let mut total_songs2 = 0usize;
    let mut deferred_lists2 = 0usize;
    while let Some(ev) = rx2.recv().await {
        if let MigrationEvent::Done { result: Migrated::Tracks(res), .. } = ev {
            total_songs2 += res.ordered.len();
            if res.sure.is_empty() && res.unsure.is_empty() && res.not_found.is_empty() {
                deferred_lists2 += 1;
            }
        }
    }
    assert_eq!(total_songs2, 1050);
    assert_eq!(deferred_lists2, 14, "playlists 2..15 must defer once cumulative count exceeds 100");
    assert!(api_calls.load(Ordering::SeqCst) <= 4, "server fallback must halt immediately on 429 (got {})", api_calls.load(Ordering::SeqCst));

    stop.store(true, Ordering::Relaxed);
    srv.join().unwrap();
    std::env::remove_var("GLYPH_DATA_DIR");
    std::env::remove_var("GLYPH_CACHE_DIR");
}

#[tokio::test]
#[ignore]
async fn live_benchmark_download_preparing_and_total_speed() {
    let _g = paths::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("GLYPH_DATA_DIR", dir.path().join("data"));
    std::env::set_var("GLYPH_CACHE_DIR", dir.path().join("cache"));

    let mut config = Config::default();
    config.server_url = String::new(); // official https://api.glyph.my
    config.providers.youtube_mode = crate::config::YouTubeMode::Server;
    config.providers.youtube_only = true;
    config.audio.download_quality = crate::config::AudioQuality::High;
    let backend = Arc::new(Backend::new(config).await.unwrap());

    // Brand-new cold Deezer track (never played, not in local resolver_cache).
    let cold = Track {
        id: "108481364".into(),
        source: ProviderId::Deezer,
        title: "Mein Nachbar".into(),
        artist: "Kellerkommando".into(),
        album: Some("Belzebub".into()),
        duration_ms: Some(197_000),
        cover_url: None,
        isrc: Some("DEA621500610".into()),
        permalink: None,
        external_ids: Default::default(),
        explicit: false, explicit_rating: None,
        popularity: None,
    };

    // Measure exact "Preparing download" duration (until fraction() becomes Some)
    // and total download time for our NEW Backend::download() path!
    let t0 = std::time::Instant::now();
    let b_poll = backend.clone();
    let t_poll = cold.clone();
    let monitor = tokio::spawn(async move {
        let mut first_progress = None;
        loop {
            if let Some(Some(frac)) = b_poll.download_progress(&t_poll) {
                first_progress = Some((t0.elapsed(), frac));
                break;
            }
            if t0.elapsed() > std::time::Duration::from_secs(30) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        first_progress
    });
    let saved = backend.download(&cold).await.unwrap().expect("downloaded file");
    let total_cold = t0.elapsed();
    let preparing_cold = monitor.await.unwrap();
    let bytes = std::fs::metadata(&saved).unwrap().len();
    eprintln!(
        "LIVE NEW (cold track, no cache): preparing={:?}, total={:.2}s, size={} B ({:.2} MB/s)",
        preparing_cold.map(|(d, f)| format!("{:.0} ms (first frac {:.1}%)", d.as_secs_f64() * 1000.0, f * 100.0)),
        total_cold.as_secs_f64(),
        bytes,
        (bytes as f64 / (1024.0 * 1024.0)) / total_cold.as_secs_f64()
    );
    assert!(bytes > 100_000);
    assert!(preparing_cold.is_some(), "must leave Preparing download before completion");
    assert!(total_cold.as_secs_f64() < 10.0, "cold ranged download should take a few seconds, not ~109s");

    // Now remove download, keep resolver_cache (simulates hovered/previously-resolved song):
    assert!(backend.remove_download(&cold));
    let t1 = std::time::Instant::now();
    let b_poll2 = backend.clone();
    let t_poll2 = cold.clone();
    let monitor2 = tokio::spawn(async move {
        loop {
            if let Some(Some(frac)) = b_poll2.download_progress(&t_poll2) {
                return Some((t1.elapsed(), frac));
            }
            if t1.elapsed() > std::time::Duration::from_secs(30) {
                return None;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    });
    let saved2 = backend.download(&cold).await.unwrap().expect("downloaded file 2");
    let total_cached_id = t1.elapsed();
    let preparing_cached_id = monitor2.await.unwrap();
    let bytes2 = std::fs::metadata(&saved2).unwrap().len();
    eprintln!(
        "LIVE NEW (cached YouTube ID): preparing={:?}, total={:.2}s, size={} B ({:.2} MB/s)",
        preparing_cached_id.map(|(d, f)| format!("{:.0} ms (first frac {:.1}%)", d.as_secs_f64() * 1000.0, f * 100.0)),
        total_cached_id.as_secs_f64(),
        bytes2,
        (bytes2 as f64 / (1024.0 * 1024.0)) / total_cached_id.as_secs_f64()
    );
    assert_eq!(bytes, bytes2);

    std::env::remove_var("GLYPH_DATA_DIR");
    std::env::remove_var("GLYPH_CACHE_DIR");
}

/// r-dlp and yt-dlp are optional downloads and phones have neither, so
/// "Local" must not leave YouTube songs unplayable while the server has them.
#[tokio::test]
async fn local_youtube_without_an_extractor_asks_the_server() {
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let _g = paths::ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("GLYPH_DATA_DIR", dir.path().join("data"));
    std::env::set_var("GLYPH_CACHE_DIR", dir.path().join("cache"));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let song = dedupe::test_track(ProviderId::YouTube, "abcdefghijk", "Song", "Artist", Some(200_000));
    let answer = serde_json::json!({"matched":song,"source":{"kind":"stream","provider":"youtube","url":"/v1/audio/youtube/abcdefghijk"},"confidence":1.0}).to_string();
    let resolves = Arc::new(AtomicUsize::new(0));
    let seen = resolves.clone();
    std::thread::spawn(move || for socket in listener.incoming() {
        let Ok(mut socket) = socket else { return };
        let mut request = [0; 8192];
        let n = socket.read(&mut request).unwrap_or(0);
        let body = if request[..n].starts_with(b"POST /v1/resolve") {
            seen.fetch_add(1, Ordering::SeqCst);
            answer.clone()
        } else {
            serde_json::json!({"server_version":"test","protocol_version":1,"providers":["youtube"]}).to_string()
        };
        let _ = write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    });
    let mut config = Config::default();
    config.server_url = base.clone();
    config.providers.youtube_mode = crate::config::YouTubeMode::Local;
    let backend = Backend::new(config.clone()).await.unwrap();
    let _session = account::test_access(&base, "valid");
    let played = backend.cur().resolve(&song).await.unwrap().unwrap();
    assert!(matches!(played.source, PlaybackSource::Stream { url, .. } if url.ends_with("/v1/audio/youtube/abcdefghijk")));
    assert_eq!(resolves.load(Ordering::SeqCst), 1);

    // Local mode promises that nothing goes through the server.
    config.providers.local_search = true;
    config.taste.server_collab = false;
    let backend = Backend::new(config).await.unwrap();
    let error = backend.cur().resolve(&song).await.err().unwrap();
    assert_eq!(error.to_string(), ERR_YOUTUBE_FAILED);
    assert_eq!(resolves.load(Ordering::SeqCst), 1);
    std::env::remove_var("GLYPH_DATA_DIR");
    std::env::remove_var("GLYPH_CACHE_DIR");
}

#[test]
fn prepared_sources_never_mix_two_uploads_of_a_song() {
    let upload = |id: &str, title: &str| dedupe::test_track(ProviderId::YouTube, id, title, "Artist", Some(200_000));
    let (song, video) = (upload("aaaaaaaaaaa", "Song"), upload("bbbbbbbbbbb", "Song (Official Video)"));
    assert_eq!(dedupe::track_key(&song), dedupe::track_key(&video));
    let warm = WarmCache::default();
    for t in [&song, &video] {
        let source = PlaybackSource::Stream { provider: t.source, url: format!("https://s/{}", t.id), mime: None };
        keep_warm(&warm, warm_key(t), &Resolved { track: t.clone(), source, confidence: 1.0 });
    }
    let found = |t: &Track| warm.entries.lock().unwrap().get(&warm_key(t)).and_then(|(_, r)| r.clone()).map(|r| r.track.id);
    assert_eq!((found(&song), found(&video)), (Some(song.id.clone()), Some(video.id.clone())));
    warm.forget(&song);
    assert_eq!((found(&song), found(&video)), (None, None));
}
