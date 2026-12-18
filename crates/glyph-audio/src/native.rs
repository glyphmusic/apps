//! Native backend pieces: HTTP -> symphonia decode thread -> bounded chunk
//! channel -> [`TrackSource`] (a rodio `Source`) played by a rodio `Player`.
//!
//! One decode thread per track. It opens the stream, probes the format,
//! decodes the first buffer (to learn the real rate/channel count), reports
//! [`Opened`] to the engine and then keeps decoding until the bounded channel
//! (backpressure = read-ahead of a few seconds) or the track ends. Seeking is
//! done by the decode thread (`FormatReader::seek`), stale chunks are dropped
//! via a generation counter.

use crate::http::AudioSource;
use crate::Cmd;
use flume::{Receiver, Sender, TrySendError};
use rodio::{ChannelCount, SampleRate, Source};
use std::io::{Read, Seek, SeekFrom};
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

/// Chunks (one per codec packet) buffered between decoder and audio thread.
// ~12 seconds of AAC packets, insulating playback from brief CPU/network stalls.
const CHUNK_CAP: usize = 512;
const TAIL_CHUNK_CAP: usize = 2048;
#[cfg(test)]
pub(crate) static TEST_UNDERRUNS: AtomicU64 = AtomicU64::new(0);
/// Mono samples collected per tap flush.
const TAP_FLUSH: usize = 512;
/// Mono samples kept for the FFT.
pub const TAP_KEEP: usize = 4096;

pub struct Chunk {
    pub gen: u64,
    /// Frame index (in the track) of the first frame of `samples`.
    pub start_frame: u64,
    pub samples: Vec<f32>,
}

fn sample_reaper() -> &'static Sender<Vec<f32>> {
    static REAPER: std::sync::OnceLock<Sender<Vec<f32>>> = std::sync::OnceLock::new();
    REAPER.get_or_init(|| {
        let (tx, rx) = flume::unbounded::<Vec<f32>>();
        std::thread::Builder::new()
            .name("glyph-audio-reaper".into())
            .spawn(move || while let Ok(b) = rx.recv() { drop(b); })
            .expect("start audio buffer reaper");
        tx
    })
}

/// The container and size of an opened source.
#[derive(Debug, Clone, Copy)]
pub struct SourceInfo {
    pub container: Option<&'static str>,
    pub bytes: Option<u64>,
    pub delivery: crate::http::Delivery,
}

/// A song's file as it arrives, before any processing (stats for nerds).
#[derive(Debug, Clone, Copy)]
pub struct MediaInfo {
    pub source: SourceInfo,
    /// symphonia's short codec name: `aac`, `mp3`, `flac`, `pcm_s16le`, ...
    pub codec: Option<&'static str>,
    pub bits: Option<u32>,
    pub channels: Option<usize>,
}

/// Control block shared between engine and decode thread.
pub struct DecodeCtl {
    /// What the file is, known once its header was read.
    pub media: std::sync::OnceLock<MediaInfo>,
    /// Song position (frames) decoded so far: ahead of playback by the buffer.
    pub decoded_frames: AtomicU64,
    pub stop: Arc<AtomicBool>,
    pub gen: AtomicU64,
    pub seek: Mutex<Option<f64>>,
    /// Set on decoder exit. False means a DecodeError command follows.
    pub completed_ok: std::sync::OnceLock<bool>,
    pub scan_tail: AtomicBool,
    /// Only published at clean EOF, so a pause before a reprise never counts.
    pub audible_end: std::sync::OnceLock<(u64, Duration)>,
    /// Set by the audio thread (lock-free) when buffered chunks drop to half
    /// capacity; consumed by the engine thread to wake the decode condvar.
    pub need_fill: AtomicBool,
    /// True while playback is paused (or this track is a preloaded next track):
    /// the decode thread parks cleanly on `wake_cv` once the buffer is full.
    pub paused: AtomicBool,
    wake_mu: Mutex<()>,
    wake_cv: Condvar,
    /// Recycled sample buffers returned from the real-time audio callback so
    /// heap deallocation and per-packet allocation are avoided during playback.
    recycle_tx: Sender<Vec<f32>>,
    recycle_rx: Receiver<Vec<f32>>,
}

impl Default for DecodeCtl {
    fn default() -> Self {
        // Initialize on the engine thread, never lazily inside the audio callback.
        sample_reaper();
        let (recycle_tx, recycle_rx) = flume::bounded(CHUNK_CAP * 2);
        Self {
            media: std::sync::OnceLock::new(),
            decoded_frames: AtomicU64::new(0),
            stop: Arc::new(AtomicBool::new(false)),
            gen: AtomicU64::new(0),
            seek: Mutex::new(None),
            completed_ok: std::sync::OnceLock::new(),
            scan_tail: AtomicBool::new(false),
            audible_end: std::sync::OnceLock::new(),
            need_fill: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            wake_mu: Mutex::new(()),
            wake_cv: Condvar::new(),
            recycle_tx,
            recycle_rx,
        }
    }
}

impl DecodeCtl {
    pub fn notify(&self) {
        let _g = self.wake_mu.lock().unwrap_or_else(|e| e.into_inner());
        self.wake_cv.notify_all();
    }

    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.notify();
    }

    pub fn set_paused(&self, paused: bool) {
        if self.paused.swap(paused, Ordering::AcqRel) && !paused {
            self.notify();
        }
    }

    pub fn request_seek(&self, secs: f64) {
        // Bump generation first so chunks decoded before the seek are dropped.
        self.gen.fetch_add(1, Ordering::SeqCst);
        *self.seek.lock().unwrap() = Some(secs);
        self.notify();
    }

    /// Returns a buffer from the real-time audio thread without freeing it there.
    pub fn recycle(&self, mut buf: Vec<f32>) {
        if buf.capacity() == 0 {
            return;
        }
        buf.clear();
        if let Err(TrySendError::Full(buf) | TrySendError::Disconnected(buf)) = self.recycle_tx.try_send(buf) {
            let _ = sample_reaper().try_send(buf);
        }
    }

    /// Takes a recycled buffer for the next decoded packet, if available.
    pub fn take_recycled(&self) -> Vec<f32> {
        self.recycle_rx.try_recv().unwrap_or_default()
    }
}

