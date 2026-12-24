use super::search::{word_close, MatchTier};
use super::*;
use crate::config::TasteConfig;
use glyph_protocol::taste::{CollabArtistRec, TasteCollabResponse};
use glyph_protocol::ProviderId;

fn tr(title: &str, artist: &str) -> Track {
    Track {
        id: format!("{artist}:{title}"),
        source: ProviderId::Deezer,
        title: title.into(),
        artist: artist.into(),
        album: None,
        duration_ms: Some(210_000),
        cover_url: Some("https://img.example/c.jpg".into()),
        isrc: None,
        permalink: None,
        external_ids: Default::default(),
        explicit: false, explicit_rating: None,
        popularity: None,
    }
}

fn bare(title: &str, artist: &str) -> Track {
    Track {
        id: title.into(),
        source: ProviderId::Deezer,
        title: title.into(),
        artist: artist.into(),
        album: None,
        duration_ms: None,
        cover_url: None,
        isrc: None,
        permalink: None,
        external_ids: Default::default(),
        explicit: false, explicit_rating: None,
        popularity: None,
    }
}

#[test]
fn query_parsing_credits_and_phrases() {
    assert_eq!(
        credited_named("Petit Biscuit feat. XYLO"),
        vec![
            ("petit biscuit".to_string(), "Petit Biscuit".to_string()),
            ("xylo".to_string(), "XYLO".to_string())
        ]
    );
    assert_eq!(
        credited("Petit Biscuit feat. XYLO"),
        credited_named("Petit Biscuit feat. XYLO")
            .into_iter()
            .map(|(k, _)| k)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        credited_named("A, B & C"),
        vec![("a".into(), "A".into()), ("b".into(), "B".into()), ("c".into(), "C".into())]
    );
    assert_eq!(credited_named("  "), Vec::<(String, String)>::new());

    let (plain, ph) = parse_query("miles \"Blue in Green\" davis");
    assert_eq!(plain, "miles Blue in Green davis");
    assert_eq!(ph, vec!["blue in green".to_string()]);
    assert!(matches_phrases(&bare("Blue in Green", "Miles Davis"), &ph));
    assert!(!matches_phrases(&bare("Green in Blue", "Miles Davis"), &ph));
    let (_, open) = parse_query("\"so what");
    assert_eq!(open, vec!["so what".to_string()]);

    let taste = Taste::default();
    let amp = tr("Black & Yellow", "Wiz Khalifa");
    let word = tr("Black and Yellow", "Wiz Khalifa");
    let s_amp = score(&amp, "black and yellow", &taste);
    let s_word = score(&word, "black and yellow", &taste);
    assert!((s_amp - s_word).abs() < 0.01, "expected equal scores: {s_amp} vs {s_word}");
    assert!(matches_phrases(&amp, &["black and yellow".to_string()]));
    assert!(matches_phrases(&word, &["black & yellow".to_string()]));
}

#[test]
fn title_artist_and_typos_rank_right_song() {
    let taste = Taste::default();
    let right = bare("Believer", "Imagine Dragons");
    let cover = bare("Believer", "Some Cover Band");
    let other = bare("Thunder", "Imagine Dragons");
    for q in [
        "believer imagine dragons",
        "imagine dragons believer",
        "Believer - Imagine Dragons",
        "believer von imagine dragons",
        "believer by imagine dragons",
    ] {
        let r = score(&right, q, &taste);
        assert!(r > score(&cover, q, &taste), "{q}");
        assert!(r > score(&other, q, &taste), "{q}");
    }
    assert!(score(&bare("Halo", "Beyoncé"), "halo beyonce", &taste) > score(&bare("Halo", "Other"), "halo beyonce", &taste));
    let upload = bare("Imagine Dragons - Believer (Official Music Video)", "ImagineDragonsVEVO");
    assert!(score(&upload, "imagine dragons believer", &taste) > score(&cover, "imagine dragons believer", &taste));
    let feat = bare("Stay", "Justin Bieber feat. The Kid LAROI");
    assert!(score(&feat, "stay justin bieber", &taste) > score(&bare("Stay", "Rihanna"), "stay justin bieber", &taste));
    assert!(score(&right, "believer", &taste) > score(&other, "believer", &taste));

    // Typos and artist-prefixed queries
    assert!(score(&right, "beleiver", &taste) > score(&other, "beleiver", &taste) + 1.0);
    assert!(score(&right, "imagine dragns beleiver", &taste) > score(&other, "imagine dragns beleiver", &taste));
    assert!(score(&bare("Enter Sandman", "Metallica"), "metalica", &taste) > score(&bare("Something", "Other Band"), "metalica", &taste) + 1.0);
    assert!(!word_close("she", "the"));
    assert!(word_close("beleiver", "believer"));
    assert!(!word_close("believer", "achiever"));

    let s_artist_hit = score(&tr("Let It Happen", "Tame Impala"), "songs von Tame Impala", &taste);
    let s_artist_miss = score(&tr("Borderline", "Madonna"), "songs von Tame Impala", &taste);
    assert!(s_artist_hit > s_artist_miss, "{s_artist_hit} vs {s_artist_miss}");
}

