import SwiftUI

@main
@MainActor
struct RustifyIOSApp: App {
    @StateObject private var model = AppModel()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(model)
                .task { await model.start() }
                .onChange(of: scenePhase) { phase in
                    if phase != .active { model.saveSession() }
                }
        }
    }
}