/// Playback progress, written by the audio thread, read by the engine.
#[derive(Default)]
pub struct TrackShared {
    pub pos_frames: AtomicU64,
    /// Generation of the last audible position; older positions cannot undo a seek.
    pub playback_gen: AtomicU64,
    pub started: AtomicBool,
    /// The callback is supplying silence because decoded audio ran out.
    pub buffering: AtomicBool,
    pub finished: AtomicBool,
    /// Decoder starvation events; consumed and logged by the engine, never the callback.
    pub underruns: AtomicU64,
    /// All starvation events of this song (the engine adds up `underruns`).
    pub stalls: AtomicU64,
    /// Goes up while the output pulls samples (silence included): the
    /// engine sees from it that the output still runs.
    pub beat: AtomicU64,
    pub loudness: crate::loudness::TrackLoudness,
}

/// Rolling mono tap for the FFT (only populated while a consumer reads `spectrum()`).
pub struct Tap {
    pub active: AtomicBool,
    pub samples: Mutex<Vec<f32>>,
}

impl Default for Tap {
    fn default() -> Self {
        // The real-time callback must not allocate when publishing FFT samples.
        Self {
            active: AtomicBool::new(false),
            samples: Mutex::new(Vec::with_capacity(TAP_KEEP * 2)),
        }
    }
}

pub struct Opened {
    pub rx: Receiver<Chunk>,
    pub rate: SampleRate,
    pub channels: ChannelCount,
    /// symphonia channel bits (speaker positions); 0 = unknown.
    pub layout: u32,
    pub duration: Option<Duration>,
    pub ctl: Arc<DecodeCtl>,
}

/// Byte length of a leading ID3v2 header (magic + version + flags + size).
const ID3V2_HEADER: u64 = 10;

/// Offset of a *degenerate* ID3v2 header, or `None`.
///
/// Deezer's official 30 s previews (and a few other encoders) open with an
/// ID3v2.4 header whose declared tag size is 0. symphonia's ID3v2 reader
/// treats that empty tag as broken and aborts the whole probe with
/// "out of bounds" before it ever reaches the MPEG frames, so nothing plays.
/// The announced tag carries no frames, so it is safe to step over it.
///
/// A real ID3v2 tag (size > 0) is returned as `None` and read normally.
///
/// Leaves the stream where the probe has to start: after the empty tag, or
/// back at 0. MPEG survives a wrong start (frame sync), MP4 does not: its
/// `ftyp` box sits at byte 4 and the probe ends with "end of stream".
fn degenerate_id3v2_offset(src: &mut AudioSource) -> Option<u64> {
    if !src.is_seekable() {
        return None;
    }
    let off = read_degenerate_id3v2(src);
    src.seek(SeekFrom::Start(off.unwrap_or(0))).ok()?;
    off
}

fn read_degenerate_id3v2(src: &mut AudioSource) -> Option<u64> {
    src.seek(SeekFrom::Start(0)).ok()?;
    let mut h = [0u8; ID3V2_HEADER as usize];
    src.read_exact(&mut h).ok()?;
    if &h[0..3] != b"ID3" {
        return None;
    }
    // Size is synchsafe: 7 bits per byte, high bit always zero.
    let size = u32::from(h[6] & 0x7f) << 21
        | u32::from(h[7] & 0x7f) << 14
        | u32::from(h[8] & 0x7f) << 7
        | u32::from(h[9] & 0x7f);
    (size == 0).then_some(ID3V2_HEADER)
}

/// Decide a symphonia probe hint from mime/url.
pub fn hint_for(url: &str, mime: Option<&str>) -> Hint {
    let mut hint = Hint::new();
    if let Some(m) = mime {
        hint.mime_type(m);
    }
    let path = url.split(['?', '#']).next().unwrap_or(url);
    if let Some(ext) = path.rsplit('.').next() {
        if ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
            hint.with_extension(&ext.to_ascii_lowercase());
        }
    }
    hint
}

/// Spawn the open+decode thread. Result is delivered as `Cmd::Opened` /
/// `Cmd::DecodeError` to the engine. Returns the control block so the engine
/// can cancel an in-flight open immediately if the track is superseded.
pub fn spawn_decoder(
    id: u64, url: String, mime: Option<String>, engine: Sender<Cmd>,
    start: Duration, youtube_duration: Option<Duration>,
) -> Arc<DecodeCtl> {
    let ctl = Arc::new(DecodeCtl::default());
    // Install a reconnect seek before the decoder can fill its queue or
    // reach EOF. Waiting for Opened races a short or fully cached stream.
    if !start.is_zero() {
        *ctl.seek.lock().unwrap() = Some(start.as_secs_f64());
    }
    let ctl2 = ctl.clone();
    let tx = engine.clone();
    let spawned = std::thread::Builder::new().name(format!("glyph-decode-{id}")).spawn(move || {
        let res = decode_thread(id, &url, mime.as_deref(), &engine, ctl2.clone(), youtube_duration);
        let _ = ctl2.completed_ok.set(res.is_ok());
        if let Err(msg) = res {
            if !ctl2.stop.load(Ordering::SeqCst) {
                let _ = engine.send(Cmd::DecodeError { id, message: msg });
            }
        }
    });
    if let Err(e) = spawned {
        let _ = ctl.completed_ok.set(false);
        let _ = tx.send(Cmd::DecodeError { id, message: format!("stream error: cannot start decoder: {e}") });
    }
    ctl
}

/// Keeps HTTP Range seeks available after incremental MP4 initialization.
struct ProbeSource {
    inner: AudioSource,
    incremental_probe: Arc<AtomicBool>,
}

impl Read for ProbeSource {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> { self.inner.read(bytes) }
}
impl Seek for ProbeSource {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> { self.inner.seek(to) }
}
impl MediaSource for ProbeSource {
    fn is_seekable(&self) -> bool {
        !self.incremental_probe.load(Ordering::Relaxed) && self.inner.is_seekable()
    }
    fn byte_len(&self) -> Option<u64> { self.inner.byte_len() }
}

