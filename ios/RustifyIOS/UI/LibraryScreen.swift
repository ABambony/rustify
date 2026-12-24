import SwiftUI

@MainActor
struct LibraryScreen: View {
    @EnvironmentObject private var model: AppModel
    let style: RustifyStyle
    @Binding var glass: Bool
    var onImport: () -> Void
    var onSpotify: () -> Void

    @State private var query = ""
    @State private var sort: LibrarySort = .library
    @State private var matches: [LocalTrack] = []
    @State private var removalCandidate: LocalTrack?
    @FocusState private var searching: Bool

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                header
                VStack(alignment: .leading, spacing: 12) {
                    HStack(alignment: .firstTextBaseline) {
                        Text(L("Your library"))
                            .font(.largeTitle.bold())
                            .accessibilityAddTraits(.isHeader)
                        Spacer(minLength: 6)
                        if model.tracks.count > 1 { sortMenu }
                    }
                    searchField
                }
                if model.tracks.isEmpty {
                    emptyState
                } else if matches.isEmpty {
                    noMatches
                } else {
                    trackList
                }
            }
            .padding(.horizontal, 20)
            .padding(.top, 8)
            .padding(.bottom, 24)
            .frame(maxWidth: 760)
            .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .onReceive(model.$tracks) { refresh($0) }
        .onChange(of: query) { _ in refresh(model.tracks) }
        .onChange(of: sort) { _ in refresh(model.tracks) }
        .confirmationDialog(L("Remove from Rustify?"), isPresented: Binding(
            get: { removalCandidate != nil },
            set: { if !$0 { removalCandidate = nil } }
        ), titleVisibility: .visible, presenting: removalCandidate) { track in
            Button(L("Remove app copy"), role: .destructive) { model.removeTrack(track) }
            Button(L("Cancel"), role: .cancel) {}
        } message: { track in
            Text(verbatim: String(format: L("Only Rustify’s copy of “%@” will be removed. The original stays in Files."), track.title))
        }
    }

    private var header: some View {
        HStack(spacing: 10) {
            BrandMark(color: style.accent).frame(width: 24, height: 25)
            Text(verbatim: "Rustify").font(.title3.weight(.heavy))
                .accessibilityAddTraits(.isHeader)
            Spacer()
            if model.isImporting {
                ProgressView().tint(style.accent).accessibilityLabel(Text(L("Importing audio")))
            }
            if !model.tracks.isEmpty {
                RustifySymbolButton(symbol: "plus", label: L("Import audio"), tint: style.accent,
                                    identifier: "library.import", action: onImport)
                    .disabled(model.isImporting)
            }
            Menu {
                Section {
                    Picker(L("Appearance"), selection: $glass) {
                        Text(L("Glass")).tag(true)
                        Text(L("Classic")).tag(false)
                    }
                }
                Button(action: onSpotify) { Label(L("Open Spotify link"), systemImage: "arrow.up.forward.app") }
            } label: {
                Image(systemName: "slider.horizontal.3")
                    .font(.system(size: 19, weight: .semibold))
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .tint(.white)
            .accessibilityLabel(Text(L("Appearance and links")))
            .accessibilityIdentifier("library.appearance")
        }
    }

    private var sortMenu: some View {
        Menu {
            Picker(L("Sort tracks"), selection: $sort) {
                ForEach(LibrarySort.allCases, id: \.self) { item in Text(item.title).tag(item) }
            }
        } label: {
            Image(systemName: "arrow.up.arrow.down")
                .frame(width: 44, height: 44)
        }
        .tint(style.accent)
        .accessibilityLabel(Text(L("Sort tracks")))
        .accessibilityValue(Text(verbatim: sort.title))
        .accessibilityIdentifier("library.sort")
    }

    private var searchField: some View {
        HStack(spacing: 10) {
            Image(systemName: "magnifyingglass").foregroundStyle(style.accent).accessibilityHidden(true)
            TextField(L("Search your library"), text: $query)
                .focused($searching)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
                .submitLabel(.search)
                .accessibilityIdentifier("library.search")
            if !query.isEmpty {
                RustifySymbolButton(symbol: "xmark.circle.fill", label: L("Clear search"),
                                    tint: .secondary, identifier: "library.clearSearch") { query = "" }
            }
        }
        .padding(.leading, 16).padding(.trailing, query.isEmpty ? 16 : 2)
        .frame(minHeight: 48)
        .background(RoundedRectangle(cornerRadius: style.glass ? 16 : 8, style: .continuous)
            .fill(Color.white.opacity(0.095)))
    }

    private var emptyState: some View {
        VStack(spacing: 14) {
            RecordMotif(style: style)
                .frame(width: 144, height: 144)
                .padding(.bottom, 2)
                .accessibilityHidden(true)
            Text(L("Make it your library"))
                .font(.title2.bold())
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("library.empty")
            Text(L("Add audio from Files. Rustify keeps a copy on this iPhone, ready to play offline."))
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 300)
            Button(action: onImport) {
                Label(L(model.isImporting ? "Importing audio" : "Import audio"),
                      systemImage: "folder.badge.plus")
                    .font(.headline)
                    .padding(.horizontal, 22).padding(.vertical, 13)
                    .foregroundStyle(Color(white: 0.07))
                    .background(Capsule().fill(style.accent))
            }
            .buttonStyle(.plain)
            .disabled(model.isImporting)
            .accessibilityIdentifier("library.import")
            .padding(.top, 4)
        }
        .padding(.top, 24)
        .frame(maxWidth: .infinity)
    }

    private var noMatches: some View {
        VStack(spacing: 10) {
            Image(systemName: "magnifyingglass").font(.title).foregroundStyle(style.accent)
                .accessibilityHidden(true)
            Text(L("No matching tracks")).font(.headline)
            Button(L("Clear search")) { query = "" }.frame(minHeight: 44)
        }
        .frame(maxWidth: .infinity).padding(.vertical, 28)
    }

    private var trackList: some View {
        LazyVStack(alignment: .leading, spacing: 2) {
            HStack {
                Text(L(query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "TRACKS" : "RESULTS"))
                    .font(.caption.weight(.semibold)).tracking(1.5)
                Text(verbatim: String(matches.count)).font(.caption.monospacedDigit())
                    .foregroundStyle(style.accent)
            }
            .foregroundStyle(.secondary).padding(.bottom, 5)
            .accessibilityAddTraits(.isHeader)
            .accessibilityIdentifier("library.tracks")

            ForEach(matches) { track in
                let current = model.currentTrack?.id == track.id
                HStack(spacing: 4) {
                    Button {
                        searching = false
                        model.play(track, in: matches)
                    } label: {
                        HStack(spacing: 12) {
                            TrackArtwork(track: track, style: style).frame(width: 48, height: 48)
                            VStack(alignment: .leading, spacing: 3) {
                                Text(verbatim: track.title)
                                    .font(.body.weight(.semibold))
                                    .foregroundStyle(current ? style.accent : .white)
                                    .lineLimit(2)
                                Text(verbatim: track.artist)
                                    .font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                            }
                            Spacer(minLength: 0)
                            if current {
                                Image(systemName: model.isPlaying ? "waveform" : "pause.fill")
                                    .font(.caption.weight(.semibold)).foregroundStyle(style.accent)
                                    .accessibilityHidden(true)
                            }
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text(verbatim: "\(track.title), \(track.artist)"))
                    .accessibilityValue(Text(current ? L("Current track") : ""))
                    .accessibilityHint(Text(L("Play this track")))
                    .accessibilityIdentifier("track.play.\(track.id.uuidString)")
                    Menu {
                        Button { model.enqueue(track) } label: {
                            Label(L("Add to queue"), systemImage: "text.badge.plus")
                        }
                        Button(role: .destructive) { removalCandidate = track } label: {
                            Label(L("Remove from library"), systemImage: "trash")
                        }
                    } label: {
                        Image(systemName: "ellipsis").frame(width: 44, height: 44)
                    }
                    .tint(.secondary)
                    .accessibilityLabel(Text(verbatim: String(format: L("Options for %@"), track.title)))
                    .accessibilityIdentifier("track.options.\(track.id.uuidString)")
                }
                .padding(.vertical, 5)
            }
        }
    }

    /// AV playback sends regular clock ticks. Only a change to the library, query or
    /// sort order should trigger a filter/sort of the collection.
    private func refresh(_ tracks: [LocalTrack]) {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let filtered = q.isEmpty ? tracks : tracks.filter { $0.matches(q) }
        guard sort != .library else { matches = filtered; return }
        matches = filtered.sorted { a, b in
            if sort == .artist {
                let c = a.artist.localizedStandardCompare(b.artist)
                if c != .orderedSame { return c == .orderedAscending }
            }
            let c = a.title.localizedStandardCompare(b.title)
            return c == .orderedSame ? a.id.uuidString < b.id.uuidString : c == .orderedAscending
        }
    }
}

