import UIKit
import Network

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    private let monitor = NWPathMonitor()

    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        GlyphNowPlaying.shared.activate()
        GlyphNative.start()

        monitor.pathUpdateHandler = { path in
            glyph_ios_set_online(path.status == .satisfied)
        }
        monitor.start(queue: DispatchQueue(label: "glyph.network"))
        return true
    }

    func application(
        _ application: UIApplication,
        configurationForConnecting connectingSceneSession: UISceneSession,
        options: UIScene.ConnectionOptions
    ) -> UISceneConfiguration {
        UISceneConfiguration(name: "Default Configuration", sessionRole: connectingSceneSession.role)
    }

    func applicationDidBecomeActive(_ application: UIApplication) {
        glyph_ios_set_hidden(false)
        GlyphNowPlaying.shared.activate()
    }

    func applicationWillResignActive(_ application: UIApplication) {
        glyph_ios_set_hidden(true)
    }
}