#[test]
fn search_puts_the_meant_song_first_and_loses_no_version() {
    let taste = Taste::default();
    let hit = |title: &str, artist: &str, pop: u32| Track { popularity: Some(pop), ..tr(title, artist) };
    // Search, the song that is meant, and what must stay below it.
    for (q, best, below) in [
        ("get lucky", hit("Get Lucky (feat. Pharrell Williams & Nile Rodgers)", "Daft Punk", 88), hit("Get Lucky", "Cover Band", 40)),
        ("believer", hit("Believer", "Imagine Dragons", 80), hit("Believer (Radio Edit)", "Imagine Dragons", 85)),
        ("stay", hit("Stay", "Rihanna", 80), hit("Stay With Me", "Sam Smith", 90)),
        ("dont stop me now", hit("Don't Stop Me Now", "Queen", 80), hit("Dont Stop Me Now", "Party Band", 20)),
        ("pink", hit("So What", "P!nk", 80), hit("Money", "Pink Floyd", 80)),
        ("asap rocky", hit("Praise the Lord", "A$AP Rocky", 80), hit("ASAP Rocky", "Unknown", 10)),
        ("the weeknd", hit("Starboy", "The Weeknd", 80), hit("The Weeknd", "Unknown", 20)),
        ("humble kendrick", hit("HUMBLE.", "Kendrick Lamar", 80), hit("Humble", "Someone", 60)),
        ("bad company", hit("Bad Company - 2015 Remaster", "Bad Company", 60), hit("Bad Company", "Five Finger Death Punch", 60)),
        ("taylor swift long live", hit("Long Live", "Taylor Swift", 60), hit("Long Live - Live/2011", "Taylor Swift", 60)),
        ("lofi girl", hit("Snowman", "Lofi Girl", 50), hit("Girl (Lofi)", "Someone", 30)),
        ("mr brightside live", hit("Mr. Brightside (Live)", "The Killers", 40), hit("Mr. Brightside", "The Killers", 90)),
        ("shape of you karaoke", hit("Shape of You (Karaoke Version)", "Sing King Karaoke", 20), hit("Shape of You", "Ed Sheeran", 95)),
        ("lac troi", hit("L\u{1ea1}c Tr\u{f4}i", "S\u{1a1}n T\u{f9}ng M-TP", 60), hit("Lac Troi", "Unknown", 5)),
        ("animals", hit("Animals", "Martin Garrix", 70), hit("Animal", "Neon Trees", 70)),
        ("\u{5468}\u{6770}\u{4f26}\u{6674}\u{5929}", hit("\u{6674}\u{5929}", "\u{5468}\u{6770}\u{4f26}", 60), hit("\u{665a}\u{5b89}", "\u{5468}\u{6770}\u{4f26}", 60)),
    ] {
        let (a, b) = (score(&best, q, &taste), score(&below, q, &taste));
        assert!(a > b, "{q}: {a} vs {b}");
    }

    let catalog = |title: &str, ms: u64| Track { source: ProviderId::Deezer, id: title.into(), duration_ms: Some(ms), ..tr(title, "Avicii") };
    let rows = vec![
        catalog("Wake Me Up", 249_000),
        catalog("Wake Me Up (Avicii Speed Remix)", 424_000),
        catalog("Wake Me Up (EDX Miami Sunset Remix)", 392_000),
        catalog("Wake Me Up", 247_000),
        catalog("Hey Brother", 255_000),
    ];
    let shown = SearchQuery::new("wake me up").arrange(&rows, &[7.0, 5.0, 4.9, 4.8, 4.0]);
    // Only the copy is left out; the remixes follow the other song.
    assert_eq!(shown.order, [0, 4, 1, 2]);

    // Open libraries answer any word with podcasts and radio plays.
    let podcast = Track { source: ProviderId::Archive, ..tr("A Gentle Introduction to Quilt", "bjb") };
    assert!(!SearchQuery::new("get lucky").relevant(&podcast));
    for odd in ["", "!", "$", "(", "\u{130}\u{130}", "x - ", "[live"] {
        let t = tr(odd, odd);
        assert!(score(&t, odd, &taste).is_finite());
        SearchQuery::new(odd).arrange(&[t.clone(), t], &[1.0, 1.0]);
    }
}

