import AVFoundation
import MediaPlayer
import UIKit

final class GlyphNowPlaying {
    static let shared = GlyphNowPlaying()
    private var lastCover: String = ""
    private var artwork: MPMediaItemArtwork?

    private init() {
        configureSession()
        observeSession()

        let center = MPRemoteCommandCenter.shared()
        center.playCommand.addTarget { _ in
            glyph_ios_media_event(1, 0)
            return .success
        }
        center.pauseCommand.addTarget { _ in
            glyph_ios_media_event(2, 0)
            return .success
        }
        center.togglePlayPauseCommand.addTarget { _ in
            glyph_ios_media_event(3, 0)
            return .success
        }
        center.nextTrackCommand.addTarget { _ in
            glyph_ios_media_event(4, 0)
            return .success
        }
        center.previousTrackCommand.addTarget { _ in
            glyph_ios_media_event(5, 0)
            return .success
        }
        center.changePlaybackPositionCommand.addTarget { event in
            guard let seek = event as? MPChangePlaybackPositionCommandEvent else { return .commandFailed }
            glyph_ios_media_event(7, Int64(seek.positionTime * 1000))
            return .success
        }
        center.playCommand.isEnabled = true
        center.pauseCommand.isEnabled = true
        center.togglePlayPauseCommand.isEnabled = true
        center.nextTrackCommand.isEnabled = true
        center.previousTrackCommand.isEnabled = true
        center.changePlaybackPositionCommand.isEnabled = true
    }

    // Only the category: an active session would stop the sound of other apps
    // although nothing plays here yet.
    private func configureSession() {
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .default, options: [])
    }

    /// Right before Glyph opens an audio output (called on the audio thread).
    func activate() {
        do {
            try AVAudioSession.sharedInstance().setActive(true)
        } catch {
            NSLog("glyph: audio session: %@", error.localizedDescription)
        }
    }

    private func observeSession() {
        let center = NotificationCenter.default
        center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: nil) { note in
            guard let info = note.userInfo,
                  let raw = info[AVAudioSessionInterruptionTypeKey] as? UInt,
                  let type = AVAudioSession.InterruptionType(rawValue: raw) else { return }
            if type == .began {
                // Reason 1: iOS only suspended the paused app. It arrives on
                // the way back, maybe together with Play on the lock screen.
                if info[AVAudioSessionInterruptionReasonKey] as? UInt == 1 { return }
                glyph_ios_audio_event(0)
                return
            }
            let options = AVAudioSession.InterruptionOptions(
                rawValue: info[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
            )
            glyph_ios_audio_event(options.contains(.shouldResume) ? 1 : 2)
        }
        center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: nil) { note in
            guard let raw = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt,
                  AVAudioSession.RouteChangeReason(rawValue: raw) == .oldDeviceUnavailable else { return }
            glyph_ios_audio_event(3)
        }
        center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: nil) { [weak self] _ in
            self?.configureSession()
        }
    }

    func update(
        title: String,
        artist: String,
        playing: Bool,
        buffering: Bool,
        positionMs: Int64,
        durationMs: Int64,
        coverPath: String,
        liked: Bool
    ) {
        _ = liked
        if title.isEmpty {
            MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
            return
        }
        if coverPath != lastCover {
            lastCover = coverPath
            artwork = nil
            if !coverPath.isEmpty, let image = UIImage(contentsOfFile: coverPath) {
                artwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
            }
        }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: title,
            MPMediaItemPropertyArtist: artist,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: Double(positionMs) / 1000.0,
            MPMediaItemPropertyPlaybackDuration: Double(durationMs) / 1000.0,
            MPNowPlayingInfoPropertyPlaybackRate: playing && !buffering ? 1.0 : 0.0,
        ]
        if let artwork {
            info[MPMediaItemPropertyArtwork] = artwork
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
        MPNowPlayingInfoCenter.default().playbackState = playing ? .playing : .paused
    }
}