/// A moov before media data makes this MP4 streamable. Inspect only the
/// already-buffered prefix; non-fast-start files retain the normal probe.
fn streamable_http_mp4(src: &mut AudioSource) -> bool {
    if !matches!(src, AudioSource::Http(_)) || !src.is_seekable() { return false; }
    let Ok(original) = src.stream_position() else { return false; };
    let inspect = |src: &mut AudioSource| -> std::io::Result<bool> {
        let mut offset = 0u64;
        let mut ftyp = false;
        while offset + 8 <= 64 * 1024 {
            src.seek(SeekFrom::Start(offset))?;
            let mut header = [0u8; 8];
            src.read_exact(&mut header)?;
            let size = u32::from_be_bytes(header[..4].try_into().unwrap()) as u64;
            if size < 8 { return Ok(false); }
            match &header[4..] {
                b"ftyp" => ftyp = true,
                b"moov" => return Ok(ftyp),
                b"mdat" | b"moof" => return Ok(false),
                _ => {},
            }
            offset += size;
        }
        Ok(false)
    };
    let result = inspect(src).unwrap_or(false);
    let _ = src.seek(SeekFrom::Start(original));
    result
}

/// Opens `url` and probes its container.
pub(crate) fn open_format(url: &str, mime: Option<&str>) -> Result<Box<dyn FormatReader>, String> {
    open_format_cancellable(url, mime, None)
}

pub(crate) fn open_format_cancellable(
    url: &str,
    mime: Option<&str>,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<Box<dyn FormatReader>, String> {
    open_source(url, mime, cancel).map(|(format, _)| format)
}

/// The container by its first bytes. Reads only the already loaded start and
/// leaves the position as it was.
fn container_of(src: &mut AudioSource) -> Option<&'static str> {
    if !src.is_seekable() {
        return None;
    }
    let original = src.stream_position().ok()?;
    let mut h = [0u8; 12];
    let read = src.seek(SeekFrom::Start(0)).and_then(|_| src.read_exact(&mut h));
    let _ = src.seek(SeekFrom::Start(original));
    read.ok()?;
    match h {
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some("MP4"),
        [b'f', b'L', b'a', b'C', ..] => Some("FLAC"),
        [b'O', b'g', b'g', b'S', ..] => Some("Ogg"),
        [b'R', b'I', b'F', b'F', ..] => Some("WAV"),
        [0x1a, 0x45, 0xdf, 0xa3, ..] => Some("Matroska / WebM"),
        // ADTS has layer bits 00, which MPEG audio never uses.
        [0xff, b, ..] if b & 0xf6 == 0xf0 => Some("ADTS"),
        [0xff, b, ..] if b & 0xe0 == 0xe0 => Some("MPEG"),
        _ => None,
    }
}

