import UIKit

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(
        _ scene: UIScene,
        willConnectTo session: UISceneSession,
        options connectionOptions: UIScene.ConnectionOptions
    ) {
        guard let windowScene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: windowScene)
        window.rootViewController = GlyphViewController()
        window.makeKeyAndVisible()
        self.window = window

        if let url = connectionOptions.urlContexts.first?.url {
            (window.rootViewController as? GlyphViewController)?.handleOpen(url)
        }
    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        glyph_ios_set_hidden(false)
        (window?.rootViewController as? GlyphViewController)?.reloadIfNeeded()
    }

    func sceneWillResignActive(_ scene: UIScene) {
        glyph_ios_set_hidden(true)
    }

    func scene(_ scene: UIScene, openURLContexts URLContexts: Set<UIOpenURLContext>) {
        guard let url = URLContexts.first?.url else { return }
        (window?.rootViewController as? GlyphViewController)?.handleOpen(url)
    }
}