#[test]
fn region_completeness_releases_and_noise_ranking() {
    let taste = Taste::default().with_region(Some("de"));
    let mut german = bare("Hello", "A");
    german.isrc = Some("DEUM71500123".into());
    german.cover_url = Some("https://x/c.jpg".into());
    german.duration_ms = Some(200_000);
    let mut us = german.clone();
    us.isrc = Some("USUM71500123".into());
    let plain = bare("Hello", "A");
    let (g, u, b) = (score(&german, "hello", &taste), score(&us, "hello", &taste), score(&plain, "hello", &taste));
    assert!(g > u && u > b, "{g} {u} {b}");
    assert_eq!(region_of("de-DE").as_deref(), Some("DE"));
    assert_eq!(region_of("en_US.UTF-8").as_deref(), Some("US"));
    assert_eq!(region_of("zh-Hans-CN").as_deref(), Some("CN"));
    assert_eq!(region_of("de"), None);

    let mut release = bare("Instant Crush", "Daft Punk");
    release.isrc = Some("USQX91300101".into());
    release.cover_url = Some("https://x/c.jpg".into());
    release.duration_ms = Some(337_000);
    let mut upload = bare("Daft Punk - Get Lucky", "Daft Punk");
    upload.cover_url = Some("https://x/w.jpg".into());
    assert!(score(&release, "daft punk", &taste) > score(&upload, "daft punk", &taste));
    assert!(score(&upload, "get lucky", &taste) > score(&release, "get lucky", &taste));

    let mut hit = tr("Believer", "Imagine Dragons");
    hit.popularity = Some(92);
    let mut obscure = tr("Believer", "Random Cover Band");
    obscure.popularity = Some(12);
    assert!(score(&hit, "believer", &taste) > score(&obscure, "believer", &taste));
    let mut yt_noisy = tr(
        "Imagine Dragons - Believer REACTION & Full Breakdown Analysis | 1 Hour Loop #shorts",
        "ReactChannel",
    );
    yt_noisy.source = ProviderId::YouTube;
    yt_noisy.duration_ms = Some(3_600_000);
    assert!(score(&hit, "believer", &taste) > score(&yt_noisy, "believer", &taste) + 3.0);
}

#[test]
fn taste_graph_search_picks_and_soft_genres() {
    let mut lib = Library::default();
    lib.liked.push(tr("Show Me How", "Men I Trust"));
    lib.followed.push(crate::library::FollowedArtist { name: "Liked Band".into(), track: None });
    lib.create_playlist("Night").tracks = vec![bare("Show Me How", "Men I Trust"), bare("Locket", "Crumb")];
    lib.search_items.push(crate::library::SearchItem::Song { track: bare("Hello", "Picked") });
    lib.search_items.push(crate::library::SearchItem::Artist { name: "Searched".into(), track: None });
    lib.search_items.push(crate::library::SearchItem::Query { text: "chill dream pop".into() });
    let taste = Taste::from_library(&lib);

    assert!(taste.artist_weight("Liked Band feat. X") > 0.9);
    assert!(taste.artist_weight("Searched") > 0.0);
    assert!(score(&bare("Hello", "Picked"), "hello", &taste) > score(&bare("Hello", "Other"), "hello", &taste));
    assert!(score(&bare("Hello", "Other"), "hello", &taste) > score(&bare("Hello (Karaoke)", "Other"), "hello", &taste));
    assert!(score(&bare("Bones", "Crumb"), "bones", &taste) > score(&bare("Bones", "Stranger"), "bones", &taste));
    assert!(
        taste.score_recommendation(&bare("Bones", "Crumb"), 0.5, TimeBucket::Night, false)
            > taste.score_recommendation(&bare("Bones", "Stranger"), 0.5, TimeBucket::Night, false)
    );
    assert!(score(&bare("Song", "Searched"), "song", &taste) > score(&bare("Song", "Other"), "song", &taste));
    assert!(score(&tr("Space Song", "Beach House"), "dream pop", &taste) > score(&tr("Enter Sandman", "Metallica"), "dream pop", &taste) + 0.8);
    assert!(taste.track_tag_affinity(&tr("When the Sun Hits", "Slowdive")) > taste.track_tag_affinity(&tr("Enter Sandman", "Metallica")) + 0.5);
}

#[test]
fn taste_breaks_ties_and_preserves_diversity() {
    let mut lib = Library::default();
    for i in 0..35 {
        lib.liked.push(tr(&format!("Track {i}"), "Obsession Band"));
    }
    lib.liked.push(tr("Hello Again", "Obsession Band"));
    lib.followed.push(crate::library::FollowedArtist { name: "Second Favorite".into(), track: None });
    lib.liked.push(tr("Great Song", "Second Favorite"));
    let taste = Taste::from_library(&lib);

    let exact_stranger = tr("Hello", "Stranger");
    let partial_fav = tr("Hello Again", "Obsession Band");
    let exact_fav = tr("Hello", "Obsession Band");
    assert!(score(&exact_stranger, "hello", &taste) > score(&partial_fav, "hello", &taste));
    assert!(score(&exact_fav, "hello", &taste) > score(&exact_stranger, "hello", &taste));
    assert_eq!(MatchTier::Open.taste_cap(), f32::INFINITY);
    assert!(
        taste.artist_weight("Second Favorite") > 0.50,
        "expected sublinear compression to preserve secondary favorite weight, got {}",
        taste.artist_weight("Second Favorite")
    );
}

