import UIKit
import Network
import UserNotifications

@main
final class AppDelegate: UIResponder, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    private let monitor = NWPathMonitor()

    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        application.beginReceivingRemoteControlEvents()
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
    }

    func applicationWillResignActive(_ application: UIApplication) {
        glyph_ios_set_hidden(true)
    }

    // Shown while Glyph is open too, without a sound over the music.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list])
    }

    // A tap opens what the notification is about.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        if let url = response.notification.request.content.userInfo["url"] as? String {
            url.withCString { glyph_ios_handle_url($0) }
        }
        completionHandler()
    }
}
