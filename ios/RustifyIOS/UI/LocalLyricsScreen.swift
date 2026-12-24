import SwiftUI
import UniformTypeIdentifiers

@MainActor
final class LocalLyricsSession: ObservableObject {
    @Published private(set) var trackID: UUID?
    @Published private(set) var document: LocalLyricsDocument?
    @Published private(set) var loading = false
    @Published var issue: String?
    private var request = UUID()
    private var job: Task<Void, Never>?

    func select(trackID id: UUID?) {
        guard trackID != id else { return }
        job?.cancel(); request = UUID()
        trackID = id; document = nil; issue = nil; loading = false
    }

    func load(_ url: URL, for id: UUID) {
        guard id == trackID else { return }
        job?.cancel()
        let token = UUID()
        request = token; loading = true; issue = nil
        job = Task { [weak self] in
            do {
                let parsed = try await LocalLyricsReader.shared.read(url)
                guard !Task.isCancelled, let self, self.request == token, self.trackID == id else { return }
                self.document = parsed
                self.loading = false
            } catch {
                guard !Task.isCancelled, let self, self.request == token, self.trackID == id else { return }
                self.issue = error.localizedDescription
                self.loading = false
            }
        }
    }
}

private actor LocalLyricsReader {
    static let shared = LocalLyricsReader()

    func read(_ url: URL) throws -> LocalLyricsDocument {
        let ext = url.pathExtension.lowercased()
        guard url.isFileURL, ["lrc", "txt"].contains(ext) else { throw LocalLyricsDocument.Problem.invalidType }
        try Task.checkCancellation()
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        var coordinationError: NSError?
        var result: Result<LocalLyricsDocument, Error>?
        NSFileCoordinator(filePresenter: nil).coordinate(readingItemAt: url, options: .withoutChanges, error: &coordinationError) { readable in
            result = Result {
                try Task.checkCancellation()
                let file = try FileHandle(forReadingFrom: readable)
                defer { try? file.close() }
                let bytes = try file.read(upToCount: LocalLyricsDocument.byteLimit + 1) ?? Data()
                try Task.checkCancellation()
                return try LocalLyricsDocument.parse(bytes, isLRC: ext == "lrc")
            }
        }
        if let coordinationError { throw coordinationError }
        guard let result else { throw CocoaError(.fileReadUnknown) }
        return try result.get()
    }
}

@MainActor
struct LocalLyricsScreen: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @ObservedObject var session: LocalLyricsSession
    let style: RustifyStyle
    @State private var picking = false
    @State private var pickingFor: UUID?
    @State private var follow = true

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let track = model.currentTrack {
                HStack(spacing: 12) {
                    TrackArtwork(track: track, style: style).frame(width: 44, height: 44)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(verbatim: track.title).font(.headline).lineLimit(2)
                        Text(verbatim: track.artist).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer()
                }.padding(.horizontal, 20).padding(.vertical, 10)

                if let doc = session.document, session.trackID == track.id {
                    lines(doc).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    VStack(spacing: 12) {
                        Image(systemName: "text.quote").font(.largeTitle).foregroundStyle(style.accent)
                            .accessibilityHidden(true)
                        Text(L("Read along")).font(.title2.bold())
                        Text(L("Choose a lyrics file for this track. Timed LRC follows playback; TXT displays as text."))
                            .font(.subheadline).multilineTextAlignment(.center).foregroundStyle(.secondary)
                            .frame(maxWidth: 290)
                        Button { pick(for: track.id) } label: { Label(L("Choose lyrics"), systemImage: "doc") }
                            .frame(minHeight: 44)
                            .disabled(session.loading)
                            .accessibilityIdentifier("lyrics.import")
                    }
                    .padding(20).frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                if session.loading {
                    ProgressView(L("Reading file")).padding(.horizontal, 20).padding(.vertical, 6)
                }
                if let issue = session.issue {
                    Text(verbatim: issue).font(.footnote).foregroundStyle(.primary)
                        .padding(.horizontal, 20).padding(.vertical, 6)
                        .accessibilityIdentifier("lyrics.error")
                }
            } else {
                Text(L("Nothing is playing")).foregroundStyle(.secondary).frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(style.backdrop.ignoresSafeArea())
        .navigationTitle(L("Lyrics"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .navigationBarTrailing) {
                if let id = model.currentTrack?.id, session.document != nil {
                    Menu {
                        Button { pick(for: id) } label: { Label(L("Choose lyrics"), systemImage: "doc") }
                        if session.document?.timed == true {
                            Toggle(L("Follow playback"), isOn: $follow)
                        }
                    } label: { Image(systemName: "ellipsis.circle") }
                    .accessibilityLabel(Text(L("Lyrics options")))
                }
            }
        }
        .fileImporter(isPresented: $picking,
                      allowedContentTypes: [.plainText, UTType(filenameExtension: "lrc") ?? .plainText]) { result in
            defer { pickingFor = nil }
            guard let id = pickingFor, id == model.currentTrack?.id else { return }
            switch result {
            case .success(let url): session.load(url, for: id)
            case .failure(let error):
                if !isPickerCancellation(error) { session.issue = error.localizedDescription }
            }
        }
    }

    private func pick(for id: UUID) { pickingFor = id; picking = true }

    private func lines(_ doc: LocalLyricsDocument) -> some View {
        let current = doc.activeIndex(at: model.position)
        let stamp = current.flatMap { doc.lines[$0].time }
        return ScrollViewReader { reader in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 10) {
                    ForEach(doc.lines) { line in
                        if let seconds = line.time {
                            Button { model.seek(to: seconds) } label: {
                                Text(verbatim: line.text).font(.title3.bold())
                                    .foregroundStyle(line.time == stamp ? style.accent : Color.primary.opacity(0.75))
                                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityValue(Text(verbatim: listeningTime(seconds)))
                            .accessibilityHint(Text(L("Jump to this line")))
                            .id(line.id)
                        } else {
                            Text(verbatim: line.text).font(.body)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .id(line.id)
                        }
                    }
                }.padding(.horizontal, 20).padding(.vertical, 16)
            }
            .onAppear { if follow, let current { reader.scrollTo(current, anchor: .center) } }
            .onChange(of: current) { id in
                guard follow, let id else { return }
                if reduceMotion { reader.scrollTo(id, anchor: .center) }
                else { withAnimation(.easeOut(duration: 0.2)) { reader.scrollTo(id, anchor: .center) } }
            }
            .onChange(of: follow) { yes in
                if yes, let current { reader.scrollTo(current, anchor: .center) }
            }
        }
    }
}