#[test]
fn skips_count_against_artist_only_above_baseline() {
    let mut lib = Library::default();
    let now = 1_750_000_000;
    let mut at = now;
    let mut listen = |lib: &mut Library, t: &Track, pos: u64, skip: bool| {
        at += 300;
        lib.taste.record_playback_outcome_ctx(t, pos, Some(200_000), skip, !skip, SessionEventContext::Explicit, 18, false, at);
    };
    let fav = tr("Hit", "Heavy Rotation");
    let other = tr("Other", "Other Band");
    for i in 0..60 {
        listen(&mut lib, &fav, 200_000, false);
        listen(&mut lib, &other, 200_000, false);
        if i % 4 == 0 {
            listen(&mut lib, &fav, 8_000, true);
            listen(&mut lib, &other, 8_000, true);
            listen(&mut lib, &fav, 200_000, false);
            listen(&mut lib, &other, 200_000, false);
        }
    }
    let bad = tr("Nope", "Always Skipped");
    for _ in 0..5 {
        listen(&mut lib, &bad, 9_000, true);
        listen(&mut lib, &other, 200_000, false);
    }
    let taste = Taste::from_library_context(&lib, at + 10, 18, false);
    assert!(taste.artist_affinity("Heavy Rotation") > 0.5, "{}", taste.artist_affinity("Heavy Rotation"));
    assert!(taste.artist_affinity("Always Skipped") < -0.3, "{}", taste.artist_affinity("Always Skipped"));
}

#[test]
fn context_burst_and_autoplay_skips_respect_intent() {
    let mut lib = Library::default();
    let now = 1_750_000_000;
    let fav = tr("Let It Happen", "Tame Impala");
    lib.liked.push(fav.clone());

    // Rapid queue-surfing burst (< 3s each within 4s): 3rd track should not be poisoned.
    for (i, artist) in ["Surf Artist A", "Surf Artist B", "Surf Artist C"].iter().enumerate() {
        let t = tr(&format!("Track {i}"), artist);
        lib.taste.record_playback_outcome_ctx(&t, 1_800, Some(200_000), true, false, SessionEventContext::Library, 18, false, now + i as u64 * 3);
    }
    assert_eq!(lib.taste.artist_signals.get("surf artist c").map(|s| s.instant_skips).unwrap_or(0), 0);

    lib.taste.record_playback_outcome_ctx(&fav, 4_000, Some(200_000), true, false, SessionEventContext::Library, 18, false, now + 60);
    let radio_skip = tr("Unwanted Radio", "Radio Reject");
    let place = super::MisfitPlace::of_radio(&lib.taste, &fav.artist).unwrap();
    lib.taste.record_misfit_skip(&radio_skip, 900, Some(200_000), &place, now);
    lib.taste.record_misfit_skip(&radio_skip, 45_000, Some(600_000), &place, now);
    assert!(lib.taste.misfit_signals(now).is_empty());
    lib.taste.record_misfit_skip(&radio_skip, 4_000, Some(200_000), &place, now);
    assert_eq!(lib.taste.misfit_signals(now)[0].context, "radio:Tame Impala");
    lib.taste.record_misfit(&radio_skip, &place, glyph_protocol::taste::MisfitKind::Removed, now);
    lib.taste.record_misfit_skip(&radio_skip, 4_000, Some(200_000), &place, now);
    lib.taste.undo_misfit_removal(&radio_skip, &place);
    assert!(lib.taste.misfit_signals(now).is_empty());
    lib.taste.record_playback_outcome_ctx(&radio_skip, 4_000, Some(200_000), true, false, SessionEventContext::Radio, 18, false, now + 120);

    let skipped = tr("Unwanted Autoplay", "Random Autoplay Artist");
    lib.push_recent(skipped.clone());
    lib.record_play(&skipped);
    lib.record_skip(&skipped);
    lib.taste.record_playback_outcome(&skipped, 6_000, Some(200_000), true, false, 15, now + 180);

    let taste = Taste::from_library_context(&lib, now + 190, 18, false);
    assert!(taste.artist_affinity("Tame Impala") > 0.3);
    assert!(taste.artist_affinity("Radio Reject") < -0.3);
    assert!(taste.artist_affinity("Random Autoplay Artist") < -0.3);
    assert_eq!(taste.artist_weight("Random Autoplay Artist"), 0.0);
    assert_eq!(taste.inferred_intent().mode, ListeningMode::VibeReset);
    let prof = build_profile(&lib, &TasteConfig::default(), false, now + 190, 15);
    assert!(!prof.liked_artists.iter().any(|a| a.name == "Random Autoplay Artist"));

    // Heavy rotation plus two skips pauses suggestions without a lasting dislike.
    let hit = tr("Repeat", "Rotation");
    for i in 1..=5 {
        lib.taste.record_playback_outcome(&hit, 180_000, Some(180_000), false, true, 18, now + i * 200);
    }
    let events = lib.taste.session_events.len();
    for i in 1..=2 {
        lib.taste.record_playback_outcome(&hit, 7_000, Some(180_000), true, false, 18, now + 1000 + i * 60);
        assert_eq!(lib.taste.is_snoozed(&hit, now + 1120), i == 2);
    }
    assert_eq!(lib.taste.session_events.len(), events);
    assert_eq!(lib.taste.artist_signals["rotation"].total_skips(), 0);
    assert!(!lib.taste.is_disliked_track(&hit));
    assert!(!lib.taste.is_snoozed(&hit, now + 1120 + 3 * 86_400));
    lib.taste.snooze(&hit, 7, now + 1200);
    lib.taste.record_playback_outcome(&hit, 180_000, Some(180_000), false, true, 18, now + 1400);
    assert!(lib.taste.is_snoozed(&hit, now + 1500));
    lib.taste.snooze(&hit, 0, now + 1600);
    assert!(!lib.taste.is_snoozed(&hit, now + 1600));
}

