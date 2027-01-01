import Foundation
import UniformTypeIdentifiers
import WebKit

final class GlyphSchemeHandler: NSObject, WKURLSchemeHandler {
    private let uiRoot: URL
    private let filesRoot: URL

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
        let target = URL(fileURLWithPath: filePath).standardizedFileURL
        let root = filesRoot.standardizedFileURL
        let allowed = target.path == root.path || target.path.hasPrefix(root.path + "/")
        let cache = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?
            .appendingPathComponent("glyph").standardizedFileURL
        let inCache = cache.map { target.path == $0.path || target.path.hasPrefix($0.path + "/") } ?? false
        guard allowed || inCache else {
            fail(task, code: 403)
            return
        }
        guard FileManager.default.fileExists(atPath: target.path) else {
            fail(task, code: 404)
            return
        }
        serveFile(target, mime: mime(for: target.lastPathComponent), task: task)
    }

    private func serveFile(_ file: URL, mime: String, task: WKURLSchemeTask) {
        do {
            let data = try Data(contentsOf: file)
            let response = URLResponse(
                url: task.request.url!,
                mimeType: mime,
                expectedContentLength: data.count,
                textEncodingName: mime.hasPrefix("text/") || mime.contains("javascript") || mime.contains("json") ? "utf-8" : nil
            )
            task.didReceive(response)
            task.didReceive(data)
            task.didFinish()
        } catch {
            fail(task, code: 404)
        }
    }

    private func fail(_ task: WKURLSchemeTask, code: Int) {
        task.didFailWithError(NSError(domain: "glyph", code: code))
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
        case "m4a", "mp4": return "audio/mp4"
        default:
            if let type = UTType(filenameExtension: ext), let mime = type.preferredMIMEType {
                return mime
            }
            return "application/octet-stream"
        }
    }
}
