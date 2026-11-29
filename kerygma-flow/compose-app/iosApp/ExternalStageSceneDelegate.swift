import UIKit

/// Dedicated AirPlay / HDMI Extended Display Scene (`UIWindowSceneSessionRoleExternalDisplayNonInteractive`).
/// Ensures the congregation sees ONLY the clean 16:9 `AudienceStage` (never mirroring the preacher console).
final class ExternalStageSceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(
        _ scene: UIScene,
        willConnectTo session: UISceneSession,
        options connectionOptions: UIScene.ConnectionOptions
    ) {
        guard let windowScene = scene as? UIWindowScene else { return }
        let externalWindow = UIWindow(windowScene: windowScene)
        externalWindow.backgroundColor = .black
        // Attach Compose `StageViewController(stageState)` once XCFramework is linked in Xcode:
        // externalWindow.rootViewController = IosPlatformBridgesKt.StageViewController(stageState: sharedState)
        externalWindow.rootViewController = UIViewController()
        externalWindow.isHidden = false
        self.window = externalWindow
    }
}