#[test]
fn genres_are_learned_per_time_of_day_and_skips_then_lower_them() {
    let mut lib = Library::default();
    let now = 1_750_000_000;
    let rock = tr("Enter Sandman", "Metallica");
    let pop = tr("Levitating", "Dua Lipa");
    let rap = tr("DNA.", "Kendrick Lamar");
    for i in 0..10u64 {
        let at = now + i * 1000;
        lib.taste.record_playback_outcome_ctx(&pop, 200_000, Some(200_000), false, true, SessionEventContext::Explicit, 8, false, at);
        lib.taste.record_playback_outcome_ctx(&rap, 200_000, Some(200_000), false, true, SessionEventContext::Explicit, 13, false, at + 300);
        lib.taste.record_playback_outcome_ctx(&rock, 200_000, Some(200_000), false, true, SessionEventContext::Explicit, 20, false, at + 600);
    }
    let taste = Taste::from_library_context(&lib, now + 20_000, 20, false);
    assert!(taste.time_genre_affinity(&rock, TimeBucket::Evening) > 0.2);
    assert!(taste.time_genre_affinity(&rock, TimeBucket::Morning) < 0.0);
    assert!(taste.time_genre_affinity(&pop, TimeBucket::Morning) > 0.2);
    assert!(
        taste.score_recommendation(&rock, 0.5, TimeBucket::Evening, false)
            > taste.score_recommendation(&rock, 0.5, TimeBucket::Morning, false)
    );
    assert!(taste.day_genres(2)[TimeBucket::Evening.index()].iter().any(|g| g.contains("Metal") || g.contains("Rock")));

    let before = taste.time_genre_affinity(&pop, TimeBucket::Morning);
    lib.taste.record_playback_outcome_ctx(&pop, 3_000, Some(200_000), true, false, SessionEventContext::Radio, 8, false, now + 40_000);
    let tired = Taste::from_library_context(&lib, now + 40_000, 8, false);
    assert_eq!(tired.time_genre_affinity(&pop, TimeBucket::Morning), before);
    let other = tr("New Rules", "Dua Lipa");
    for i in 0..6u64 {
        lib.taste.record_playback_outcome_ctx(&other, 3_000, Some(200_000), true, false, SessionEventContext::Radio, 8, false, now + 40_000 + i * 600);
    }
    let after = Taste::from_library_context(&lib, now + 50_000, 8, false);
    assert!(after.time_genre_affinity(&pop, TimeBucket::Morning) < before);
    assert!(after.time_genre_affinity(&rock, TimeBucket::Evening) > 0.2);
}