fn open_source(
    url: &str,
    mime: Option<&str>,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<(Box<dyn FormatReader>, SourceInfo), String> {
    let mut src = AudioSource::open_cancellable(url, cancel).map_err(|e| format!("cannot open stream: {e}"))?;
    // Step over an empty ID3v2 tag (Deezer previews) that symphonia cannot parse.
    if let Some(off) = degenerate_id3v2_offset(&mut src) {
        tracing::debug!("skipping degenerate ID3v2 header ({off} bytes)");
    }
    let info = SourceInfo { container: container_of(&mut src), bytes: src.byte_len(), delivery: src.delivery(url) };
    // Symphonia scans every atom in seekable MP4s during try_new, even when
    // moov and the first segment index are at the front. Use its streaming
    // initialization for these network files, then restore real Range seeks.
    let incremental_probe = Arc::new(AtomicBool::new(streamable_http_mp4(&mut src)));
    let mss = MediaSourceStream::new(Box::new(ProbeSource { inner: src, incremental_probe: incremental_probe.clone() }), Default::default());
    let probed = symphonia::default::get_probe()
        .format(
            &hint_for(url, mime),
            mss,
            &FormatOptions { enable_gapless: true, ..Default::default() },
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("unsupported audio format: {e}"))?;
    incremental_probe.store(false, Ordering::Relaxed);
    Ok((probed.format, info))
}

/// Probes the container header of a local audio file for its duration (fast, no decode).
pub fn probe_file_duration(path: &std::path::Path) -> Option<Duration> {
    let url = path.to_str()?;
    let format = open_format(url, None).ok()?;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?;
    match (track.codec_params.n_frames, track.codec_params.time_base) {
        (Some(n), Some(tb)) if n > 0 => {
            let t = tb.calc_time(n);
            let secs = t.seconds as f64 + t.frac;
            (secs.is_finite() && secs > 0.0).then(|| Duration::from_secs_f64(secs))
        }
        _ => None,
    }
}

fn decode_thread(
    id: u64,
    url: &str,
    mime: Option<&str>,
    engine: &Sender<Cmd>,
    ctl: Arc<DecodeCtl>,
    youtube_duration: Option<Duration>,
) -> Result<(), String> {
    let (mut format, source) = open_source(url, mime, Some(ctl.stop.clone()))?;
    let started = std::time::Instant::now();
    tracing::info!(track_id = id, local = !url.starts_with("http"), "playback: decoder format opened");
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or("no audio track")?
        .clone();
    let _ = ctl.media.set(MediaInfo {
        source,
        codec: symphonia::default::get_codecs().get_codec(track.codec_params.codec).map(|c| c.short_name),
        bits: track.codec_params.bits_per_sample,
        channels: track.codec_params.channels.map(|c| c.count()),
    });
    let track_id = track.id;
    let time_base = track.codec_params.time_base;
    let duration = match (track.codec_params.n_frames, time_base) {
        // Fragmented MP4 starts with an empty sample table (duration zero).
        // Treat that as unknown so the engine retains the track metadata.
        (Some(n), Some(tb)) if n > 0 => {
            let t = tb.calc_time(n);
            Some(Duration::from_secs_f64(t.seconds as f64 + t.frac))
        }
        _ => None,
    };
    if url.starts_with("http") && duration.is_some_and(|d| d > crate::http::MAX_CACHED_LENGTH) {
        crate::http::skip_cache(url);
    }
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("unsupported codec: {e}"))?;

    let (tx, rx) = flume::bounded::<Chunk>(TAIL_CHUNK_CAP);
    let mut last_sound = None;
    let mut rx = Some(rx);
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut announced = false;
    let mut frames_sent: u64 = 0;
    let mut discard_until = 0;
    let mut gen = ctl.gen.load(Ordering::SeqCst);
    let mut rate_hz: u32 = track.codec_params.sample_rate.unwrap_or(44_100);

    loop {
        if ctl.stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        // Seek request?
        let pending = ctl.seek.lock().unwrap().take();
        if let Some(secs) = pending {
            last_sound = None;
            gen = ctl.gen.load(Ordering::SeqCst);
            discard_until = (secs * rate_hz as f64) as u64;
            match format.seek(
                SeekMode::Accurate,
                SeekTo::Time { time: Time::from(secs.max(0.0)), track_id: Some(track_id) },
            ) {
                Ok(seeked) => {
                    decoder.reset();
                    frames_sent = match time_base {
                        Some(tb) => {
                            let t = tb.calc_time(seeked.actual_ts);
                            ((t.seconds as f64 + t.frac) * rate_hz as f64) as u64
                        }
                        None => (secs * rate_hz as f64) as u64,
                    };
                }
                // A failed range read while locating an MP4 fragment can
                // leave the demuxer at EOF. Preserve the actual HTTP error.
                Err(SymError::IoError(e)) if e.kind() != std::io::ErrorKind::Unsupported => {
                    return Err(format!("stream error: {e}"));
                }
                // Sequential streams cannot seek. Decode through the missing
                // prefix on reconnect without replaying it on the output.
                Err(e) => tracing::warn!("seek failed, decoding forward if needed: {e}"),
            }
        }

        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                // Before Opened, a clean return would leave a pending track
                // in Loading forever, with no samples and no error event.
                if !announced {
                    if !url.starts_with("http") {
                        return Err("decode error: empty audio file".into());
                    }
                    crate::http::skip_cache(url);
                    return Err("stream error: stream ended before first audio packet".into());
                }
                // Fragmented YouTube MP4s may have no container duration.
                // Allow extra slack for rounded video lengths, and never
                // compare a preview to the length of the full song.
                let decoded = Duration::from_secs_f64(frames_sent as f64 / rate_hz.max(1) as f64);
                let early = match duration {
                    Some(d) => d.saturating_sub(decoded) > crate::engine::RECOVER_MIN_LEFT,
                    None => youtube_duration.is_some_and(|d| d.saturating_sub(decoded) > Duration::from_secs(8)),
                };
                if url.starts_with("http") && early {
                    crate::http::skip_cache(url);
                    return Err(format!("stream error: unexpected end of audio at {decoded:?}"));
                }
                if let Some(end) = last_sound {
                    if decoded.saturating_sub(end) >= Duration::from_secs(2) {
                        let _ = ctl.audible_end.set((gen, end));
                    }
                }
                return Ok(());
            }
            Err(SymError::ResetRequired) => return Err("stream error: decoder reset required".into()),
            Err(e) => {
                return if announced { Err(format!("stream error: {e}")) } else { Err(format!("read error: {e}")) };
            }
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymError::DecodeError(e)) => {
                tracing::debug!("decode error (skipped): {e}");
                continue;
            }
            Err(SymError::IoError(_)) => continue,
            Err(e) => return Err(format!("decode error: {e}")),
        };
        let spec = *decoded.spec();
        if decoded.frames() == 0 {
            continue;
        }
        let sb = sample_buf
            .get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        if sb.capacity() < decoded.frames() * spec.channels.count() {
            *sb = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        }
        sb.copy_interleaved_ref(decoded);
        rate_hz = spec.rate;
        let ch = spec.channels.count().max(1);
        let start_frame = frames_sent.max(discard_until);
        let skip = start_frame - frames_sent;
        frames_sent += (sb.samples().len() / ch) as u64;
        ctl.decoded_frames.store(frames_sent, Ordering::Relaxed);
        if frames_sent <= start_frame {
            continue;
        }
        let mut samples = ctl.take_recycled();
        samples.extend_from_slice(&sb.samples()[skip as usize * ch..]);
        // Find the last frame above -50 dBFS in any channel before volume,
        // EQ or fades. Searching backwards usually needs only a few samples.
        if let Some(i) = samples.iter().rposition(|s| s.abs() > 0.0031623) {
            let end = start_frame + (i / ch) as u64 + 1;
            last_sound = Some(Duration::from_secs_f64(end as f64 / rate_hz.max(1) as f64));
        }
        let chunk = Chunk { gen, start_frame, samples };

        if !announced {
            tracing::info!(track_id = id, elapsed_ms = started.elapsed().as_millis() as u64, "playback: first audio packet decoded");
            announced = true;
            let _ = tx.send(chunk);
            let opened = Opened {
                rx: rx.take().expect("announced once"),
                rate: NonZeroU32::new(spec.rate.max(1)).unwrap(),
                channels: NonZeroU16::new(ch as u16).unwrap(),
                layout: spec.channels.bits(),
                duration,
                ctl: ctl.clone(),
            };
            if engine.send(Cmd::Opened { id, opened }).is_err() {
                return Ok(());
            }
            continue;
        }
        // Backpressure: batch-wait until half the buffer (~6 s) has drained or
        // stop/seek wakes us, instead of polling every 15 ms (67 wakeups/sec).
        let mut chunk = Some(chunk);
        while let Some(c) = chunk.take() {
            if ctl.stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            if ctl.seek.lock().unwrap().is_some() {
                break; // drop it, seek handled at the top of the loop
            }
            // Only extend read-ahead near a crossfade. Budget about 16 MiB
            // for ordinary stereo packets, retaining the normal minimum.
            let limit = if ctl.scan_tail.load(Ordering::Relaxed) {
                (4 * 1024 * 1024 / c.samples.len()).clamp(CHUNK_CAP, TAIL_CHUNK_CAP)
            } else {
                CHUNK_CAP
            };
            let sent = if tx.len() >= limit && !tx.is_disconnected() {
                Err(TrySendError::Full(c))
            } else {
                tx.try_send(c)
            };
            match sent {
                Ok(()) => {}
                Err(TrySendError::Full(c)) => {
                    chunk = Some(c);
                    let mut g = ctl.wake_mu.lock().unwrap_or_else(|e| e.into_inner());
                    while !ctl.stop.load(Ordering::SeqCst)
                        && ctl.seek.lock().unwrap().is_none()
                        && !tx.is_disconnected()
                        && tx.len() > CHUNK_CAP / 2
                    {
                        if ctl.paused.load(Ordering::Acquire) {
                            g = ctl.wake_cv.wait(g).unwrap_or_else(|e| e.into_inner());
                        } else {
                            let (guard, timeout) = ctl
                                .wake_cv
                                .wait_timeout(g, Duration::from_secs(1))
                                .unwrap_or_else(|e| e.into_inner());
                            g = guard;
                            if timeout.timed_out() && !tx.is_full() {
                                break;
                            }
                        }
                    }
                }
                Err(TrySendError::Disconnected(_)) => return Ok(()),
            }
        }
    }
}

