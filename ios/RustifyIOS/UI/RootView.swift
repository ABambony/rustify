import Foundation
import SwiftUI
import UniformTypeIdentifiers

/// Phone-first shell: a persistent mini player above the bottom safe area. The mini and full
/// presentations both control the same AppModel; opening either does not create a new session.
@MainActor
struct RootView: View {
    @EnvironmentObject private var model: AppModel
    @AppStorage("rustify.ios.glass") private var glass = true
    @State private var sheet: RootSheet?
    @State private var importing = false
    @StateObject private var lyrics = LocalLyricsSession()
    @State private var pickerProblem: String?

    private var style: RustifyStyle { RustifyStyle(glass: glass) }

    var body: some View {
        NavigationStack {
            LibraryScreen(style: style, glass: $glass, onImport: { importing = true },
                          onSpotify: { sheet = .spotify })
                .toolbar(.hidden, for: .navigationBar)
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    if let track = model.currentTrack {
                        CompactPlayer(track: track, style: style,
                                      onExpand: { sheet = .player }, onQueue: { sheet = .queue })
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                    } else if !model.queue.isEmpty {
                        Button {
                            sheet = .queue
                        } label: {
                            Label(L("Open queue"), systemImage: "list.bullet")
                                .padding(.horizontal, 16).frame(minHeight: 44)
                                .rustifyPanel(style)
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("player.openQueue")
                        .padding(.bottom, 6)
                    }
                }
                .background(style.backdrop.ignoresSafeArea())
        }
        .onAppear { lyrics.select(trackID: model.currentTrack?.id) }
        .onChange(of: model.currentTrack?.id) { lyrics.select(trackID: $0) }
        .tint(style.accent)
        .preferredColorScheme(.dark)
        .fileImporter(isPresented: $importing, allowedContentTypes: [.audio],
                      allowsMultipleSelection: true) { result in
            switch result {
            case .success(let urls):
                if !urls.isEmpty { model.importFiles(urls) }
            case .failure(let error):
                if !isPickerCancellation(error) { pickerProblem = error.localizedDescription }
            }
        }
        .sheet(item: $sheet) { page in
            Group {
                switch page {
                case .player: PlayerSheet(lyrics: lyrics, style: style)
                case .queue: QueueSheet(style: style)
                case .spotify: SpotifyLinkSheet()
                }
            }
            .environmentObject(model)
            .tint(style.accent)
            .preferredColorScheme(.dark)
            .modifier(PlaybackIssuePresenter(active: true, pickerProblem: $pickerProblem))
        }
        .modifier(PlaybackIssuePresenter(active: sheet == nil, pickerProblem: $pickerProblem))
    }
}

private enum RootSheet: String, Identifiable {
    case player, queue, spotify
    var id: String { rawValue }
}

@MainActor
private struct PlaybackIssuePresenter: ViewModifier {
    @EnvironmentObject private var model: AppModel
    let active: Bool
    @Binding var pickerProblem: String?

    func body(content: Content) -> some View {
        let message = pickerProblem ?? model.errorMessage
        let visible = Binding(get: { active && message != nil }, set: { show in
            if !show { pickerProblem = nil; model.errorMessage = nil }
        })
        content.alert(L("Rustify"), isPresented: visible) {
            Button(L("OK"), role: .cancel) {}
        } message: {
            Text(verbatim: message ?? "")
        }
    }
}

func isPickerCancellation(_ error: Error) -> Bool {
    let ns = error as NSError
    return ns.domain == NSCocoaErrorDomain && ns.code == NSUserCancelledError
}

/// Keep user-provided filenames and tags verbatim. Only app-owned interface strings go here.
func L(_ key: String) -> String {
    NSLocalizedString(key, tableName: "RustifyUI", bundle: .main, value: key, comment: "")
}

func listeningTime(_ seconds: Double) -> String {
    guard seconds.isFinite, seconds >= 0, seconds < Double(Int.max / 2) else { return "0:00" }
    let s = Int(seconds)
    return s < 3600 ? String(format: "%d:%02d", s / 60, s % 60) :
        String(format: "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60)
}

func safeTime(_ seconds: Double, duration: Double) -> Double {
    guard duration.isFinite, duration > 0, seconds.isFinite else { return 0 }
    return min(max(0, seconds), duration)
}

struct RustifySymbolButton: View {
    let symbol: String
    let label: String
    var tint: Color = .white
    var filled = false
    var identifier = ""
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: filled ? 25 : 18, weight: .semibold))
                .foregroundStyle(filled ? Color(white: 0.075) : tint)
                .frame(width: filled ? 62 : 44, height: filled ? 62 : 44)
                .background {
                    if filled { Circle().fill(tint) }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: label))
        .accessibilityIdentifier(identifier)
    }
}