private enum LibrarySort: CaseIterable, Hashable {
    case library, title, artist
    var title: String {
        switch self {
        case .library: return L("Library order")
        case .title: return L("Title")
        case .artist: return L("Artist")
        }
    }
}

private struct BrandMark: View {
    let color: Color
    var body: some View {
        GeometryReader { geo in
            let w = geo.size.width / 7
            HStack(spacing: w / 2) {
                ForEach(Array([0.34, 0.68, 1.0, 0.68, 0.34].enumerated()), id: \.offset) { _, scale in
                    Capsule().fill(color).frame(width: w, height: geo.size.height * CGFloat(scale))
                }
            }.frame(maxHeight: .infinity)
        }.accessibilityHidden(true)
    }
}

private struct RecordMotif: View {
    let style: RustifyStyle
    var body: some View {
        ZStack {
            Circle().fill(AngularGradient(colors: [style.panel, style.accent.opacity(0.44),
                Color(white: 0.065), style.panel, style.accent.opacity(0.26), style.panel],
                center: .center)).shadow(color: .black.opacity(0.2), radius: 12, y: 8)
            ForEach(0..<6, id: \.self) { ring in
                Circle().inset(by: CGFloat(ring * 6 + 4)).stroke(Color.white.opacity(0.11), lineWidth: 0.6)
            }
            Circle().fill(style.accent).frame(width: 45, height: 45)
            BrandMark(color: style.panel).frame(width: 20, height: 20)
        }
    }
}
