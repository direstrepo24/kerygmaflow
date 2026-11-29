import AVFoundation
import SwiftUI
import UIKit

/// Native iOS/iPadOS host bridging `AVAudioEngine` -> Rust `rtrb` (`kf-ffi`) and AirDrop `.kerygma` packages.
@main
struct KerygmaFlowApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) var appDelegate

    var body: some Scene {
        WindowGroup {
            Text("KerygmaFlow iOS Host — conecta AssistantViewController + KerygmaFlowFFI.xcframework")
                .onOpenURL { url in
                    AirDropImporter.importKerygmaBundle(from: url)
                }
        }
    }
}

final class AppDelegate: NSObject, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        configurationForConnecting connectingSceneSession: UISceneSession,
        options: UIScene.ConnectionOptions
    ) -> UISceneConfiguration {
        if connectingSceneSession.role == .windowExternalDisplayNonInteractive {
            let cfg = UISceneConfiguration(
                name: "ExternalStage",
                sessionRole: connectingSceneSession.role
            )
            cfg.delegateClass = ExternalStageSceneDelegate.self
            return cfg
        }
        return UISceneConfiguration(name: "Default", sessionRole: connectingSceneSession.role)
    }
}

/// Captures 16 kHz mono PCM from iPad/iPhone microphone via `AVAudioEngine` and forwards to Rust `rtrb`.
final class IosAudioCapture {
    private let engine = AVAudioEngine()

    func start(onSamples: @escaping ([Float]) -> Void) throws {
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.record, mode: .measurement, options: [.allowBluetooth])
        try session.setPreferredSampleRate(16_000)
        try session.setActive(true)

        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        input.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in
            guard let ch = buffer.floatChannelData?[0] else { return }
            let count = Int(buffer.frameLength)
            let samples = Array(UnsafeBufferPointer(start: ch, count: count))
            onSamples(samples)
        }
        engine.prepare()
        try engine.start()
    }

    func stop() {
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
    }
}

enum AirDropImporter {
    /// Copies incoming `.kerygma` sermon packages shared via AirDrop into local app storage.
    static func importKerygmaBundle(from url: URL) {
        guard url.pathExtension.lowercased() == "kerygma" else { return }
        let accessed = url.startAccessingSecurityScopedResource()
        defer { if accessed { url.stopAccessingSecurityScopedResource() } }

        let fm = FileManager.default
        guard let docs = fm.urls(for: .documentDirectory, in: .userDomainMask).first else { return }
        let destDir = docs.appendingPathComponent("sermons", isDirectory: true)
        try? fm.createDirectory(at: destDir, withIntermediateDirectories: true)
        let destUrl = destDir.appendingPathComponent(url.lastPathComponent)
        try? fm.removeItem(at: destUrl)
        try? fm.copyItem(at: url, to: destUrl)
    }
}
