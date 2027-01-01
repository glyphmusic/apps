import Foundation
import UniformTypeIdentifiers
import WebKit

final class GlyphSchemeHandler: NSObject, WKURLSchemeHandler {
    private let uiRoot: URL
    private let filesRoot: URL
    private let cacheRoot = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first!
        .appendingPathComponent("glyph", isDirectory: true)

    init(uiRoot: URL, filesRoot: URL) {
        self.uiRoot = uiRoot
        self.filesRoot = filesRoot
    }

    func webView(_ webView: WKWebView, start task: WKURLSchemeTask) {
        guard let url = task.request.url else {
            task.didFailWithError(NSError(domain: "glyph", code: 400))
            return
        }
        let path = url.path.isEmpty ? "/index.html" : url.path
        if path == "/__asset__" {
            let filePath = URLComponents(url: url, resolvingAgainstBaseURL: false)?
                .queryItems?
                .first(where: { $0.name == "path" })?
                .value ?? ""
            serveLocalFile(filePath, task: task)
            return
        }
        serveUi(path, task: task)
    }

    func webView(_ webView: WKWebView, stop task: WKURLSchemeTask) {}

    private func serveUi(_ rawPath: String, task: WKURLSchemeTask) {
        var rel = rawPath.hasPrefix("/") ? String(rawPath.dropFirst()) : rawPath
        if rel.isEmpty || rel.hasSuffix("/") {
            rel += "index.html"
        }
        if rel.contains("..") {
            fail(task, code: 403)
            return
        }
        let file = uiRoot.appendingPathComponent(rel)
        if FileManager.default.fileExists(atPath: file.path) {
            serveFile(file, mime: mime(for: rel), task: task)
            return
        }
        let tail = (rel as NSString).lastPathComponent
        if !tail.contains(".") {
            serveFile(uiRoot.appendingPathComponent("index.html"), mime: "text/html", task: task)
            return
        }
        fail(task, code: 404)
    }

    private func serveLocalFile(_ filePath: String, task: WKURLSchemeTask) {
        guard !filePath.isEmpty else {
            fail(task, code: 400)
            return
        }
        let target = URL(fileURLWithPath: currentPath(filePath)).standardizedFileURL
        let allowed = [filesRoot, cacheRoot].contains { root in
            let path = root.standardizedFileURL.path
            return target.path == path || target.path.hasPrefix(path + "/")
        }
        guard allowed else {
            fail(task, code: 403)
            return
        }
        guard FileManager.default.fileExists(atPath: target.path) else {
            fail(task, code: 404)
            return
        }
        serveFile(target, mime: mime(for: target.lastPathComponent), task: task)
    }

    // The library keeps absolute paths, and an update can move the app's data
    // to a container with another name: the same file is then under the new one.
    private func currentPath(_ path: String) -> String {
        for (marker, root) in [
            ("/Library/Application Support/glyph/", filesRoot),
            ("/Library/Caches/glyph/", cacheRoot),
        ] {
            if let found = path.range(of: marker, options: .backwards) {
                return root.path + "/" + path[found.upperBound...]
            }
        }
        return path
    }

    // With an HTTP status: fetch() needs it for response.ok, and the video
    // player asks for byte ranges and only plays when it gets a 206.
    private func serveFile(_ file: URL, mime: String, task: WKURLSchemeTask) {
        do {
            let handle = try FileHandle(forReadingFrom: file)
            defer { try? handle.close() }
            let size = try handle.seekToEnd()
            var headers = [
                "Content-Type": mime.hasPrefix("text/") || mime.contains("javascript") || mime.contains("json")
                    ? mime + "; charset=utf-8" : mime,
                "Accept-Ranges": "bytes",
            ]
            if mime == "text/html" { headers["Cache-Control"] = "no-cache" }
            var status = 200
            var start: UInt64 = 0
            var count = size
            if let range = task.request.value(forHTTPHeaderField: "Range").flatMap({ byteRange($0, size: size) }) {
                guard range.lowerBound < range.upperBound else {
                    respond(task, status: 416, headers: ["Content-Range": "bytes */\(size)"])
                    task.didFinish()
                    return
                }
                status = 206
                start = range.lowerBound
                count = range.upperBound - range.lowerBound
                headers["Content-Range"] = "bytes \(start)-\(range.upperBound - 1)/\(size)"
            }
            headers["Content-Length"] = String(count)
            try handle.seek(toOffset: start)
            // Small files are read before the answer, so an error is still a 404.
            var data = try handle.read(upToCount: Int(min(count, 1 << 20))) ?? Data()
            respond(task, status: status, headers: headers)
            while !data.isEmpty {
                task.didReceive(data)
                count -= UInt64(data.count)
                data = count == 0 ? Data() : (try? handle.read(upToCount: Int(min(count, 1 << 20)))) ?? Data()
            }
            task.didFinish()
        } catch {
            fail(task, code: 404)
        }
    }

    /// The bytes a `Range` header asks for. nil: not a single byte range, the
    /// whole file is sent. Empty: outside the file.
    private func byteRange(_ header: String, size: UInt64) -> Range<UInt64>? {
        guard header.hasPrefix("bytes="), !header.contains(",") else { return nil }
        let parts = header.dropFirst(6).split(separator: "-", maxSplits: 1, omittingEmptySubsequences: false)
        guard parts.count == 2 else { return nil }
        if parts[0].isEmpty {
            guard let last = UInt64(parts[1]) else { return nil }
            return (size - min(last, size))..<size
        }
        guard let first = UInt64(parts[0]) else { return nil }
        guard first < size else { return size..<size }
        if parts[1].isEmpty { return first..<size }
        guard let last = UInt64(parts[1]), last >= first else { return nil }
        return first..<(min(last, size - 1) + 1)
    }

    private func respond(_ task: WKURLSchemeTask, status: Int, headers: [String: String]) {
        task.didReceive(HTTPURLResponse(
            url: task.request.url!,
            statusCode: status,
            httpVersion: "HTTP/1.1",
            headerFields: headers
        )!)
    }

    private func fail(_ task: WKURLSchemeTask, code: Int) {
        respond(task, status: code, headers: ["Content-Length": "0"])
        task.didFinish()
    }

    private func mime(for path: String) -> String {
        let ext = (path as NSString).pathExtension.lowercased()
        switch ext {
        case "html": return "text/html"
        case "js", "mjs": return "application/javascript"
        case "css": return "text/css"
        case "json": return "application/json"
        case "svg": return "image/svg+xml"
        case "png": return "image/png"
        case "jpg", "jpeg": return "image/jpeg"
        case "webp": return "image/webp"
        case "gif": return "image/gif"
        case "woff2": return "font/woff2"
        case "woff": return "font/woff"
        case "ttf": return "font/ttf"
        case "otf": return "font/otf"
        case "wasm": return "application/wasm"
        case "mp3": return "audio/mpeg"
        case "flac": return "audio/flac"
        case "m4a": return "audio/mp4"
        case "mp4": return "video/mp4"
        case "webm": return "video/webm"
        default:
            if let type = UTType(filenameExtension: ext), let mime = type.preferredMIMEType {
                return mime
            }
            return "application/octet-stream"
        }
    }
}