/// Core decode/EQ/spatial stage separated from outer resampler/FX so
/// `TrackSource::next` borrows disjoint fields with zero per-frame struct moves.
struct CoreSource {
    rx: Receiver<Chunk>,
    cur: Vec<f32>,
    idx: usize,
    base_frame: u64,
    gen: u64,
    channels: ChannelCount,
    #[cfg_attr(not(test), allow(dead_code))]
    rate: SampleRate,
    duration: Option<Duration>,
    ctl: Arc<DecodeCtl>,
    shared: Arc<TrackShared>,
    tap: Arc<Tap>,
    tap_local: Vec<f32>,
    tap_acc: f32,
    tap_n: usize,
    counter: u32,
    silence_remaining: usize,
    starving: bool,
    level: crate::loudness::Leveller,
    eq: crate::eq::Equalizer,
    /// Mono / stereo / spatial rendering of each decoded frame.
    render: crate::spatial::Renderer,
    /// One decoded frame at the song's channel layout.
    frame_in: Vec<f32>,
}

/// rodio source fed from the decode thread. Never blocks the audio thread:
/// on underrun it emits silence; it ends once the decoder is gone and drained.
pub struct TrackSource {
    core: CoreSource,
    /// Samples handed out since the last `beat`.
    pulled: u32,
    out_channels: ChannelCount,
    /// The rendered frame being handed out.
    frame_out: Vec<f32>,
    out_idx: usize,
    /// To the output device's rate (None: same rate, or not known).
    resample: Option<crate::resample::Resampler>,
    /// Live speed, pitch and reverb effects at the output device rate.
    fx: Option<crate::fx::Processor>,
    out_rate: SampleRate,
}

impl TrackSource {
    pub fn new(opened: Opened, shared: Arc<TrackShared>, tap: Arc<Tap>) -> Self {
        let level = crate::loudness::Leveller::new(opened.rate.get(), opened.channels.get());
        let eq = crate::eq::Equalizer::new(opened.rate.get(), opened.channels.get());
        let render = crate::spatial::Renderer::new(opened.rate.get(), opened.channels.get(), opened.layout);
        let out_channels = NonZeroU16::new(render.out_channels()).unwrap_or(opened.channels);
        let out_rate = crate::resample::device_rate().and_then(NonZeroU32::new).unwrap_or(opened.rate);
        let resample = crate::resample::Resampler::new(opened.rate.get(), out_rate.get(), out_channels.get() as usize);
        let fx = Some(crate::fx::Processor::new(out_rate.get(), out_channels.get() as usize));
        Self {
            core: CoreSource {
                rx: opened.rx,
                cur: Vec::new(),
                idx: 0,
                base_frame: 0,
                gen: 0,
                channels: opened.channels,
                rate: opened.rate,
                duration: opened.duration,
                ctl: opened.ctl,
                shared,
                tap,
                tap_local: Vec::with_capacity(TAP_KEEP),
                tap_acc: 0.0,
                tap_n: 0,
                counter: 0,
                silence_remaining: 0,
                starving: false,
                level,
                eq,
                render,
                frame_in: vec![0.0; opened.channels.get() as usize],
            },
            resample,
            fx,
            out_rate,
            out_channels,
            frame_out: vec![0.0; out_channels.get() as usize],
            out_idx: usize::MAX,
            pulled: 0,
        }
    }
}

impl CoreSource {
    fn publish_pos(&self) {
        let ch = self.channels.get() as usize;
        let frame = self.base_frame + (self.idx / ch) as u64;
        self.shared.pos_frames.store(frame, Ordering::Relaxed);
        self.shared.playback_gen.store(self.gen, Ordering::Release);
    }

    fn flush_tap(&mut self) {
        if let Ok(mut g) = self.tap.samples.try_lock() {
            g.extend_from_slice(&self.tap_local);
            let len = g.len();
            if len > TAP_KEEP {
                g.drain(..len - TAP_KEEP);
            }
            self.tap_local.clear();
        } else if self.tap_local.len() >= TAP_KEEP {
            self.tap_local.clear();
        }
    }
}

impl Drop for CoreSource {
    fn drop(&mut self) {
        self.ctl.recycle(std::mem::take(&mut self.cur));
        self.ctl.recycle(std::mem::take(&mut self.tap_local));
    }
}

impl TrackSource {
    /// Renders with `r` instead (tests: plain pass-through).
    #[cfg(test)]
    fn with_renderer(mut self, r: crate::spatial::Renderer) -> Self {
        self.out_channels = NonZeroU16::new(r.out_channels()).unwrap();
        self.frame_out = vec![0.0; r.out_channels() as usize];
        self.resample = None;
        self.fx = None;
        self.out_rate = self.core.rate;
        self.core.render = r;
        self
    }
}

