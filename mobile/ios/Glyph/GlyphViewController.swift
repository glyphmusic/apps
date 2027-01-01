import UIKit
import WebKit
import UniformTypeIdentifiers
import UserNotifications
import Photos

final class GlyphViewController: UIViewController, WKScriptMessageHandler, WKNavigationDelegate, UIDocumentPickerDelegate {
    private var webView: WKWebView!
    private var embedView: WKWebView?
    private var embedURL: String?
    private var pickingFolder = false
    private let dataRoot: URL
    private let cacheRoot: URL

    init() {
        let fm = FileManager.default
        dataRoot = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
            .appendingPathComponent("glyph", isDirectory: true)
        cacheRoot = fm.urls(for: .cachesDirectory, in: .userDomainMask).first!
            .appendingPathComponent("glyph", isDirectory: true)
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { nil }

    override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(red: 0.012, green: 0.012, blue: 0.012, alpha: 1)
        GlyphNative.host = self
        GlyphNowPlaying.shared.activate()

        let uiRoot = Bundle.main.resourceURL!.appendingPathComponent("ui", isDirectory: true)
        let config = WKWebViewConfiguration()
        config.setURLSchemeHandler(GlyphSchemeHandler(uiRoot: uiRoot, filesRoot: dataRoot), forURLScheme: "glyph")
        config.allowsInlineMediaPlayback = true
        config.mediaTypesRequiringUserActionForPlayback = []
        config.userContentController.add(self, name: "glyph")
        config.userContentController.addUserScript(
            WKUserScript(source: Self.shimScript, injectionTime: .atDocumentStart, forMainFrameOnly: true)
        )

        webView = WKWebView(frame: view.bounds, configuration: config)
        webView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        webView.navigationDelegate = self
        webView.isOpaque = true
        webView.backgroundColor = view.backgroundColor
        webView.scrollView.backgroundColor = view.backgroundColor
        webView.scrollView.contentInsetAdjustmentBehavior = .never
        webView.scrollView.bounces = false
        if #available(iOS 16.4, *) {
            webView.isInspectable = true
        }
        attachEmbed()
        view.addSubview(webView)

