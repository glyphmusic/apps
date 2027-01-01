import AVFoundation
import MediaPlayer
import UIKit

final class GlyphNowPlaying {
    static let shared = GlyphNowPlaying()
    private var lastCover: String = ""
    private var artwork: MPMediaItemArtwork?

    private init() {
        let session = AVAudioSession.sharedInstance()
        try? session.setCategory(.playback, mode: .default, options: [])
        try? session.setActive(true)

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

    func activate() {
        try? AVAudioSession.sharedInstance().setActive(true)
        UIApplication.shared.beginReceivingRemoteControlEvents()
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
