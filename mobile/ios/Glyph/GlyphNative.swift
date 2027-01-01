import Foundation
import UIKit
import UserNotifications
import UniformTypeIdentifiers
import Photos
import WebKit

enum GlyphNative {
    static weak var host: GlyphViewController?

    static func start() {
        // Sets the audio category and the lock screen buttons.
        _ = GlyphNowPlaying.shared
        glyph_ios_set_callbacks(
            emitCallback,
            completeCallback,
            openUrlCallback,
            clipboardCallback,
            shareTextCallback,
            shareImageCallback,
            pickCallback,
            notifyCallback,
            nowPlayingCallback,
            resetCallback,
            activateAudioCallback
        )

        let fm = FileManager.default
        let support = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
        let caches = fm.urls(for: .cachesDirectory, in: .userDomainMask).first!
        try? fm.createDirectory(at: support, withIntermediateDirectories: true)
        try? fm.createDirectory(at: caches, withIntermediateDirectories: true)
        let dataDir = support.appendingPathComponent("glyph", isDirectory: true)
        let cacheDir = caches.appendingPathComponent("glyph", isDirectory: true)
        try? fm.createDirectory(at: dataDir, withIntermediateDirectories: true)
        try? fm.createDirectory(at: cacheDir, withIntermediateDirectories: true)

        let deviceId = UIDevice.current.identifierForVendor?.uuidString ?? ""
        dataDir.path.withCString { data in
            cacheDir.path.withCString { cache in
                deviceId.withCString { id in
                    glyph_ios_init(data, cache, id)
                }
            }
        }
    }
}

private func copyCString(_ ptr: UnsafePointer<CChar>?) -> String {
    guard let ptr else { return "" }
    return String(cString: ptr)
}

private let emitCallback: GlyphEmitFn = { event, payload in
    let name = copyCString(event)
    let json = copyCString(payload)
    DispatchQueue.main.async {
        GlyphNative.host?.emit(name, json: json)
    }
}

private let completeCallback: GlyphCompleteFn = { id, ok, payload in
    let json = copyCString(payload)
    DispatchQueue.main.async {
        GlyphNative.host?.complete(id: id, ok: ok, json: json)
    }
}

private let openUrlCallback: GlyphOpenUrlFn = { url in
    let raw = copyCString(url)
    DispatchQueue.main.async {
        guard let parsed = URL(string: raw) else { return }
        UIApplication.shared.open(parsed)
    }
}

private let clipboardCallback: GlyphClipboardFn = { text in
    let value = copyCString(text)
    DispatchQueue.main.async {
        UIPasteboard.general.string = value
    }
}

private let shareTextCallback: GlyphShareTextFn = { text, title in
    let body = copyCString(text)
    let heading = copyCString(title)
    DispatchQueue.main.async {
        GlyphNative.host?.share(text: body, title: heading)
    }
}

private let shareImageCallback: GlyphShareImageFn = { png, len, name, save in
    guard let png else { return }
    let data = Data(bytes: png, count: Int(len))
    let fileName = copyCString(name)
    DispatchQueue.main.async {
        GlyphNative.host?.shareImage(data, name: fileName, save: save)
    }
}

private let pickCallback: GlyphPickFn = { folder, _ in
    DispatchQueue.main.async {
        GlyphNative.host?.pick(folder: folder)
    }
}

private let notifyCallback: GlyphNotifyFn = { json in
    let raw = copyCString(json)
    DispatchQueue.main.async {
        GlyphNative.host?.notify(json: raw)
    }
}

private let nowPlayingCallback: GlyphNowPlayingFn = { title, artist, playing, buffering, position, duration, cover, liked in
    let t = copyCString(title)
    let a = copyCString(artist)
    let c = copyCString(cover)
    DispatchQueue.main.async {
        GlyphNowPlaying.shared.update(
            title: t,
            artist: a,
            playing: playing,
            buffering: buffering,
            positionMs: position,
            durationMs: duration,
            coverPath: c,
            liked: liked
        )
    }
}

private let activateAudioCallback: GlyphActivateAudioFn = {
    GlyphNowPlaying.shared.activate()
}

private func removeAppFolders() throws {
    let fm = FileManager.default
    for base in [FileManager.SearchPathDirectory.applicationSupportDirectory, .cachesDirectory] {
        let dir = fm.urls(for: base, in: .userDomainMask).first!.appendingPathComponent("glyph", isDirectory: true)
        if fm.fileExists(atPath: dir.path) {
            try fm.removeItem(at: dir)
        }
    }
}

// The core still holds the library and the settings and would write them
// again, so the app ends once everything is gone (Android does the same).
private let resetCallback: GlyphResetFn = {
    do {
        try removeAppFolders()
    } catch {
        NSLog("glyph: reset: %@", error.localizedDescription)
        return false
    }
    DispatchQueue.main.async {
        WKWebsiteDataStore.default().removeData(
            ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(),
            modifiedSince: .distantPast
        ) {
            try? removeAppFolders()
            exit(0)
        }
    }
    return true
}