        webView.load(URLRequest(url: URL(string: "glyph://localhost/index.html")!))
        applyInsets()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        applyInsets()
    }

    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        applyInsets()
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.name == "glyph", let body = message.body as? [String: Any] else { return }
        let kind = body["kind"] as? String ?? ""
        if kind == "invoke" {
            let id = (body["id"] as? NSNumber)?.int64Value ?? 0
            let cmd = body["cmd"] as? String ?? ""
            let args = body["args"] as? String ?? "{}"
            cmd.withCString { c in
                args.withCString { a in
                    glyph_ios_invoke(id, c, a)
                }
            }
        } else if kind == "haptic" {
            haptic(body["value"] as? String ?? "tick")
        }
    }

    func emit(_ name: String, json: String) {
        if name == "glyph://embed" {
            applyEmbed(json)
        }
        let js = "window.__glyphEmit(\(jsString(name)), \(jsValue(json)));"
        webView.evaluateJavaScript(js, completionHandler: nil)
    }

    private func attachEmbed() {
        let config = WKWebViewConfiguration()
        config.allowsInlineMediaPlayback = true
        config.mediaTypesRequiringUserActionForPlayback = []
        config.defaultWebpagePreferences.allowsContentJavaScript = true
        config.applicationNameForUserAgent = "Version/17.0 Mobile/15E148 Safari/604.1"
        // YouTube will not start in a view that sits outside the window.
        // Keep a real size on screen, behind the app UI.
        let embed = WKWebView(frame: CGRect(x: 0, y: 80, width: 320, height: 180), configuration: config)
        embed.isOpaque = true
        embed.backgroundColor = .black
        embed.isUserInteractionEnabled = false
        view.addSubview(embed)
        embedView = embed
    }

    private func applyEmbed(_ json: String) {
        guard let data = json.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
        if let url = obj["url"] as? String, !url.isEmpty, url != embedURL {
            embedURL = url
            if let parsed = URL(string: url) {
                embedView?.load(URLRequest(url: parsed))
            }
        }
        // Heard, never seen: the app UI covers the player.
        embedView?.isHidden = false
        embedView?.frame = CGRect(x: 0, y: 80, width: 320, height: 180)
    }

    func complete(id: Int64, ok: Bool, json: String) {
        let js = "window.__glyphResolve(\(id), \(ok ? "true" : "false"), \(jsValue(json)));"
        webView.evaluateJavaScript(js, completionHandler: nil)
    }

    func share(text: String, title: String) {
        var items: [Any] = [text]
        if !title.isEmpty { items.insert(title, at: 0) }
        let sheet = UIActivityViewController(activityItems: [text], applicationActivities: nil)
        present(sheet, animated: true)
    }

    func shareImage(_ data: Data, name: String, save: Bool) {
        if save {
            PHPhotoLibrary.requestAuthorization(for: .addOnly) { status in
                guard status == .authorized || status == .limited, let image = UIImage(data: data) else { return }
                UIImageWriteToSavedPhotosAlbum(image, nil, nil, nil)
            }
            return
        }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(name.isEmpty ? "glyph.png" : name)
        try? data.write(to: url)
        let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
        present(sheet, animated: true)
    }

    func pick(folder: Bool) {
        pickingFolder = folder
        let picker: UIDocumentPickerViewController
        if folder {
            picker = UIDocumentPickerViewController(forOpeningContentTypes: [.folder], asCopy: false)
        } else {
            picker = UIDocumentPickerViewController(forOpeningContentTypes: [.item], asCopy: true)
        }
        picker.delegate = self
        picker.allowsMultipleSelection = false
        present(picker, animated: true)
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        glyph_ios_file_picked(nil)
    }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let url = urls.first else {
            glyph_ios_file_picked(nil)
            return
        }
        let accessed = url.startAccessingSecurityScopedResource()
        defer { if accessed { url.stopAccessingSecurityScopedResource() } }
        if pickingFolder {
            url.path.withCString { glyph_ios_file_picked($0) }
            return
        }
        let dest = cacheRoot.appendingPathComponent("picked-\(UUID().uuidString)-\(url.lastPathComponent)")
        do {
            try FileManager.default.createDirectory(at: cacheRoot, withIntermediateDirectories: true)
            if FileManager.default.fileExists(atPath: dest.path) {
                try FileManager.default.removeItem(at: dest)
            }
            try FileManager.default.copyItem(at: url, to: dest)
            dest.path.withCString { glyph_ios_file_picked($0) }
        } catch {
            glyph_ios_file_picked(nil)
        }
    }

    func notify(json: String) {
        guard let data = json.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
        requestNotifyPermission()
        let content = UNMutableNotificationContent()
        content.title = obj["title"] as? String ?? "Glyph"
        content.body = obj["body"] as? String ?? ""
        content.sound = .default
        if let url = obj["url"] as? String {
            content.userInfo = ["url": url]
        }
        let id = String(obj["id"] as? Int ?? 1)
        let req = UNNotificationRequest(identifier: id, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(req)
    }

    func handleOpen(_ url: URL) {
        url.absoluteString.withCString { glyph_ios_handle_url($0) }
    }

    private func applyInsets() {
        let i = view.safeAreaInsets
        let js = """
        (function(r){if(!r)return;r.setProperty('--safe-top','\(i.top)px');r.setProperty('--safe-right','\(i.right)px');r.setProperty('--safe-bottom','\(i.bottom)px');r.setProperty('--safe-left','\(i.left)px');})(document.documentElement&&document.documentElement.style);
        """
        webView?.evaluateJavaScript(js, completionHandler: nil)
    }

    private func haptic(_ kind: String) {
        let style: UIImpactFeedbackGenerator.FeedbackStyle = kind == "hold" ? .medium : .light
        if kind == "confirm" {
            UINotificationFeedbackGenerator().notificationOccurred(.success)
        } else {
            UIImpactFeedbackGenerator(style: style).impactOccurred()
        }
    }

    private func requestNotifyPermission() {
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge]) { _, _ in }
    }

    private func jsString(_ value: String) -> String {
        let data = try? JSONSerialization.data(withJSONObject: value, options: [.fragmentsAllowed])
        return String(data: data ?? Data("\"\"".utf8), encoding: .utf8) ?? "\"\""
    }

    private func jsValue(_ json: String) -> String {
        json.isEmpty ? "null" : json
    }

    private static let shimScript = """
    (function(){
      if(window.__TAURI_INTERNALS__) return;
      var nextCb=1,nextReq=1,cbs=new Map(),pending=new Map(),listeners=new Map();
      window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener:function(){}};
      function runCb(id,arg){var fn=cbs.get(id);if(fn){try{fn(arg);}catch(e){console.error(e);}}}
      function winNoop(cmd){
        var dpr=window.devicePixelRatio||1;
        if(cmd==='plugin:window|is_maximized'||cmd==='plugin:window|is_fullscreen'||cmd==='plugin:window|is_minimized')return false;
        if(cmd==='plugin:window|is_focused'||cmd==='plugin:window|is_visible')return true;
        if(cmd==='plugin:window|scale_factor')return dpr;
        if(cmd==='plugin:window|inner_size'||cmd==='plugin:window|outer_size')return{width:Math.round(window.innerWidth*dpr),height:Math.round(window.innerHeight*dpr)};
        return null;
      }
      window.__glyphResolve=function(id,ok,payload){
        var p=pending.get(id);if(!p)return;pending.delete(id);
        if(ok)p.resolve(payload);else p.reject(typeof payload==='string'?payload:((payload&&payload.message)||String(payload)));
      };
      window.__glyphEmit=function(name,payload){
        var map=listeners.get(name);if(!map)return;
        map.forEach(function(cbId){runCb(cbId,{event:name,id:cbId,payload:payload});});
      };
      var bridge={
        invoke:function(id,cmd,args){window.webkit.messageHandlers.glyph.postMessage({kind:'invoke',id:id,cmd:cmd,args:args});},
        haptic:function(kind){window.webkit.messageHandlers.glyph.postMessage({kind:'haptic',value:kind});}
      };
      window.__GLYPH_IOS__=bridge;
      window.__GLYPH_ANDROID__=bridge;
      window.__TAURI_INTERNALS__={
        metadata:{currentWindow:{label:'main'},currentWebview:{windowLabel:'main',label:'main'}},
        callbacks:cbs,
        transformCallback:function(cb,once){var id=nextCb++;cbs.set(id,function(d){if(once)cbs.delete(id);return cb&&cb(d);});return id;},
        unregisterCallback:function(id){cbs.delete(id);},
        convertFileSrc:function(path){if(!path)return '';if(/^(https?:|data:|blob:|glyph:)/.test(path))return path;return 'glyph://localhost/__asset__?path='+encodeURIComponent(path);},
        invoke:function(cmd,args){
          if(cmd==='plugin:event|listen'){
            var ev=args&&args.event,cbId=args&&args.handler;
            var lid=nextCb++;if(!listeners.has(ev))listeners.set(ev,new Map());
            listeners.get(ev).set(lid,cbId);return Promise.resolve(lid);
          }
          if(cmd==='plugin:event|unlisten'){
            var m=listeners.get(args&&args.event);if(m)m.delete(args&&args.eventId);return Promise.resolve(null);
          }
          if(cmd==='plugin:event|emit'||cmd==='plugin:event|emit_to'){
            window.__glyphEmit(args&&args.event,args&&args.payload);return Promise.resolve(null);
          }
          if(cmd&&cmd.indexOf('plugin:')===0){return Promise.resolve(winNoop(cmd));}
          return new Promise(function(resolve,reject){
            var id=nextReq++;pending.set(id,{resolve:resolve,reject:reject});
            try{bridge.invoke(id,cmd,JSON.stringify(args===undefined?{}:args));}
            catch(e){pending.delete(id);reject(e);}
          });
        }
      };
    })();
    """
}
