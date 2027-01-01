import WebKit
func makeWeb(_ frame: CGRect, _ url: URL) -> WKWebView {
    let c = WKWebViewConfiguration()
    let s = NSSelectorFromString("_setUseSystemAppearance:")
    NSLog("PROBE responds %d", c.preferences.responds(to: s) ? 1 : 0)
    if c.preferences.responds(to: s) {
        typealias F = @convention(c) (AnyObject, Selector, Bool) -> Void
        unsafeBitCast(c.preferences.method(for: s), to: F.self)(c.preferences, s, true)
    }
    let w = WKWebView(frame: frame, configuration: c)
    w.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
    DispatchQueue.main.asyncAfter(deadline: .now() + 5) {
        w.evaluateJavaScript("CSS.supports('-apple-visual-effect','-apple-system-glass-material')+' '+getComputedStyle(document.querySelector('[data-liquid]'),'::before').getPropertyValue('-apple-visual-effect')+' '+navigator.userAgent") { r, e in
            NSLog("PROBE supports %@ %@", String(describing: r), String(describing: e))
        }
    }
    return w
}
#if os(iOS)
import UIKit
class D: UIResponder, UIApplicationDelegate {
    var window: UIWindow?
    func application(_ a: UIApplication, didFinishLaunchingWithOptions o: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        let w = UIWindow(frame: UIScreen.main.bounds); let v = UIViewController()
        let web = makeWeb(w.bounds, Bundle.main.bundleURL.appendingPathComponent("web/probe.html"))
        web.autoresizingMask = [.flexibleWidth, .flexibleHeight]; web.scrollView.contentInsetAdjustmentBehavior = .never
        v.view = web; w.rootViewController = v; w.makeKeyAndVisible(); window = w; return true
    }
}
UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(D.self))
#else
import AppKit
let app = NSApplication.shared; app.setActivationPolicy(.regular)
let win = NSWindow(contentRect: CGRect(x: 40, y: 40, width: 1000, height: 640), styleMask: [.titled], backing: .buffered, defer: false)
win.contentView = makeWeb(CGRect(x: 0, y: 0, width: 1000, height: 640), URL(fileURLWithPath: CommandLine.arguments[1]))
win.level = .floating; win.makeKeyAndOrderFront(nil); app.activate(ignoringOtherApps: true); app.run()
#endif