impl Iterator for TrackSource {
    type Item = f32;

    /// Hands out the rendered frame sample by sample; decodes, filters and
    /// renders the next frame when it is used up.
    fn next(&mut self) -> Option<f32> {
        self.pulled += 1;
        if self.pulled >= 1024 {
            self.pulled = 0;
            self.core.shared.beat.fetch_add(1, Ordering::Relaxed);
        }
        if self.out_idx < self.frame_out.len() {
            let s = self.frame_out[self.out_idx];
            self.out_idx += 1;
            return Some(s);
        }
        let core = &mut self.core;
        let out = &mut self.frame_out;
        let more = match (self.fx.as_mut(), self.resample.as_mut()) {
            (Some(fx), Some(rs)) => fx.next_frame(out, |f| rs.next_frame(f, |g| core.render_frame(g))),
            (Some(fx), None) => fx.next_frame(out, |f| core.render_frame(f)),
            (None, Some(rs)) => rs.next_frame(out, |f| core.render_frame(f)),
            (None, None) => core.render_frame(out),
        };
        if !more {
            return None;
        }
        self.out_idx = 1;
        Some(self.frame_out[0])
    }
}

impl CoreSource {
    /// Decodes, filters and renders one frame at the song's rate into `out`.
    /// `false` at the end of the song.
    fn render_frame(&mut self, out: &mut [f32]) -> bool {
        let requested = self.ctl.gen.load(Ordering::Acquire);
        if requested != self.gen {
            let old = std::mem::take(&mut self.cur);
            self.ctl.recycle(old);
            self.idx = 0;
            self.silence_remaining = 0;
            self.gen = requested;
        }
        for c in 0..self.frame_in.len() {
            match self.next_input() {
                Some(s) => self.frame_in[c] = s,
                None => return false,
            }
        }
        self.render.process(&self.frame_in, out);
        true
    }

    /// Next decoded sample of the song's own channel layout (after the
    /// equalizer and levelling).
    fn next_input(&mut self) -> Option<f32> {
        // Retry only at complete interleaved-frame boundaries. Otherwise a
        // decoder waking after an odd number of zero samples swaps L/R.
        if self.silence_remaining > 0 {
            self.silence_remaining -= 1;
            return Some(0.0);
        }
        if self.idx >= self.cur.len() {
            // Dropped (e.g. a preloaded next song that is no longer next):
            // end now instead of playing what is still buffered.
            if self.ctl.stop.load(Ordering::SeqCst) {
                self.shared.finished.store(true, Ordering::SeqCst);
                return None;
            }
            let gen = self.ctl.gen.load(Ordering::SeqCst);
            loop {
                match self.rx.try_recv() {
                    Ok(c) if c.gen < gen => {
                        self.ctl.recycle(c.samples);
                        continue;
                    }
                    Ok(c) => {
                        if c.samples.is_empty() {
                            self.ctl.recycle(c.samples);
                            continue;
                        }
                        self.starving = false;
                        self.shared.buffering.store(false, Ordering::Relaxed);
                        let old = std::mem::replace(&mut self.cur, c.samples);
                        self.ctl.recycle(old);
                        self.idx = 0;
                        self.base_frame = c.start_frame;
                        self.gen = c.gen;
                        self.shared.started.store(true, Ordering::Relaxed);
                        if self.rx.len() <= CHUNK_CAP / 2 {
                            self.ctl.need_fill.store(true, Ordering::Release);
                        }
                        self.publish_pos();
                        break;
                    }
                    Err(flume::TryRecvError::Empty) => {
                        self.ctl.need_fill.store(true, Ordering::Release);
                        if !self.starving {
                            self.shared.underruns.fetch_add(1, Ordering::Relaxed);
                            #[cfg(test)]
                            TEST_UNDERRUNS.fetch_add(1, Ordering::Relaxed);
                            self.starving = true;
                            self.shared.buffering.store(true, Ordering::Relaxed);
                        }
                        self.silence_remaining = self.channels.get() as usize - 1;
                        return Some(0.0);
                    },
                    Err(flume::TryRecvError::Disconnected) => {
                        self.shared.finished.store(true, Ordering::SeqCst);
                        return None;
                    }
                }
            }
        }
        let ch = self.channels.get() as usize;
        let s = self.cur[self.idx];
        self.idx += 1;
        // mono tap (only when a consumer is actively reading spectrum())
        if self.tap.active.load(Ordering::Relaxed) {
            self.tap_acc += s;
            self.tap_n += 1;
            if self.tap_n == ch {
                self.tap_local.push(self.tap_acc / ch as f32);
                self.tap_acc = 0.0;
                self.tap_n = 0;
                if self.tap_local.len() >= TAP_FLUSH {
                    self.flush_tap();
                }
            }
        } else if !self.tap_local.is_empty() || self.tap_n != 0 {
            self.tap_local.clear();
            self.tap_acc = 0.0;
            self.tap_n = 0;
        }
        self.counter = self.counter.wrapping_add(1);
        if self.counter % 1024 == 0 {
            self.publish_pos();
        }
        // The song's one gain first (measured on the decoded sample, so the
        // equalizer never changes it), then the equalizer (it spends the room
        // the gain left on its boosts), then the limiter that only catches
        // peaks.
        let s = self.level.gain(s, &self.shared.loudness);
        self.eq.set_room(self.level.room_db());
        let s = self.eq.process(s);
        Some(self.level.limit(s))
    }
}