#[test]
fn intent_actions_explicit_plays_and_replays_shape_taste() {
    let mut lib = Library::default();
    let now = 1_750_000_000;
    let kept = tr("Keeper", "Saved Artist");
    let other = tr("Other", "Plain Artist");
    lib.taste.record_intent_action(&kept, IntentAction::Saved, SessionEventContext::Explicit, now);
    lib.taste.record_playback_outcome_ctx(&kept, 200_000, Some(200_000), false, true, SessionEventContext::Explicit, 18, false, now + 10);
    lib.taste.record_playback_outcome_ctx(&other, 200_000, Some(200_000), false, true, SessionEventContext::Explicit, 18, false, now + 20);

    for i in 0..4u64 {
        let chosen = tr(&format!("Chosen {i}"), "Picked Artist");
        let radio = tr(&format!("Radio {i}"), "Radio Artist");
        lib.taste.record_playback_outcome_ctx(&chosen, 200_000, Some(200_000), false, true, SessionEventContext::Explicit, 18, false, now + 100 + i * 10);
        lib.taste.record_playback_outcome_ctx(&radio, 200_000, Some(200_000), false, true, SessionEventContext::Radio, 18, false, now + 105 + i * 10);
    }
    assert_eq!(lib.taste.artist_signals["radio artist"].passive_completions, 4);

    let t1 = tr("Show Me How", "Men I Trust");
    let t2 = tr("Space Song", "Beach House");
    lib.taste.record_playback_outcome_ctx(&t1, 210_000, Some(210_000), false, true, SessionEventContext::Explicit, 23, false, now + 300);
    lib.taste.record_intent_action(&t1, IntentAction::Replayed, SessionEventContext::Explicit, now + 400);
    lib.taste.record_intent_action(&t1, IntentAction::Replayed, SessionEventContext::Explicit, now + 600);
    lib.taste.record_playback_outcome_ctx(&t2, 220_000, Some(220_000), false, true, SessionEventContext::Explicit, 23, false, now + 800);
    assert!(!lib.taste.session_pairs.is_empty());

    let taste = Taste::from_library_context(&lib, now + 820, 23, false);
    assert!(taste.track_love_score(&kept) > 0.0);
    assert_eq!(taste.track_love_score(&other), 0.0);
    assert!(taste.artist_affinity("Saved Artist") > taste.artist_affinity("Plain Artist"));
    assert!(taste.artist_affinity("Picked Artist") > taste.artist_affinity("Radio Artist"));
    assert!(taste.artist_affinity("Radio Artist") > 0.0);
    assert!(taste.track_love_score(&t1) > 0.35);
    assert_eq!(taste.inferred_intent().mode, ListeningMode::Comfort);
}