/// Decodes `url` as fast as it goes and measures its loudness (at most
/// `max_secs` of it). Stops with `Ok(None)` once `keep` says the song is no
/// longer wanted.
pub(crate) fn measure(
    url: &str,
    mime: Option<&str>,
    max_secs: f64,
    keep: &dyn Fn() -> bool,
) -> Result<Option<crate::loudness::Analysis>, String> {
    let mut format = open_format(url, mime)?;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or("no audio track")?
        .clone();
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("unsupported codec: {e}"))?;
    let mut meter: Option<(crate::loudness::Meter, u64)> = None;
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut frames = 0u64;
    let mut packets = 0u32;
    loop {
        packets = packets.wrapping_add(1);
        if packets % 64 == 1 && !keep() {
            return Ok(None);
        }
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) => break,
            Err(e) => return Err(format!("read: {e}")),
        };
        if packet.track_id() != track.id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymError::DecodeError(_) | SymError::IoError(_)) => continue,
            Err(e) => return Err(format!("decode: {e}")),
        };
        let spec = *decoded.spec();
        let ch = spec.channels.count().max(1);
        let sb = sample_buf.get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        if sb.capacity() < decoded.frames() * ch {
            *sb = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        }
        sb.copy_interleaved_ref(decoded);
        let (m, limit) = meter.get_or_insert_with(|| {
            (crate::loudness::Meter::new(spec.rate, ch as u16), (max_secs * spec.rate.max(1) as f64) as u64)
        });
        for s in sb.samples() {
            m.push(*s);
        }
        frames += (sb.samples().len() / ch) as u64;
        if frames >= *limit {
            break;
        }
    }
    Ok(meter.and_then(|(m, _)| m.result()))
}

impl Source for TrackSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.out_channels
    }
    fn sample_rate(&self) -> SampleRate {
        self.out_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.core.duration
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decodes a whole local file the way `decode_thread` opens it:
    /// `GLYPH_TEST_AUDIO=<file> cargo test -p glyph-audio decodes_file -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn decodes_file_to_the_end() {
        let path = std::env::var("GLYPH_TEST_AUDIO").expect("GLYPH_TEST_AUDIO");
        let mut format = open_format(&path, Some("audio/mp4")).unwrap();
        let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).unwrap().clone();
        let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).unwrap();
        let rate = track.codec_params.sample_rate.unwrap() as f64;
        let mut frames = 0u64;
        while let Ok(packet) = format.next_packet() {
            if packet.track_id() == track.id {
                frames += decoder.decode(&packet).unwrap().frames() as u64;
            }
        }
        println!("decoded {:.1} s at {rate} Hz", frames as f64 / rate);
        assert!(frames as f64 / rate > 60.0);
    }

    #[test]
    fn measures_the_loudness_of_a_whole_file() {
        // 4 s of a 1 kHz tone at half scale in both channels (16-bit WAV),
        // with a loud bass hit in the middle: one number for the whole song.
        let rate = 48_000u32;
        let mut pcm: Vec<u8> = Vec::new();
        for i in 0..rate * 4 {
            let t = i as f32 / rate as f32;
            let mut s = 0.5 * (std::f32::consts::TAU * 1000.0 * t).sin();
            if (2.0..2.2).contains(&t) {
                s = 0.95 * (std::f32::consts::TAU * 50.0 * t).sin();
            }
            let v = (s * 32767.0) as i16;
            pcm.extend_from_slice(&v.to_le_bytes());
            pcm.extend_from_slice(&v.to_le_bytes());
        }
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 4).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        wav.extend_from_slice(&pcm);
        let path = std::env::temp_dir().join(format!("glyph-measure-{}.wav", std::process::id()));
        std::fs::write(&path, &wav).unwrap();
        let a = measure(path.to_str().unwrap(), Some("audio/wav"), 900.0, &|| true).unwrap().unwrap();
        // Half scale at 1 kHz in both channels: about -6 LUFS.
        assert!((a.lufs - -6.0).abs() < 0.3, "{a:?}");
        assert!((a.peak_db - 20.0 * 0.95f32.log10()).abs() < 0.1, "{a:?}");
        // A song no longer wanted stops early.
        assert_eq!(measure(path.to_str().unwrap(), Some("audio/wav"), 900.0, &|| false).unwrap(), None);
        // A quiet break followed by music in just one channel is not the tail.
        let frame = |sec: usize| 44 + sec * rate as usize * 4;
        wav[frame(1)..frame(4)].fill(0);
        wav[frame(3) + 3] = 64;
        let decode_end = |bytes: &[u8]| {
            std::fs::write(&path, bytes).unwrap();
            let (tx, _rx) = flume::unbounded();
            let ctl = Arc::new(DecodeCtl::default());
            decode_thread(1, path.to_str().unwrap(), Some("audio/wav"), &tx, ctl.clone(), None).unwrap();
            ctl.audible_end.get().copied()
        };
        assert_eq!(decode_end(&wav), None);
        wav[frame(3) + 3] = 0;
        let (_, end) = decode_end(&wav).unwrap();
        assert_eq!(end, Duration::from_secs(1));
        // Even a short, fully buffered track must resume at the requested
        // sample, without waiting for a seek command after Opened.
        let (tx, rx) = flume::unbounded();
        let ctl = spawn_decoder(1, path.to_string_lossy().into_owned(), Some("audio/wav".into()), tx, Duration::from_secs(2), None);
        let Cmd::Opened { opened, .. } = rx.recv_timeout(Duration::from_secs(2)).unwrap() else { panic!("no resumed audio") };
        assert_eq!(opened.rx.recv().unwrap().start_frame, 2 * rate as u64);
        ctl.request_stop();
        drop(opened);
        // A valid header without audio must send a terminal error.
        std::fs::write(&path, &wav[..44]).unwrap();
        let (tx, rx) = flume::unbounded();
        let _ctl = spawn_decoder(2, path.to_string_lossy().into_owned(), Some("audio/wav".into()), tx, Duration::ZERO, None);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(2)), Ok(Cmd::DecodeError { id: 2, .. })));
        let _ = std::fs::remove_file(&path);
    }

    fn file_source(bytes: Vec<u8>) -> AudioSource {
        let p = std::env::temp_dir().join(format!("glyph-id3-{}.bin", std::process::id()));
        std::fs::write(&p, &bytes).unwrap();
        AudioSource::File(std::fs::File::open(&p).unwrap())
    }

    /// Deezer's 30 s previews open with an ID3v2.4 header declaring tag size 0.
    /// symphonia aborts the probe on it, so we must step over it.
    #[test]
    fn degenerate_id3v2_header_is_skipped_and_stream_restored() {
        // ID3, v2.4, no flags, synchsafe size 0, then an MPEG frame sync.
        let mut deezer = b"ID3\x04\x00\x00\x00\x00\x00\x00".to_vec();
        deezer.extend_from_slice(&[0xFF, 0xFB, 0x92, 0x64]);
        let mut src = file_source(deezer);
        assert_eq!(degenerate_id3v2_offset(&mut src), Some(ID3V2_HEADER));
        assert_eq!(src.stream_position().unwrap(), ID3V2_HEADER);

        // A real tag with frames must be left alone at offset 0.
        let mut real = b"ID3\x04\x00\x00\x00\x00\x00\x20".to_vec();
        real.extend_from_slice(&[0u8; 32]);
        real.extend_from_slice(&[0xFF, 0xFB, 0x92, 0x64]);
        let mut real_src = file_source(real);
        assert_eq!(degenerate_id3v2_offset(&mut real_src), None);
        assert_eq!(real_src.stream_position().unwrap(), 0);

        // MP4 and raw MPEG frames have no tag and stay at offset 0.
        let mut mp4 = file_source(b"\0\0\0\x18ftypdash\0\0\0\0iso6mp41".to_vec());
        assert_eq!(degenerate_id3v2_offset(&mut mp4), None);
        assert_eq!(mp4.stream_position().unwrap(), 0);

        let mut raw = file_source(vec![0xFF, 0xFB, 0x92, 0x64, 0x00, 0x00]);
        assert_eq!(degenerate_id3v2_offset(&mut raw), None);
        assert_eq!(raw.stream_position().unwrap(), 0);
    }

    #[test]
    fn seek_holds_position_until_new_generation_arrives() {
        let (tx, rx) = flume::bounded(8);
        let ctl = Arc::new(DecodeCtl::default());
        let shared = Arc::new(TrackShared::default());
        let opened = Opened { rx, rate: NonZeroU32::new(48_000).unwrap(),
            channels: NonZeroU16::new(2).unwrap(), layout: 0, duration: None, ctl: ctl.clone() };
        let mut src = TrackSource::new(opened, shared.clone(), Arc::new(Tap::default()));
        src.core.level = crate::loudness::Leveller::bypass();
        src.core.eq = crate::eq::Equalizer::bypass();
        src = src.with_renderer(crate::spatial::Renderer::bypass(2));
        tx.send(Chunk { gen: 0, start_frame: 100, samples: vec![0.5; 4096] }).unwrap();
        assert_eq!(src.next(), Some(0.5));
        assert_eq!(src.next(), Some(0.5));
        ctl.request_seek(60.0);
        assert_eq!(src.next(), Some(0.0));
        assert_ne!(shared.playback_gen.load(Ordering::Acquire), ctl.gen.load(Ordering::SeqCst));
        assert_eq!(shared.pos_frames.load(Ordering::Relaxed), 100);
        tx.send(Chunk { gen: 1, start_frame: 2_880_000, samples: vec![0.25; 4] }).unwrap();
        assert_eq!(src.next(), Some(0.0)); // finish the silent stereo frame
        assert_eq!(src.next(), Some(0.25));
        assert_eq!(shared.playback_gen.load(Ordering::Acquire), ctl.gen.load(Ordering::SeqCst));
        assert_eq!(shared.pos_frames.load(Ordering::Relaxed), 2_880_000);
    }

    #[test]
    fn track_source_discards_stale_generations_and_ends() {
        let (tx, rx) = flume::bounded(8);
        let ctl = Arc::new(DecodeCtl::default());
        ctl.request_seek(1.0); // gen -> 1
        tx.send(Chunk { gen: 0, start_frame: 0, samples: vec![9.0, 9.0] }).unwrap();
        tx.send(Chunk { gen: 1, start_frame: 100, samples: vec![0.5, 0.25, 0.125, 0.0625] }).unwrap();
        drop(tx);
        let opened = Opened {
            rx,
            rate: NonZeroU32::new(48_000).unwrap(),
            channels: NonZeroU16::new(2).unwrap(),
            layout: 0,
            duration: None,
            ctl,
        };
        let shared = Arc::new(TrackShared::default());
        let mut src = TrackSource::new(opened, shared.clone(), Arc::new(Tap::default()));
        src.core.level = crate::loudness::Leveller::bypass();
        src.core.eq = crate::eq::Equalizer::bypass();
        src = src.with_renderer(crate::spatial::Renderer::bypass(2));
        let got: Vec<f32> = src.by_ref().collect();
        assert_eq!(got, vec![0.5, 0.25, 0.125, 0.0625]);
        assert!(shared.finished.load(Ordering::SeqCst));
        assert!(shared.started.load(Ordering::SeqCst));
        assert_eq!(shared.pos_frames.load(Ordering::SeqCst), 100);
    }

    #[test]
    fn underrun_yields_silence_and_preserves_stereo_alignment() {
        let (tx, rx) = flume::bounded::<Chunk>(4);
        let shared = Arc::new(TrackShared::default());
        let opened = Opened { rx, rate: NonZeroU32::new(48_000).unwrap(),
            channels: NonZeroU16::new(2).unwrap(), layout: 0, duration: None,
            ctl: Arc::new(DecodeCtl::default()) };
        let mut src = TrackSource::new(opened, shared.clone(), Arc::new(Tap::default()));
        src.core.level = crate::loudness::Leveller::bypass();
        src.core.eq = crate::eq::Equalizer::bypass();
        src = src.with_renderer(crate::spatial::Renderer::bypass(2));
        assert_eq!(src.next(), Some(0.0)); // missing left channel
        assert!(shared.buffering.load(Ordering::Relaxed));
        tx.send(Chunk { gen: 0, start_frame: 0, samples: vec![0.75,-0.25] }).unwrap();
        assert_eq!(src.next(), Some(0.0)); // finish the silent stereo frame
        assert_eq!(src.next(), Some(0.75));
        assert!(!shared.buffering.load(Ordering::Relaxed));
        assert_eq!(src.next(), Some(-0.25));
        assert_eq!(shared.underruns.load(Ordering::Relaxed),1);
        drop(tx);
        assert_eq!(src.next(), None);
    }
}