#[test]
fn build_profile_modes_and_empty_library_defaults() {
    let legacy: Library = serde_json::from_str(r#"{"liked":[],"recent":[],"playlists":[]}"#).unwrap();
    assert!(legacy.taste.is_empty());
    let empty_taste = Taste::from_library(&legacy);
    assert!(empty_taste.is_empty());
    assert!(build_daily_mixes(&legacy, &empty_taste, &[], "2026-11-22", 12, false).is_empty());
    let prof = build_profile(&legacy, &TasteConfig::default(), false, 1000, 12);
    assert_eq!((prof.mode.as_str(), prof.signals_count), ("local", 0));

    let cfg: crate::Config = toml::from_str("").unwrap();
    assert!(cfg.taste.enabled && cfg.taste.server_collab && cfg.taste.is_server_mode() && !cfg.taste.is_local_only() && cfg.taste.metadata_enrichment);

    let mut lib = Library::default();
    lib.liked.push(tr("Let It Happen", "Tame Impala"));
    lib.taste.set_collab_cache(
        TasteCollabResponse {
            recommendations: vec![CollabArtistRec {
                artist: "Pond".into(),
                score: 0.9,
                because_of: vec!["Tame Impala".into()],
                genres: vec!["Psychedelic".into()],
                collaborative: true,
            }],
            contributors: 12,
            model_ready: true,
        },
        1000,
    );

    let server_mode = build_profile(&lib, &TasteConfig::default(), true, 1000, 20);
    assert_eq!(server_mode.mode, "server");
    assert_eq!(server_mode.collab_recs.len(), 1);
    assert!(!server_mode.top_genres.is_empty());

    let local_opt_out = build_profile(
        &lib,
        &TasteConfig { enabled: true, server_collab: false, metadata_enrichment: true, drift_radio: false },
        true,
        1000,
        20,
    );
    assert_eq!(local_opt_out.mode, "local");
    assert!(local_opt_out.collab_recs.is_empty());

    let off = build_profile(
        &lib,
        &TasteConfig { enabled: false, server_collab: true, metadata_enrichment: true, drift_radio: false },
        true,
        1000,
        20,
    );
    assert_eq!(off.mode, "off");
    assert!(off.collab_recs.is_empty());

    // A common umbrella tag used to win on breadth alone, even for three
    // artists whose original provider tags identified the actual styles.
    let mut lib = Library::default();
    lib.taste.set_onboarding(vec!["Daft Punk".into()], vec![], vec!["Electronic".into()]);
    for (a, style) in [("alpha", "deep house"), ("beta", "deep house"), ("gamma", "dnb")] {
        lib.liked.push(tr("Song", a));
        lib.taste.artist_tags.insert(a.into(), CachedArtistTags {
            genres: vec!["Electronic".into()],
            tags: vec!["electronic".into(), style.into()],
            ..Default::default()
        });
    }
    let profile = build_profile(&lib, &TasteConfig::default(), true, 1000, 20);
    assert_eq!(profile.top_genres[0].name, "Deep House");
    assert!(!profile.top_genres.iter().any(|g| g.name == "Electronic"));
    assert!(profile.top_genres.iter().any(|g| g.name == "Drum & Bass"));
}

#[test]
fn daily_mixes_cluster_deterministically_with_no_back_to_back_artists() {
    let mut lib = Library::default();
    let now = 1_750_000_000;
    lib.taste.set_onboarding(
        vec!["Tame Impala".into(), "Daft Punk".into(), "Kendrick Lamar".into()],
        vec![
            tr("Let It Happen", "Tame Impala"),
            tr("Instant Crush", "Daft Punk"),
            tr("HUMBLE.", "Kendrick Lamar"),
        ],
        vec!["Indie".into(), "Electronic".into()],
    );
    lib.liked.push(tr("Borderline", "Tame Impala"));
    lib.liked.push(tr("Show Me How", "Men I Trust"));
    lib.liked.push(tr("One More Time", "Daft Punk"));
    lib.liked.push(tr("Delilah", "Fred again.."));
    lib.taste.record_playback_outcome(&tr("Show Me How", "Men I Trust"), 200_000, Some(200_000), false, true, 23, now);

    let candidates = vec![
        tr("New Person Same Old Mistakes", "Tame Impala"),
        tr("Lauren", "Men I Trust"),
        tr("Locket", "Crumb"),
        tr("Space Song", "Beach House"),
        tr("Around the World", "Daft Punk"),
        tr("10%", "Kaytranada"),
        tr("Never Be Like You", "Flume"),
        tr("DNA.", "Kendrick Lamar"),
        tr("EARFQUAKE", "Tyler, The Creator"),
    ];

    let taste = Taste::from_library_context(&lib, now, 23, false);
    let mixes_a = build_daily_mixes(&lib, &taste, &candidates, "2026-11-22", 23, false);
    let mixes_b = build_daily_mixes(&lib, &taste, &candidates, "2026-11-22", 23, false);
    assert_eq!(mixes_a, mixes_b);
    assert!(mixes_a.iter().any(|m| m.kind == "genre"));
    assert!(mixes_a.iter().any(|m| m.kind == "time" && m.title == "Late Night Mix"));
    assert!(mixes_a.iter().any(|m| m.kind == "discovery"));
    for mix in &mixes_a {
        for w in mix.tracks.windows(2) {
            assert_ne!(
                normalize_artist(&primary_artist(&w[0].artist)),
                normalize_artist(&primary_artist(&w[1].artist)),
                "mix {} repeated artist back-to-back",
                mix.id
            );
        }
    }

    // Broad Electronic/Pop/Alternative artists must never leak into a Dance mix,
    // and a single Dance artist must not spawn a phantom Dance mix.
    let mut mixed = Library::default();
    let mut tag = |artist: &str, genres: &[&str]| {
        mixed.taste.artist_tags.insert(
            normalize_artist(artist),
            CachedArtistTags {
                artist: artist.into(),
                genres: genres.iter().map(|s| (*s).to_string()).collect(),
                ..Default::default()
            },
        );
    };
    tag("DJ UNIVXRSEL", &["Dance"]);
    tag("Aloboi", &["Electronic"]);
    tag("Kryd", &["Electronic", "Alternative"]);
    tag("Kali Uchis", &["Pop", "Latin", "R&B"]);
    tag("BoyWithUke", &["Pop", "Alternative", "Rock"]);
    tag("The Living Tombstone", &["Alternative", "Soundtrack", "Electronic", "Rock"]);
    for (t, a) in [
        ("THE GREATEST", "DJ UNIVXRSEL"),
        ("Want To Love", "Aloboi"),
        ("Give Me More", "Aloboi"),
        ("Dark Horse", "Kryd"),
        ("fue mejor", "Kali Uchis"),
        ("telepatia", "Kali Uchis"),
        ("Migraine", "BoyWithUke"),
        ("Sick of U", "BoyWithUke"),
        ("Five Nights at Freddy's", "The Living Tombstone"),
        ("Discord", "The Living Tombstone"),
    ] {
        mixed.liked.push(tr(t, a));
    }
    let mtaste = Taste::from_library_context(&mixed, now, 14, false);
    let mmixes = build_daily_mixes(&mixed, &mtaste, &[], "2026-12-20", 14, false);
    for m in mmixes.iter().filter(|m| m.kind == "genre" && m.tags.iter().any(|g| g == "Dance")) {
        panic!("phantom Dance mix generated with non-Dance tracks: {:?}", m.tracks.iter().map(|t| &t.artist).collect::<Vec<_>>());
    }
}

#[test]
fn weekly_mix_stays_the_same_all_week_and_search_finds_mixes() {
    let mut lib = Library::default();
    for (t, a) in [
        ("Borderline", "Tame Impala"),
        ("Show Me How", "Men I Trust"),
        ("One More Time", "Daft Punk"),
        ("Delilah", "Fred again.."),
        ("HUMBLE.", "Kendrick Lamar"),
        ("Feels Like We Only Go Backwards", "Tame Impala"),
    ] {
        lib.liked.push(tr(t, a));
    }
    let cand = vec![tr("Get Lucky", "Daft Punk"), tr("Tadow", "Masego"), tr("Redbone", "Childish Gambino")];
    let taste = Taste::from_library(&lib);
    let a = build_weekly_mix(&lib, &taste, &cand, "2026-W48", false).expect("weekly mix");
    let b = build_weekly_mix(&lib, &taste, &cand, "2026-W48", false).expect("weekly mix");
    assert_eq!(a.kind, "weekly");
    assert_eq!(a.tracks, b.tracks);
    assert!(a.tracks.iter().any(|t| t.title == "Get Lucky" || t.title == "Tadow" || t.title == "Redbone"));

    let mix = |id: &str, title: &str, tags: &[&str]| DailyMix {
        id: id.into(),
        kind: "genre".into(),
        title: title.into(),
        subtitle: String::new(),
        tags: tags.iter().map(|s| s.to_string()).collect(),
        accent_hue: 0,
        tracks: vec![],
    };
    let mixes = vec![
        mix("a", "Daily Mix 1", &["Hip-Hop"]),
        mix("b", "Morning Mix", &["Warm"]),
        a,
    ];
    for q in ["Today\u{2019}s Mix", "Mix today", "todey mxi blabla", "tagesmxi", "für dich"] {
        assert_eq!(mixes_for_query(&mixes, q, None).len(), 3, "{q}");
    }
    assert_eq!(mixes_for_query(&mixes, "mornig mxi", None)[0].id, "b");
    for q in ["Weekly Mix", "weekly", "Wochenmix", "Mix der Woche", "weekyl mix"] {
        let found = mixes_for_query(&mixes, q, None);
        assert_eq!(found.len(), 1, "{q}");
        assert_eq!(found[0].kind, "weekly", "{q}");
    }
    let rap = MixTheme::from_query("rap");
    let ids: Vec<String> = mixes_for_query(&mixes, "rap", rap.as_ref()).into_iter().map(|m| m.id).collect();
    assert_eq!(ids, vec!["a".to_string()]);
    assert!(mixes_for_query(&mixes, "metallica", None).is_empty());
}

#[test]
fn theme_mix_keeps_only_songs_of_the_theme() {
    let mut lib = Library::default();
    lib.liked.push(tr("DNA.", "Kendrick Lamar"));
    lib.liked.push(tr("HUMBLE.", "Kendrick Lamar"));
    lib.liked.push(tr("SICKO MODE", "Travis Scott"));
    lib.liked.push(tr("Enter Sandman", "Metallica"));
    let candidates = vec![
        tr("EARFQUAKE", "Tyler, The Creator"),
        tr("See You Again", "Tyler, The Creator"),
        tr("Aruarian Dance", "Nujabes"),
        tr("Feel Good Inc.", "Gorillaz"),
        tr("One", "Metallica"),
        tr("goosebumps", "Travis Scott"),
    ];
    let taste = Taste::from_library(&lib);
    let theme = MixTheme::from_query("hip hop").unwrap();
    let a = build_theme_mix(&lib, &taste, &candidates, &[], &[], &theme, "2026-11-29", 14, false).expect("mix");
    let b = build_theme_mix(&lib, &taste, &candidates, &[], &[], &theme, "2026-11-29", 14, false).expect("mix");
    assert_eq!(a, b);
    assert_eq!(a.kind, "theme");
    assert_eq!(a.title, "Hip-Hop Mix");
    assert!(a.tracks.len() >= 5);
    assert!(a.tracks.iter().all(|t| t.artist != "Metallica"));
    assert!(a.tracks.iter().any(|t| t.title == "DNA."));

    let rock = MixTheme::from_query("rock").unwrap();
    let trusted = vec![tr("Money Trees", "Kendrick Lamar"), tr("Master of Puppets", "Metallica")];
    let r = build_theme_mix(&lib, &taste, &[], &trusted, &[], &rock, "2026-11-29", 14, false);
    assert!(r.map_or(true, |m| m.tracks.iter().all(|t| t.artist != "Kendrick Lamar")));

    let mut server_mix = a.clone();
    server_mix.tracks.push(tr("Fade to Black", "Metallica"));
    keep_theme_fits(&taste, &mut server_mix, &theme);
    assert!(server_mix.tracks.iter().all(|t| t.artist != "Metallica"));
}
