import AVKit
import SwiftUI
import UIKit

struct Artwork: View {
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativeLayoutMetrics) private var metrics
    @Environment(\.nativeArtworkQuality) private var quality
    @Environment(\.displayScale) private var scale
    private let directURL: URL?
    private let imageSet: ImageSet?
    private let trackArtwork: Track.Artwork?
    let size: CGFloat
    var cornerRadius: CGFloat? = nil

    init(url: URL?, size: CGFloat, cornerRadius: CGFloat? = nil) {
        self.directURL = url; self.imageSet = nil; self.trackArtwork = nil
        self.size = size; self.cornerRadius = cornerRadius
    }

    init(art: ImageSet, size: CGFloat, cornerRadius: CGFloat? = nil) {
        self.directURL = nil; self.imageSet = art; self.trackArtwork = nil
        self.size = size; self.cornerRadius = cornerRadius
    }

    init(art: Track.Artwork, size: CGFloat, cornerRadius: CGFloat? = nil) {
        self.directURL = nil; self.imageSet = nil; self.trackArtwork = art
        self.size = size; self.cornerRadius = cornerRadius
    }

    private var url: URL? {
        let pixels = size * scale
        return imageSet?.preferredURL(quality: quality, targetPixels: pixels)
            ?? trackArtwork?.preferredURL(quality: quality, targetPixels: pixels) ?? directURL
    }

    var body: some View {
        AsyncImage(url: url) { image in
            image.resizable().scaledToFill()
        } placeholder: {
            Rectangle().fill(palette.elevatedSurface)
                .overlay { Image(systemName: "music.note").foregroundStyle(palette.muted) }
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: metrics.corner(cornerRadius ?? skin.artworkCorner(size, flat: palette.coverRadius), side: size)))
        .accessibilityHidden(true)
    }
}

struct CardTile: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativeLayoutMetrics) private var metrics
    @Environment(\.dynamicTypeSize) private var typeSize
    let card: Card
    var size: CGFloat = 158

    var body: some View {
        Group {
            if let track = card.track {
                Button { Task { await model.play(track) } } label: { content }
                    .buttonStyle(.plain)
            } else {
                NavigationLink(value: Route(kind: card.kind, uri: card.uri)) { content }
                    .buttonStyle(.plain)
            }
        }
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 7) {
            Artwork(art: card.art, size:size,cornerRadius:skin.artworkCorner(size,flat:3))
                .clipShape(card.round ? AnyShape(Circle()) : AnyShape(RoundedRectangle(cornerRadius:metrics.corner(skin.artworkCorner(size,flat:palette.coverRadius),side:size))))
            Text(card.title).font(.subheadline.weight(.semibold)).foregroundStyle(palette.text).lineLimit(typeSize.isAccessibilitySize ? nil : 2).fixedSize(horizontal: false, vertical: true)
            if !card.subtitle.isEmpty && card.subtitle.caseInsensitiveCompare("Spotify") != .orderedSame {
                Text(card.subtitle).font(.caption).foregroundStyle(palette.muted).lineLimit(typeSize.isAccessibilitySize ? nil : 2).fixedSize(horizontal: false, vertical: true)
            }
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

struct CardRow: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.nativeLayoutMetrics) private var metrics
    let card: Card

    var body: some View {
        Group {
            if let track = card.track {
                Button { Task { await model.play(track) } } label: { content }
            } else {
                NavigationLink(value: Route(kind: card.kind, uri: card.uri)) { content }
            }
        }
    }

    private var content: some View {
        HStack(spacing: 12) {
            Artwork(art: card.art, size: 48, cornerRadius: skin.artworkCorner(48, flat: 3))
                .clipShape(card.round || ["artist", "profile"].contains(card.kind) ?
                           AnyShape(Circle()) : AnyShape(RoundedRectangle(cornerRadius: metrics.corner(skin.artworkCorner(48, flat: 3), side: 48))))
            VStack(alignment: .leading, spacing: 3) {
                Text(card.title).font(.body.weight(.medium)).foregroundStyle(palette.text)
                    .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                let byline = card.subtitle.isEmpty ? card.kind.capitalized : card.subtitle
                if !byline.isEmpty {
                    Text(byline).font(.subheadline).foregroundStyle(palette.muted)
                        .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            Spacer(minLength: 0)
        }
        .frame(maxWidth: .infinity, minHeight: metrics.rowHeight ?? 54, alignment: .leading)
        .contentShape(Rectangle())
    }
}

struct GenreView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.nativePalette) private var palette
    let uri: String
    var isAuthor = false
    @State private var page: GenreData?
    @State private var loadError: String?

    var body: some View {
        ScrollView {
            if let page {
                LazyVStack(alignment: .leading, spacing: 24) {
                    if let subtitle = page.subtitle, !subtitle.isEmpty {
                        Text(subtitle).foregroundStyle(palette.muted).padding(.horizontal,16)
                    }
                    if let about = page.about, !about.isEmpty {
                        Text(about).foregroundStyle(palette.muted).padding(.horizontal,16)
                    }
                    ForEach(Array(page.shelves.enumerated()), id: \.offset) { _, shelf in
                        VStack(alignment: .leading, spacing: 8) {
                            HStack {
                                if !shelf.title.isEmpty { Text(shelf.title).font(.title2.bold()).accessibilityAddTraits(.isHeader) }
                                Spacer()
                                if let uri = shelf.uri, !uri.isEmpty, uri != self.uri,
                                   (shelf.total ?? 0) > shelf.cards.count + (shelf.tiles?.count ?? 0) || shelf.cut == true {
                                    NavigationLink(value:Route(kind:"genre",uri:uri,title:shelf.title)) {
                                        Text("See all").font(.subheadline.weight(.semibold)).foregroundStyle(palette.muted)
                                            .frame(minHeight:44)
                                    }.buttonStyle(.plain).accessibilityIdentifier("genre.more." + uri)
                                }
                            }.padding(.horizontal,16)
                            if let tiles = shelf.tiles, !tiles.isEmpty {
                                LazyVGrid(columns: typeSize.isAccessibilitySize ? [GridItem(.flexible())] :
                                    [GridItem(.adaptive(minimum:132),spacing:10)],spacing:10) {
                                    ForEach(tiles) { card in
                                        NavigationLink(value:Route(kind:card.kind,uri:card.uri,title:card.title)) {
                                            Text(card.title).font(.headline)
                                                .foregroundStyle(palette.categoryInk(for: card.uri, catalog: card.color))
                                                .padding(12).frame(maxWidth:.infinity,minHeight:78,alignment:.leading)
                                                .background(palette.categoryFill(for:card.uri,catalog:card.color),in:RoundedRectangle(cornerRadius:8))
                                        }.buttonStyle(.plain)
                                    }
                                }.padding(.horizontal,16)
                            }
                            if !shelf.cards.isEmpty {
                                if shelf.whole == true || typeSize.isAccessibilitySize {
                                    ForEach(shelf.cards) { card in CardRow(card:card).buttonStyle(.plain) }.padding(.horizontal,16)
                                } else {
                                    ScrollView(.horizontal) {
                                        LazyHStack(alignment:.top,spacing:14) {
                                            ForEach(shelf.cards) { card in CardTile(card:card).frame(width:158) }
                                        }.padding(.horizontal,16)
                                    }.scrollIndicators(.hidden)
                                }
                            }
                        }
                    }
                    if !page.more.isEmpty {
                        VStack(alignment:.leading,spacing:8) {
                            Text("More to explore").font(.title2.bold())
                            ForEach(page.more) { card in CardRow(card:card).buttonStyle(.plain) }
                        }.padding(.horizontal,16)
                    }
                    if page.cut == true {
                        Text("Some results could not load. Pull down to retry.").font(.caption).foregroundStyle(palette.muted).padding(.horizontal,16)
                    } else if page.shelves.isEmpty && page.more.isEmpty {
                        ContentUnavailableView("Nothing here yet",systemImage:"square.grid.2x2")
                    }
                }.padding(.vertical)
            } else if let loadError {
                ContentUnavailableView {
                    Label("Page unavailable",systemImage:"square.grid.2x2")
                } description: { Text(loadError) } actions: {
                    Button("Retry") { Task { await load() } }
                }
            } else { ProgressView().frame(maxWidth:.infinity,minHeight:300) }
        }
        .navigationTitle(page?.title ?? "Browse").nativeThemeScreen()
        .task(id:uri) { await load() }.refreshable { await load() }
    }

    private func load() async {
        do { let result = try await model.loadGenre(uri,isAuthor:isAuthor)
            if !Task.isCancelled { page = result; loadError = nil }
        } catch { if !Task.isCancelled { loadError = error.localizedDescription } }
    }
}

struct CatalogCollectionView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    let route: Route
    @State private var result: HomeData.Section?
    @State private var loadError: String?
    var body: some View {
        ScrollView {
            if let result {
                LazyVStack(alignment:.leading,spacing:5) {
                    if !result.subtitle.isEmpty {
                        Text(result.subtitle).font(.subheadline).foregroundStyle(palette.muted)
                    }
                    ForEach(Array(result.cards.enumerated()),id:\.offset) { _, card in
                        CardRow(card:card).buttonStyle(.plain)
                    }
                    if result.cut == true {
                        Text("Results are incomplete. Pull down to retry.").foregroundStyle(palette.muted).font(.caption)
                    }
                    if result.cards.isEmpty { ContentUnavailableView("Nothing here yet",systemImage:"music.note.list") }
                }.padding(16)
            } else if let loadError {
                ContentUnavailableView {
                    Label("Couldn’t load this list",systemImage:"wifi.exclamationmark")
                } description: { Text(loadError) } actions: {
                    Button("Retry") { Task { await load() } }
                }
            } else { ProgressView().frame(maxWidth:.infinity,minHeight:250) }
        }
        .navigationTitle(route.title ?? result?.title ?? "Browse")
        .nativeThemeScreen().task(id:route) { await load() }.refreshable { await load() }
    }
    @MainActor private func load() async {
        do { let fresh = try await model.loadCatalogCollection(route)
            guard !Task.isCancelled else { return }; result = fresh; loadError = nil
        } catch { if !Task.isCancelled { loadError = error.localizedDescription } }
    }
}

struct ProfileView: View {
    @Environment(\.nativePalette) private var palette
    @EnvironmentObject private var model: AppModel
    @Environment(\.dynamicTypeSize) private var typeSize
    let uri: String
    @State private var snapshot = ScopedProfileSnapshot()
    @State private var showEditName = false
    @State private var editingScope: ScopedProfileSnapshot.Scope?
    @State private var newName = ""

    private var scope: ScopedProfileSnapshot.Scope? {
        guard model.authenticated, !model.signOutPending,
              let viewer = model.currentUsername, !viewer.isEmpty else { return nil }
        return .init(viewer: viewer, uri: uri)
    }

    var body: some View {
        ScrollView {
            if let profile = snapshot.profile(for: scope) {
                LazyVStack(alignment: .leading, spacing: 18) {
                    let headerLayout = typeSize.isAccessibilitySize
                        ? AnyLayout(VStackLayout(alignment: .leading, spacing: 14))
                        : AnyLayout(HStackLayout(alignment: .top, spacing: 18))
                    headerLayout {
                        Artwork(art: profile.image, size: 108)
                            .clipShape(Circle())
                        VStack(alignment: .leading, spacing: 5) {
                            HStack {
                                Text(profile.name.isEmpty ? profile.username : profile.name)
                                    .font(.title2.bold())
                                    .fixedSize(horizontal: false, vertical: true)
                                if profile.isVerified {
                                    Image(systemName: "checkmark.seal.fill")
                                        .foregroundStyle(palette.accent)
                                        .accessibilityLabel("Verified")
                                }
                            }
                            Text("@\(profile.username)").foregroundStyle(palette.muted)
                            if !profile.pronouns.isEmpty { Text(profile.pronouns).foregroundStyle(palette.muted) }
                            profileFacts(profile)
                        }
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    if !profile.bio.isEmpty { Text(profile.bio) }
                    if !profile.location.isEmpty { Label(profile.location, systemImage: "mappin") }
                    if profile.username != model.currentUsername && profile.allowFollows {
                        Button(profile.isFollowing ? "Unfollow" : "Follow",
                               systemImage: profile.isFollowing ? "checkmark" : "plus") {
                            Task {
                                await model.follow(profile.uri, enabled: !profile.isFollowing)
                                await load()
                            }
                        }
                        .buttonStyle(CatalogActionStyle(emphasis: true))
                    } else if profile.isCurrentUser {
                        Button("Edit display name", systemImage: "pencil") {
                            editingScope = scope
                            newName = profile.name
                            showEditName = true
                        }
                        .buttonStyle(CatalogActionStyle(emphasis: false))
                        .disabled(profile.editNameDisabled)
                    }
                    if !profile.playlists.isEmpty {
                        Text("Public playlists").font(.title2.bold())
                        ForEach(profile.playlists) { CardRow(card: $0) }
                    }
                    if profile.canShowFollows && !profile.followersList.isEmpty {
                        Text("Followers").font(.title2.bold())
                        ForEach(profile.followersList) { CardRow(card: $0) }
                    }
                    if profile.canShowFollows && !profile.followingList.isEmpty {
                        Text("Following").font(.title2.bold())
                        ForEach(profile.followingList) { CardRow(card: $0) }
                    }
                    if !profile.recentArtists.isEmpty {
                        Text("Recently listened artists").font(.title2.bold())
                        ForEach(profile.recentArtists) { CardRow(card: $0) }
                    }
                    if !profile.topArtists.isEmpty {
                        Text("Top artists this month").font(.title2.bold())
                        ForEach(profile.topArtists) { CardRow(card: $0) }
                    }
                }
                .padding()
            } else if let loadError = snapshot.error(for: scope) {
                ContentUnavailableView("Profile unavailable", systemImage: "person.crop.circle",
                                       description: Text(loadError))
            } else { ProgressView().frame(maxWidth: .infinity, minHeight: 300) }
        }
        .navigationTitle("Profile")
        .navigationBarTitleDisplayMode(.inline)
        .nativeThemeScreen()
        .task(id: scope) { await load() }
        .refreshable { await load() }
        .onChange(of: scope) { _, _ in
            editingScope = nil
            showEditName = false
            newName = ""
        }
        .alert("Display name", isPresented: $showEditName) {
            TextField("Name", text: $newName)
            Button("Save") {
                guard let target = editingScope, target == scope,
                      snapshot.profile(for: target)?.isCurrentUser == true else { return }
                let proposed = newName
                Task {
                    guard target == scope else { return }
                    do { try await model.editProfileName(proposed); await load() }
                    catch { if target == scope { model.error = error.localizedDescription } }
                }
            }
            Button("Cancel", role: .cancel) {}
        }
    }

    private func profileFacts(_ profile: ProfileData) -> some View {
        var facts: [String] = []
        if profile.canShowFollows {
            facts.append(profile.followers == 1 ? "1 follower" : "\(profile.followers.formatted()) followers")
            facts.append("\(profile.following.formatted()) following")
        }
        if let count = profile.totalPublicPlaylists {
            facts.append(count == 1 ? "1 public playlist" : "\(count.formatted()) public playlists")
        }
        return Text(facts.joined(separator: " · "))
            .font(.caption).foregroundStyle(palette.muted)
            .fixedSize(horizontal: false, vertical: true)
    }

    private func load() async {
        guard !Task.isCancelled else { return }
        let target = scope
        guard let request = snapshot.begin(target), let target else { return }
        do {
            let fresh = try await model.loadProfile(target.uri)
            guard target == scope, !Task.isCancelled else { return }
            snapshot.succeed(fresh, request: request)
        } catch {
            guard target == scope, !Task.isCancelled else { return }
            snapshot.fail(error.localizedDescription, request: request)
        }
    }
}

// One neutral vocabulary for tertiary catalog actions, without forcing system glass onto the flat layout.
private struct CatalogActionStyle: ButtonStyle {
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    let emphasis: Bool
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(emphasis ? palette.onAccent : palette.text)
            .padding(.horizontal, 15)
            .frame(minHeight: 40)
            .background {
                if emphasis { Capsule().fill(palette.accent) }
                else if skin == .glass { Color.clear.nativeGlassPlate(Capsule()) }
                else { Capsule().strokeBorder(palette.muted.opacity(0.7), lineWidth: 1) }
            }
            .frame(minHeight: 44)
            .opacity(configuration.isPressed ? 0.72 : 1)
    }
}

private struct CatalogForm<Rows: View>: View {
    @Environment(\.nativeSkin) private var skin
    @ViewBuilder let rows: () -> Rows
    var body: some View {
        if skin == .glass {
            Form { rows().nativeThemeRows() }
        } else {
            List { rows().nativeThemeRows() }.listStyle(.plain)
        }
    }
}

struct TrackCreditsView: View {
    @Environment(\.nativePalette) private var palette
    @EnvironmentObject private var model: AppModel
    let uri: String
    @State private var credits: CreditsData?
    @State private var loadError: String?

    var body: some View {
        NavigationStack {
            CatalogForm {
                if let credits {
                    ForEach(credits.groups) { group in
                        Section(group.name) {
                            ForEach(Array(group.people.enumerated()), id: \.offset) { _, person in
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(person.name)
                                    if !person.role.isEmpty {
                                        Text(person.role).font(.caption).foregroundStyle(palette.muted)
                                    }
                                }
                            }
                        }
                    }
                    if !credits.sources.isEmpty {
                        Section("Sources") { ForEach(credits.sources, id: \.self) { Text($0) } }
                    }
                } else if let loadError {
                    ContentUnavailableView("Credits unavailable", systemImage: "person.2",
                                           description: Text(loadError))
                } else { ProgressView() }
            }
            .navigationTitle("Credits")
            .nativeThemeScreen()
        }
        .task(id: uri) {
            do { credits = try await model.loadCredits(uri); loadError = nil }
            catch { loadError = error.localizedDescription }
        }
    }
}

// Playback route/status errors stay in context instead of dismissing the active
// full-screen player through a root alert. The surrounding layout does not move.
struct NativePlaybackNotice: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin

    var body: some View {
        if let notice = model.playbackNotice, !notice.isEmpty {
            HStack(alignment: .center, spacing: 11) {
                Image(systemName: "info.circle").font(.title3).foregroundStyle(palette.muted)
                    .accessibilityHidden(true)
                Text(notice).font(.subheadline.weight(.medium)).foregroundStyle(palette.text)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("playback.notice")
                Button { model.dismissPlaybackNotice() } label: {
                    Image(systemName: "xmark").font(.subheadline.weight(.medium))
                        .foregroundStyle(palette.text).frame(width: 44, height: 44).contentShape(Rectangle())
                }
                .buttonStyle(.plain).accessibilityLabel("Dismiss playback message")
            }
            .padding(.leading, 14).padding(.trailing, 3).padding(.vertical, 4)
            .background {
                let shape = RoundedRectangle(cornerRadius: skin == .glass ? 16 : 8)
                if skin == .glass { Color.clear.nativeGlassPlate(shape) }
                else { shape.fill(palette.elevatedSurface) }
            }
            .overlay {
                RoundedRectangle(cornerRadius: skin == .glass ? 16 : 8)
                    .strokeBorder(palette.muted.opacity(0.35), lineWidth: 1).allowsHitTesting(false)
            }
            .padding(.horizontal, 16).padding(.top, 5)
            .accessibilityElement(children: .contain)
        }
    }
}

// Shared action surfaces are content-aware bottom sheets, not platform popovers.
// Native value pickers and explicit destructive confirmation dialogs remain native.
struct RustifyActionItem {
    let title: String
    var icon: String = ""
    var subtitle: String? = nil
    var selected = false
    var destructive = false
    var disabled = false
    var children: [RustifyActionItem]? = nil
    var shareURL: URL? = nil
    var action: (() -> Void)? = nil

    static func group(_ title: String, icon: String, items: [RustifyActionItem]) -> Self {
        Self(title: title, icon: icon, children: items)
    }

    static func share(_ url: URL) -> Self {
        Self(title: "Share", icon: "square.and.arrow.up", shareURL: url)
    }
}

struct RustifyMenuHeader {
    let title: String
    var subtitle: String? = nil
    var artwork: URL? = nil
    var symbol: String? = nil
}

struct RustifyActionMenu<Trigger: View>: View {
    let header: RustifyMenuHeader
    let items: [RustifyActionItem]
    @ViewBuilder let trigger: () -> Trigger
    @State private var presented = false

    var body: some View {
        Button { presented = true } label: { trigger() }
            .buttonStyle(.plain)
            .rustifyActionSheet(isPresented: $presented, header: header, items: items)
    }
}

extension View {
    func rustifyActionSheet(isPresented: Binding<Bool>, header: RustifyMenuHeader,
                            items: [RustifyActionItem]) -> some View {
        modifier(RustifyActionPresentation(presented: isPresented, header: header, items: items))
    }
}

private struct RustifyActionPresentation: ViewModifier {
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativePalette) private var palette
    @Environment(\.dynamicTypeSize) private var typeSize
    @Binding var presented: Bool
    let header: RustifyMenuHeader
    let items: [RustifyActionItem]
    @State private var deferred: (() -> Void)?

    func body(content: Content) -> some View {
        content.sheet(isPresented: $presented, onDismiss: {
            let action = deferred
            deferred = nil
            action?()
        }) {
            RustifyActionSheet(header: header, items: items) { action in
                deferred = action
                presented = false
            }
            .presentationDragIndicator(.visible)
            .presentationDetents(detents)
            .presentationContentInteraction(.scrolls)
            .presentationCornerRadius(skin == .glass ? 32 : 18)
            .presentationBackground(skin == .glass && !palette.prefersOpaqueMaterial ? AnyShapeStyle(.regularMaterial) : AnyShapeStyle(palette.elevatedSurface))
        }
    }

    private var detents: Set<PresentationDetent> {
        if typeSize.isAccessibilitySize || items.count > 7 {
            return [.large]
        }
        return [.height(max(244, CGFloat(items.count) * 54 + (header.artwork != nil || header.symbol != nil ? 112 : 86))), .large]
    }
}

private struct RustifyActionSheet: View {
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.accessibilityReduceTransparency) private var opaque
    let header: RustifyMenuHeader
    let items: [RustifyActionItem]
    let finish: ((() -> Void)?) -> Void
    // Nested choices replace the list on the same sheet, not a pile of detached popovers.
    @State private var pages: [RustifyActionItem] = []

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                if !pages.isEmpty {
                    Button { pages.removeLast() } label: {
                        Image(systemName: "chevron.backward")
                            .font(.body.weight(.semibold)).frame(width: 44, height: 44)
                    }.buttonStyle(.plain).accessibilityLabel("Previous menu")
                } else if header.artwork != nil {
                    Artwork(url: header.artwork, size: 48, cornerRadius: skin == .glass ? 9 : 4)
                } else if let symbol = header.symbol {
                    Image(systemName: symbol).font(.title2).foregroundStyle(palette.muted)
                        .frame(width: 44, height: 44)
                }
                VStack(alignment: .leading, spacing: 3) {
                    Text(pages.last?.title ?? header.title).font(.headline)
                        .fixedSize(horizontal: false, vertical: true).accessibilityAddTraits(.isHeader)
                    if pages.isEmpty, let subtitle = header.subtitle, !subtitle.isEmpty {
                        Text(subtitle).font(.subheadline).foregroundStyle(palette.muted)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                Spacer(minLength: 0)
                Button { finish(nil) } label: {
                    Image(systemName: "xmark").font(.system(size: 17, weight: .medium))
                        .frame(width: 44, height: 44)
                        .background { if skin == .glass { Color.clear.nativeGlassPlate(Circle()) } }
                }
                .buttonStyle(.plain).accessibilityLabel("Close menu")
                .accessibilityIdentifier("menu.close")
            }
            .padding(.horizontal, 16).padding(.top, 13).padding(.bottom, 13)
            Rectangle().fill(palette.muted.opacity(0.24)).frame(height: 1).accessibilityHidden(true)
            ScrollView {
                let visible = pages.last?.children ?? (pages.isEmpty ? items : [])
                if visible.isEmpty {
                    Text("No options available").font(.subheadline).foregroundStyle(palette.muted)
                        .frame(maxWidth: .infinity, alignment: .leading).padding(20)
                } else {
                    LazyVStack(spacing: 0) {
                        ForEach(Array(visible.enumerated()), id: \.offset) { _, item in
                            if let url = item.shareURL {
                                ShareLink(item: url) { row(item) }.buttonStyle(.plain)
                            } else {
                                Button(role: item.destructive ? .destructive : nil) {
                                    if item.children != nil { pages.append(item) }
                                    else { finish(item.action) }
                                } label: { row(item) }
                                .buttonStyle(.plain).disabled(item.disabled)
                                .opacity(item.disabled ? 0.46 : 1)
                                .accessibilityAddTraits(item.selected ? [.isSelected] : [])
                            }
                        }
                    }
                    .padding(.horizontal, skin == .glass ? 10 : 0)
                    .padding(.vertical, skin == .glass ? 5 : 8)
                }
            }
            .scrollIndicators(.hidden)
        }
        .foregroundStyle(palette.text)
        .background {
            if skin == .glass {
                if opaque || palette.prefersOpaqueMaterial { palette.elevatedSurface }
                else { palette.elevatedSurface.opacity(0.70) }
            } else { palette.elevatedSurface }
        }
        .accessibilityAction(.escape) { if pages.isEmpty { finish(nil) } else { pages.removeLast() } }
    }

    private func row(_ item: RustifyActionItem) -> some View {
        HStack(spacing: 14) {
            if !item.icon.isEmpty {
                Image(systemName: item.icon)
                    .font(.system(size: 21, weight: .regular))
                    .foregroundStyle(item.destructive ? palette.danger : palette.muted)
                    .frame(width: 32)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(item.title).font(.body.weight(item.selected ? .semibold : .regular))
                    .foregroundStyle(item.destructive ? palette.danger : (item.selected ? palette.accent : palette.text))
                    .fixedSize(horizontal: false, vertical: true)
                if let subtitle = item.subtitle {
                    Text(subtitle).font(.caption).foregroundStyle(palette.muted)
                }
            }
            Spacer(minLength: 0)
            if item.selected { Image(systemName: "checkmark").foregroundStyle(palette.accent).accessibilityHidden(true) }
            if item.children != nil { Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(palette.muted).accessibilityHidden(true) }
        }
        .padding(.horizontal, skin == .glass ? 13 : 19)
        .padding(.vertical, 9)
        .frame(maxWidth: .infinity, minHeight: 52, alignment: .leading)
        .background {
            if skin == .glass && item.selected {
                RoundedRectangle(cornerRadius: 12).fill(palette.text.opacity(0.10))
            }
        }
        .contentShape(Rectangle())
    }
}

struct TrackRow: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.nativeLayoutMetrics) private var metrics
    @Environment(\.nativeArtworkQuality) private var artworkQuality
    @Environment(\.displayScale) private var displayScale
    let track: Track
    var playlistRowActions: [RustifyActionItem] = []
    var indexLabel: String? = nil
    var canStart = true
    var representsUpcoming = false
    var occurrenceID: String? = nil
    var ambiguousCurrent = false
    var onSavedChanged: (() async -> Void)? = nil
    let action: () -> Void
    @State private var actionsPresented = false
    @State private var playlistPicker = false

    private var canShowActions: Bool { track.playable || track.uri.hasPrefix("spotify:track:") || track.uri.hasPrefix("spotify:episode:") || !playlistRowActions.isEmpty }
    private var isCurrent: Bool { !representsUpcoming && !ambiguousCurrent && model.player?.track?.uri == track.uri }

    var body: some View {
        HStack(spacing: 4) {
            rowButton
                .highPriorityGesture(LongPressGesture(minimumDuration: 0.48).onEnded { _ in
                    if canShowActions { actionsPresented = true }
                })
                .accessibilityAction(named: Text("Track options")) { if canShowActions { actionsPresented = true } }
            if canShowActions {
                Button { actionsPresented = true } label: {
                    Image(systemName: "ellipsis").font(.headline).foregroundStyle(palette.muted)
                        .frame(width: 44, height: 44).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Track options for \(track.title)")
                .accessibilityIdentifier("track.options." + (occurrenceID ?? track.uri))
            }
        }
        .frame(minHeight: metrics.rowHeight ?? 56)
        .rustifyActionSheet(isPresented: $actionsPresented, header: .init(title: track.title, subtitle: track.artistNames, artwork: track.preferredArtworkURL(quality: artworkQuality, targetPixels: 52 * displayScale)), items: trackActions)
        .sheet(isPresented:$playlistPicker) { PlaylistPickerView(track:track) }
    }

    private var rowButton: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                if let indexLabel {
                    Group {
                        if isCurrent && model.player?.playing == true {
                            Image(systemName: "waveform").foregroundStyle(palette.play)
                        } else {
                            Text(indexLabel).font(.body.monospacedDigit()).foregroundStyle(isCurrent ? palette.play : palette.muted)
                        }
                    }
                    .frame(width: 28).accessibilityHidden(true)
                } else {
                    Artwork(art: track.art, size: typeSize.isAccessibilitySize ? 44 : 48,
                            cornerRadius: skin.artworkCorner(typeSize.isAccessibilitySize ? 44 : 48, flat: 3))
                }
                VStack(alignment: .leading, spacing: 3) {
                    Text(track.title)
                        .font(.body.weight(.medium))
                        .foregroundStyle(isCurrent ? palette.play : palette.text)
                        .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                    HStack(alignment: .firstTextBaseline, spacing: 5) {
                        if isCurrent && indexLabel == nil && model.player?.playing == true {
                            Image(systemName: "waveform").font(.caption2.weight(.bold))
                                .foregroundStyle(palette.play).accessibilityLabel("Playing")
                        }
                        if track.explicit {
                            Text("E")
                                .font(.caption2.bold())
                                .foregroundStyle(palette.text)
                                .padding(.horizontal, 3)
                                .background(palette.muted.opacity(0.22), in: RoundedRectangle(cornerRadius: 2))
                                .accessibilityLabel("Explicit")
                        }
                        if !track.artistNames.isEmpty {
                            Text(track.artistNames)
                                .font(.subheadline)
                                .foregroundStyle(palette.muted)
                                .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                        }
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(minHeight: 52)
            .contentShape(Rectangle())
            .accessibilityElement(children: .combine)
        }
        .buttonStyle(.plain)
        .disabled(!track.playable || !canStart)
    }

    private var trackActions: [RustifyActionItem] {
        var items: [RustifyActionItem] = []
        if track.uri.hasPrefix("spotify:track:") {
            let saved = model.savedURIs.contains(track.uri)
            items.append(.init(title: saved ? "Remove from Liked Songs" : "Add to Liked Songs", icon: saved ? "checkmark.circle" : "heart") { Task { if await model.setSaved(track.uri,saving:!saved) { await onSavedChanged?() } } })
            items.append(.init(title:"Add to playlist",icon:"plus.circle") { playlistPicker = true })
        }
        if track.playable {
            items.append(.init(title: "Play next", icon: "text.line.first.and.arrowtriangle.forward",
                               disabled: model.player?.isRemotePlayback == true) { Task { await model.queueNext(track) } })
            items.append(.init(title: "Add to queue", icon: "text.badge.plus",
                               disabled: model.player?.isRemotePlayback == true && (model.player?.remoteControlsAvailable != true || !(track.uri.hasPrefix("spotify:track:") || track.uri.hasPrefix("spotify:episode:")))) {
                Task { await model.queueAdd(track) }
            })
        }
        if track.uri.hasPrefix("spotify:track:") {
            if model.canUseProviderDownloads {
                let offline = model.isSavedOffline(track.uri)
                items.append(.init(title:offline ? "Remove download" : "Download",icon:offline ? "trash" : "arrow.down.circle",destructive:offline) {
                    Task { if offline { await model.removeDownload(track.uri) } else { await model.download(track) } }
                })
            }
            if let url = catalogShareURL(track.uri) { items.append(.share(url)) }
        }
        if track.uri.hasPrefix("spotify:episode:") {
            let saved = model.savedURIs.contains(track.uri)
            items.append(.init(title: saved ? "Remove from Your Episodes" : "Save to Your Episodes", icon: saved ? "checkmark.circle" : "plus.circle") {
                Task { if await model.setSaved(track.uri,saving:!saved) { await onSavedChanged?() } }
            })
            items.append(.init(title:"Add to playlist",icon:"plus.circle") { playlistPicker = true })
            if let url = catalogShareURL(track.uri) { items.append(.share(url)) }
        }
        items += playlistRowActions
        return items
    }
}

private struct PlaylistPickerView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.dismiss) private var dismiss
    let track: Track
    @State private var path: [String] = []
    @State private var folders: [String:String] = [:]
    @State private var query = ""
    @State private var busy = false
    @State private var failure: String?
    var body: some View {
        let folder = path.last
        let data = model.libraryData(folderURI:folder)
        return NavigationStack {
            ScrollView {
                LazyVStack(alignment:.leading,spacing:5) {
                    if let failure { Text(failure).font(.caption).foregroundStyle(palette.muted) }
                    if !path.isEmpty {
                        Button {
                            path.removeLast(); query = ""
                        } label: { Label("Previous folder",systemImage:"chevron.left").frame(minHeight:44) }.buttonStyle(.plain)
                    }
                    ForEach((data?.items ?? []).filter {
                        ["playlist","library_folder"].contains($0.kind) &&
                        (query.isEmpty || $0.kind == "library_folder" || $0.title.localizedCaseInsensitiveContains(query))
                    }) { item in
                        Button {
                            if item.kind == "library_folder" {
                                folders[item.uri] = item.title
                                path.append(item.uri); query = ""
                            } else {
                                Task {
                                    guard !busy else { return }
                                    busy = true; failure = nil
                                    defer { busy = false }
                                    do { try await model.addToPlaylist(track,playlistURI:item.uri); dismiss() }
                                    catch { failure = error.localizedDescription }
                                }
                            }
                        } label: {
                            HStack(spacing:12) {
                                if item.kind == "library_folder" {
                                    Image(systemName:"folder.fill").font(.title3).frame(width:48,height:48).foregroundStyle(palette.muted)
                                } else { Artwork(art:item.art,size:48) }
                                VStack(alignment:.leading,spacing:3) {
                                    Text(item.title).font(.body.weight(.medium))
                                    if !item.subtitle.isEmpty { Text(item.subtitle).font(.caption).foregroundStyle(palette.muted) }
                                }
                                Spacer()
                                Image(systemName:item.kind == "library_folder" ? "chevron.right" : "plus")
                            }.frame(minHeight:54).contentShape(Rectangle())
                        }.buttonStyle(.plain).disabled(busy)
                        .accessibilityIdentifier("playlist.picker." + item.uri)
                    }
                    if data?.nextOffset != nil {
                        Button("Load more",systemImage:"arrow.down") { Task { await model.loadLibrary(folderURI:folder,more:true) } }
                            .frame(minHeight:44)
                    }
                    if data == nil && !model.libraryLoading.contains(folder ?? "") {
                        Button("Retry") { Task { await model.loadLibrary(folderURI:folder) } }.frame(minHeight:44)
                    } else if model.libraryLoading.contains(folder ?? "") { ProgressView() }
                    else if (data?.items ?? []).allSatisfy({ !["playlist","library_folder"].contains($0.kind) }) {
                        Text("No playlists or folders here").foregroundStyle(palette.muted)
                    }
                }.padding(.horizontal,16)
            }
            .searchable(text:$query,prompt:"Find a playlist")
            .navigationTitle(folder.flatMap { folders[$0] } ?? "Add to playlist")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement:.cancellationAction) { Button("Cancel") { dismiss() }.disabled(busy) } }
            .nativeThemeScreen()
            .task(id:folder) {
                if model.libraryData(folderURI:folder) == nil { await model.loadLibrary(folderURI:folder) }
            }
        }
    }
}

struct DetailView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.nativeLayoutMetrics) private var metrics
    @Environment(\.nativeArtworkQuality) private var artworkQuality
    @Environment(\.displayScale) private var displayScale
    let route: Route
    @State private var page: DetailPage?
    @State private var loadError: String?
    @State private var extraTracks: [Track] = []
    @State private var extraEpisodes: [EpisodeMetadata] = []
    @State private var oldest = false
    @State private var pageGeneration = UUID()
    @State private var moods: [LikedMoods.Mood] = []
    @State private var selectedMood: String?
    @State private var moodLoading = false
    @State private var moodMessage: String?
    @State private var playlistMutation = false
    @State private var nextOffset: UInt64?
    @State private var loadingMore = false
    @State private var showMix = false
    @State private var showCredits = false
    @State private var showPlaylistSettings = false
    @State private var searching = false
    @State private var trackQuery = ""
    @State private var trackOrder = "original"
    @State private var collapsed = false
    @FocusState private var findFocused: Bool

    private struct CatalogOccurrence: Identifiable {
        let offset: Int
        let element: Track
        let uid: String?
        let duplicateURI: Bool
        var id: String { uid.map { "uid:" + $0 } ?? "row:\(offset):" + element.uri }
    }

    private var displayedRows: [CatalogOccurrence] {
        let source = (page?.tracks ?? []) + extraTracks
        let uriCounts = source.reduce(into:[String:Int]()) { $0[$1.uri,default:0] += 1 }
        let uidCounts = (page?.uids ?? []).reduce(into:[String:Int]()) { $0[$1,default:0] += 1 }
        let alignedUIDs = page?.uids?.count == page?.tracks.count ? page?.uids : nil
        var rows = source.enumerated().map { index, track in
            let raw = alignedUIDs?.indices.contains(index) == true ? alignedUIDs?[index] : nil
            let uid = raw.flatMap { !$0.isEmpty && uidCounts[$0] == 1 ? $0 : nil }
            return CatalogOccurrence(offset:index,element:track,uid:uid,duplicateURI:(uriCounts[track.uri] ?? 0) > 1)
        }
        if let selectedMood, let mood = moods.first(where: { $0.id == selectedMood }) {
            let accepted = Set(mood.uris)
            rows = rows.filter { accepted.contains($0.element.uri) }
        }
        if !term.isEmpty { rows = rows.filter { ($0.element.title + " " + $0.element.artistNames).localizedCaseInsensitiveContains(term) } }
        switch trackOrder {
        case "title": return rows.sorted {
            let c = $0.element.title.localizedStandardCompare($1.element.title)
            return c == .orderedSame ? $0.offset < $1.offset : c == .orderedAscending
        }
        case "artist": return rows.sorted {
            let c = $0.element.artistNames.localizedStandardCompare($1.element.artistNames)
            return c == .orderedSame ? $0.offset < $1.offset : c == .orderedAscending
        }
        default: return rows
        }
    }

    private var isExplicitOrder: Bool { selectedMood != nil || !term.isEmpty || trackOrder != "original" }
    private var isShow: Bool { ["podcast","audiobook"].contains(route.kind) }
    private var episodes: [EpisodeMetadata] { (page?.episodes ?? []) + extraEpisodes }
    private func resumePosition(_ track: Track) -> UInt64? {
        guard let episode = episodes.first(where: { $0.uri == track.uri }), !episode.finished,
              episode.playedMs > 0, episode.playedMs < track.durationMs else { return nil }
        return episode.playedMs
    }

    private var term: String { trackQuery.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var isCollection: Bool { ["playlist", "liked_songs", "album"].contains(route.kind) }
    private var canDownload: Bool { model.canUseProviderDownloads && (isCollection || route.kind == "track") }
    private var kindLabel: String {
        switch route.kind {
        case "liked_songs", "playlist": return "Playlist"
        case "album": return "Album"
        case "artist": return "Artist"
        case "track": return "Song"
        case "podcast": return "Podcast"
        case "audiobook": return "Audiobook"
        case "episode": return "Episode"
        default: return ""
        }
    }

    var body: some View {
        GeometryReader { geometry in
            let topInset = geometry.safeAreaInsets.top
            ZStack(alignment: .top) {
                ScrollView {
                    if let page {
                        let rows = displayedRows
                        let tracks = rows.map(\.element)
                        LazyVStack(alignment: .leading, spacing: 0) {
                            hero(page, width: geometry.size.width, height: geometry.size.height, topInset: topInset)
                            if let loadError {
                                VStack(alignment:.leading,spacing:4) {
                                    Text("Could not refresh this page").font(.subheadline.bold())
                                    Text(loadError).font(.caption).foregroundStyle(palette.muted)
                                    Button("Retry") { Task { await reload() } }.frame(minHeight:44)
                                }.padding(.horizontal,16)
                            }
                            actionStrip(page, tracks: tracks)
                                .padding(.horizontal, 16)
                                .padding(.bottom, 4)
                            if searching { findBar.padding(.horizontal, 16).padding(.vertical, 4) }
                            if route.kind == "liked_songs", page.offline != true, !page.tracks.isEmpty { moodFilters(page).padding(.horizontal,16) }
                            if isShow { episodeControls.padding(.horizontal,16) }
                            trackList(page, rows: rows).padding(.horizontal, 16)
                            catalogExtras(page).padding(.horizontal, 16)
                        }
                        .padding(.bottom, 28)
                    } else if let loadError {
                        ContentUnavailableView {
                            Label("Couldn’t open this page", systemImage: "wifi.exclamationmark")
                        } description: { Text(loadError) } actions: {
                            Button("Try again") { Task { await reload() } }
                        }
                        .padding(.top, 96)
                    } else {
                        ProgressView().frame(maxWidth: .infinity, minHeight: 310)
                    }
                }
                .onScrollGeometryChange(for: Bool.self) { geo in
                    geo.contentOffset.y + geo.contentInsets.top > 110
                } action: { _, value in collapsed = value }
                .scrollDismissesKeyboard(.interactively)
                .refreshable { await reload() }
                if route.kind == "artist", page?.art.url != nil, !collapsed {
                    LinearGradient(colors: [palette.chromeBackground.opacity(0.62), .clear],
                                   startPoint: .top, endPoint: .bottom)
                        .frame(height: topInset + 44).allowsHitTesting(false).accessibilityHidden(true)
                }
                backBar
                    .padding(.top, topInset)
                    .background { if collapsed { palette.chromeBackground } }
            }
            // The hero paints through the status bar; only its content and the
            // navigation controls take the top inset, keeping their positions unchanged.
            .ignoresSafeArea(.container, edges: .top)
        }
        .nativeThemeScreen()
        .toolbar(.hidden, for: .navigationBar)
        .task(id: route) {
            trackQuery = ""; trackOrder = "original"; searching = false; collapsed = false
            oldest = isShow && model.episodeOldestPreference(route.uri,defaultValue:route.kind == "podcast")
            page = nil; nextOffset = nil; extraTracks = []; extraEpisodes = []
            moods = []; selectedMood = nil; moodMessage = nil
            await reload()
        }
        .sheet(isPresented: $showMix) { if let page { MixSettingsView(page: page) } }
        .sheet(isPresented: $showCredits) { TrackCreditsView(uri: route.uri) }
        .sheet(isPresented: $showPlaylistSettings, onDismiss: {
            if page != nil { Task { await reload() } }
        }) { if let page { PlaylistSettingsView(page: page) { dismiss() } } }
    }

    private var backBar: some View {
        ZStack {
            if collapsed, let title = page?.title {
                Text(title).font(.subheadline.bold()).foregroundStyle(palette.text).lineLimit(1)
                    .padding(.horizontal, 60)
            }
            HStack {
                Button { dismiss() } label: {
                    Image(systemName: "chevron.backward")
                        .font(.system(size: 20, weight: .semibold))
                        .foregroundStyle(palette.text)
                        .frame(width: 44, height: 44)
                        .background {
                            if skin == .glass {
                                Color.clear.nativeGlassPlate(Circle())
                            } else if route.kind == "artist" && !collapsed {
                                Circle().fill(palette.chromeBackground.opacity(0.88)).padding(3)
                            }
                        }
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Back")
                Spacer()
            }
            .padding(.horizontal, 8)
        }
        .frame(maxWidth: .infinity, minHeight: 46)
        .background { if collapsed { palette.chromeBackground.ignoresSafeArea(edges: .top) } }
    }

    @ViewBuilder private func hero(_ page: DetailPage, width: CGFloat, height: CGFloat, topInset: CGFloat) -> some View {
        let landscape = width > height && width > 520 && !typeSize.isAccessibilitySize
        if route.kind == "liked_songs", !landscape {
            meta(page)
                .padding(.horizontal, 16).padding(.top, 97 + topInset).padding(.bottom, 8)
                .background { ArtworkTintSurface(url: page.art.preferredURL(quality: artworkQuality, targetPixels: width * displayScale), style: .hero) }
        } else if route.kind == "artist", page.art.url != nil, !landscape {
            VStack(alignment: .leading, spacing: 0) {
                GeometryReader { box in
                    AsyncImage(url: page.art.preferredURL(quality: artworkQuality, targetPixels: width * displayScale)) { image in
                        image.resizable().scaledToFill()
                    } placeholder: { palette.elevatedSurface }
                    .frame(width: box.size.width, height: box.size.height)
                    .clipped()
                    .accessibilityHidden(true)
                }
                .frame(height: min(width * 0.64, 320) + topInset)
                .overlay(alignment: .bottom) {
                    LinearGradient(colors: [.clear, palette.chromeBackground], startPoint: .top, endPoint: .bottom)
                        .frame(height: 55).allowsHitTesting(false)
                }
                meta(page).padding(.horizontal, 16).padding(.top, 4)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.bottom, 6)
            .background(palette.chromeBackground)
        } else {
            let layout = landscape ? AnyLayout(HStackLayout(alignment: .center, spacing: 24)) :
                                     AnyLayout(VStackLayout(alignment: .leading, spacing: 17))
            let side = min(width - 32, (landscape ? min(146, max(84,height*0.43)) : min(254,width*0.55)) * metrics.coverScale)
            layout {
                if route.kind != "artist" || page.art.url != nil {
                    Artwork(art: page.art, size: side, cornerRadius: skin == .glass ? 10 : 3)
                        .clipShape(route.kind == "artist" ? AnyShape(Circle()) :
                                   AnyShape(RoundedRectangle(cornerRadius: metrics.corner(skin == .glass ? 10 : 3,side:side))))
                        .shadow(color: .black.opacity(0.2), radius: 10, y: 5)
                        .frame(maxWidth: landscape ? nil : .infinity)
                }
                meta(page)
            }
            .padding(.horizontal, 16)
            .padding(.top, (landscape ? 45 : 52) + topInset)
            .padding(.bottom, 7)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background { ArtworkTintSurface(url: page.art.preferredURL(quality: artworkQuality, targetPixels: width * displayScale), style: .hero).allowsHitTesting(false) }
        }
    }

    private func meta(_ page: DetailPage) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(page.title).font(.largeTitle.weight(.heavy)).foregroundStyle(palette.text)
                .fixedSize(horizontal: false, vertical: true).accessibilityAddTraits(.isHeader)
            if let description = page.description, !description.isEmpty, description != page.subtitle {
                Text(description).font(.subheadline).foregroundStyle(palette.muted)
                    .lineLimit(typeSize.isAccessibilitySize ? nil : 3)
            }
            if route.kind != "artist", !page.subtitle.isEmpty {
                Text(page.subtitle).font(.subheadline.weight(.semibold)).foregroundStyle(palette.text)
                    .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
            }
            if !kindLabel.isEmpty && route.kind != "artist" {
                Text(collectionSummary(page)).font(.caption).foregroundStyle(palette.muted)
            }
            if page.offline == true {
                Label("Downloaded copy",systemImage:"arrow.down.circle").font(.caption).foregroundStyle(palette.muted)
            }
            if let madeFor = page.madeFor, !madeFor.isEmpty {
                Text("Made for " + madeFor).font(.caption).foregroundStyle(palette.muted)
            }
            if let rating = page.rating {
                Label(String(format:"%.1f · %llu ratings",rating.value,rating.count),systemImage:"star.fill")
                    .font(.caption).foregroundStyle(palette.muted)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func collectionSummary(_ page: DetailPage) -> String {
        if isShow, let total = page.totalTracks { return kindLabel + " · " + "\(total) " + (route.kind == "audiobook" ? "chapters" : "episodes") }
        guard isCollection, !page.tracks.isEmpty else { return kindLabel }
        let n = page.totalTracks ?? UInt64(page.tracks.count)
        let unit = page.virtualKind == "your_episodes" ? (n == 1 ? "episode" : "episodes") : (n == 1 ? "song" : "songs")
        let scope = page.totalTracks == nil && page.nextOffset != nil ? " loaded" : ""
        var parts = [kindLabel, "\(n.formatted()) \(unit)\(scope)"]
        if let duration = page.completeDurationMs {
            let m = duration / 60_000
            if m >= 60 { parts.append("\(m / 60) hr \(m % 60) min") }
            else if m > 0 { parts.append("\(m) min") }
        }
        return parts.joined(separator: " · ")
    }

    private func actionStrip(_ page: DetailPage, tracks: [Track]) -> some View {
        let first = tracks.firstIndex(where: \.playable)
        let playbackURI = isExplicitOrder ? "rustify:filtered:" + page.uri : page.uri
        let same = !isExplicitOrder && model.player?.contextUri == playbackURI && model.player?.track != nil
        let playing = same && model.player?.playing == true
        return HStack(spacing: 0) {
            if route.kind != "liked_songs" && page.virtualKind == nil && page.offline != true {
                let saved = model.savedURIs.contains(page.uri)
                actionIcon(saved ? "checkmark.circle.fill" : "plus.circle",
                           label:saved ? "Remove from Library" : "Save to Library",active:saved) {
                    Task { await model.setSaved(page.uri,saving:!saved) }
                }
            }
            if canDownload {
                let saved = model.isSavedOffline(page.uri)
                actionIcon(saved ? "arrow.down.circle.fill" : "arrow.down.circle",
                           label: saved ? "Remove download" : "Download", active: saved) {
                    Task { if saved { await model.removeDownload(page.uri) } else { await model.download(page) } }
                }
            }
            RustifyActionMenu(header: .init(title: page.title, subtitle: page.subtitle, artwork: page.art.preferredURL(quality: artworkQuality, targetPixels: 52 * displayScale)), items: detailMenu(page, tracks: tracks)) {
                Image(systemName: "ellipsis").font(.system(size: 22, weight: .medium))
                    .foregroundStyle(palette.muted).frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Actions")
            .accessibilityIdentifier("detail.more")
            Spacer(minLength: 2)
            if first != nil {
                if !isShow && route.kind != "episode" && tracks.count > 1 {
                    actionIcon("shuffle",label:model.player?.shuffle == true ? "Shuffle on" : "Shuffle off",
                        active:model.player?.shuffle == true) { Task { await model.send("shuffle") } }
                        .disabled(model.player?.permitsShuffle == false)
                        .opacity(model.player?.permitsShuffle == false ? 0.38 : 1)
                }
                Button {
                    if same { Task { await model.send("toggle_pause") } }
                    else if let first { Task { await model.play(page,from:first,tracks:tracks,explicitOrder:isExplicitOrder,startPositionMs:resumePosition(tracks[first])) } }
                } label: {
                    Image(systemName: playing ? "pause.fill" : "play.fill")
                        .font(.system(size: 22, weight: .semibold))
                        .offset(x: playing ? 0 : 1)
                        .foregroundStyle(palette.onPlay).frame(width: 54, height: 54)
                        .background(palette.play, in: Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(playing ? "Pause" : "Play")
                .accessibilityIdentifier("detail.play")
                .disabled(same && model.player?.permitsToggle == false)
                .opacity(same && model.player?.permitsToggle == false ? 0.38 : 1)
                .padding(.leading, 5)
            }
        }
        .frame(minHeight: 60)
    }

    private func actionIcon(_ symbol: String, label: String, active: Bool = false,
                            action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 23, weight: .regular))
                .foregroundStyle(active ? palette.play : palette.muted)
                .frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .buttonStyle(.plain).accessibilityLabel(label)
    }

    private func detailMenu(_ page: DetailPage, tracks: [Track]) -> [RustifyActionItem] {
        var items: [RustifyActionItem] = []
        if !tracks.isEmpty {
            items.append(.init(title: "Find in list", icon: "magnifyingglass") { searching = true; findFocused = true })
            if !isShow {
                items.append(.group("Sort", icon: "arrow.up.arrow.down", items: [
                    .init(title: "Original order", selected: trackOrder == "original") { trackOrder = "original" },
                    .init(title: "Title", selected: trackOrder == "title") { trackOrder = "title" },
                    .init(title: "Artist", selected: trackOrder == "artist") { trackOrder = "artist" }
                ]))
            }
        }
        if isCollection { items.append(.init(title: "Mix transitions", icon: "waveform.path") { showMix = true }) }
        if ownsPlaylist(page) { items.append(.init(title: "Edit playlist", icon: "pencil") { showPlaylistSettings = true }) }
        if route.kind == "track" { items.append(.init(title: "Credits", icon: "person.2") { showCredits = true }) }
        if route.kind == "artist" {
            items.append(.init(title: model.blockedArtistURIs.contains(page.uri) ? "Unblock artist" : "Block artist", icon: "hand.raised") { Task { await model.toggleBlockedArtist(page.uri) } })
        }
        if canDownload {
            let saved = model.isSavedOffline(page.uri)
            items.append(.init(title: saved ? "Remove download" : "Download", icon: "arrow.down.circle", destructive: saved) {
                Task { if saved { await model.removeDownload(page.uri) } else { await model.download(page) } }
            })
        }
        if let link = catalogShareURL(page.uri) { items.append(.share(link)) }
        return items
    }

    private var findBar: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").foregroundStyle(palette.muted)
            TextField("Find in this list", text: $trackQuery)
                .focused($findFocused).submitLabel(.search)
                .accessibilityLabel("Find in this list")
            Button {
                trackQuery = ""; searching = false; findFocused = false
            } label: { Image(systemName: "xmark").frame(width: 44, height: 44) }
            .buttonStyle(.plain).accessibilityLabel("Close find")
        }
        .padding(.leading, 12)
        .background(palette.elevatedSurface, in: RoundedRectangle(cornerRadius: 6))
    }

    private func moodFilters(_ page: DetailPage) -> some View {
        VStack(alignment:.leading,spacing:5) {
            if moods.isEmpty {
                if let moodMessage { Text(moodMessage).font(.caption).foregroundStyle(palette.muted) }
                Button(moodLoading ? "Loading mood filters…" : "Explore moods",systemImage:"line.3.horizontal.decrease.circle") {
                    Task {
                        guard !moodLoading else { return }
                        moodLoading = true; moodMessage = nil
                        let token = pageGeneration
                        defer { moodLoading = false }
                        do {
                            let data = try await model.likedMoods(page.tracks)
                            guard token == pageGeneration else { return }
                            moods = data.moods
                            if moods.isEmpty { moodMessage = "No mood filters available for these songs." }
                        } catch { if token == pageGeneration && !(error is CancellationError) { moodMessage = error.localizedDescription } }
                    }
                }.frame(minHeight:44).disabled(moodLoading).accessibilityIdentifier("liked.moods.load")
            } else {
                ScrollView(.horizontal) {
                    HStack(spacing:7) {
                        Button("All") { selectedMood = nil }
                            .buttonStyle(.bordered).tint(selectedMood == nil ? palette.accent : palette.muted)
                        ForEach(moods) { mood in
                            Button(mood.title) { selectedMood = mood.id }
                                .buttonStyle(.bordered).tint(selectedMood == mood.id ? palette.accent : palette.muted)
                                .accessibilityAddTraits(selectedMood == mood.id ? .isSelected : [])
                                .accessibilityIdentifier("liked.mood." + mood.query)
                        }
                    }
                }.scrollIndicators(.hidden)
            }
        }
    }

    private var episodeControls: some View {
        HStack {
            Text(route.kind == "audiobook" ? "Chapters" : "Episodes").font(.title2.bold()).accessibilityAddTraits(.isHeader)
            Spacer()
            if route.kind == "podcast" {
            RustifyActionMenu(header:.init(title:"Episode order"),items:[
                .init(title:"Newest first",selected:!oldest) { changeEpisodeOrder(false) },
                .init(title:"Oldest first",selected:oldest) { changeEpisodeOrder(true) }
            ]) { Label(oldest ? "Oldest first" : "Newest first",systemImage:"arrow.up.arrow.down").font(.subheadline).frame(minHeight:44) }
            .accessibilityIdentifier("podcast.order")
            }
        }
    }

    private func changeEpisodeOrder(_ ordered: Bool) {
        guard ordered != oldest else { return }
        oldest = ordered
        model.setEpisodeOldestPreference(route.uri,oldest:ordered)
        pageGeneration = UUID(); page = nil; extraTracks = []; extraEpisodes = []; nextOffset = nil; loadingMore = false
        Task { await reload() }
    }

    private func rowActions(_ page: DetailPage, source: Int) -> [RustifyActionItem] {
        guard ownsPlaylist(page), let uid = page.rowUID(at:source) else { return [] }
        let generation = pageGeneration
        var actions: [RustifyActionItem] = [
            .init(title:"Remove from playlist",icon:"minus.circle",destructive:true,disabled:playlistMutation) {
                Task { await mutatePlaylist(generation:generation) { try await model.removePlaylistRow(uid:uid,from:page.uri) } }
            }
        ]
        if !isExplicitOrder && (page.totalTracks.map { $0 == page.tracks.count } ?? true) {
            if source > 0, let previous = page.rowUID(at:source - 1) {
                actions.append(.init(title:"Move up",icon:"arrow.up",disabled:playlistMutation) {
                    Task { await mutatePlaylist(generation:generation) { try await model.movePlaylistRow(uid:uid,anchorUID:previous,before:true,in:page.uri) } }
                })
            }
            if let next = page.rowUID(at:source + 1) {
                actions.append(.init(title:"Move down",icon:"arrow.down",disabled:playlistMutation) {
                    Task { await mutatePlaylist(generation:generation) { try await model.movePlaylistRow(uid:uid,anchorUID:next,before:false,in:page.uri) } }
                })
            }
        }
        return actions
    }

    @MainActor private func mutatePlaylist(generation:UUID,_ operation:() async throws -> Void) async {
        guard !playlistMutation else { return }
        guard generation == pageGeneration else { model.error = "Playlist changed. Open the track menu again."; return }
        playlistMutation = true
        defer { playlistMutation = false }
        do { try await operation(); page = nil; await reload() }
        catch { model.error = error.localizedDescription }
    }

    @ViewBuilder private func trackList(_ page:DetailPage,rows:[CatalogOccurrence]) -> some View {
        let tracks = rows.map(\.element)
        if let total = page.totalTracks, total > UInt64(page.tracks.count + extraTracks.count), nextOffset == nil {
            Text("Some items are unavailable. Showing the loaded entries.").font(.caption).foregroundStyle(palette.muted)
        }
        if !tracks.isEmpty, !tracks.contains(where: \.playable) {
            Text("No playable tracks").font(.subheadline).foregroundStyle(palette.muted).padding(.vertical,6)
        }
        if route.kind == "artist", !tracks.isEmpty { sectionTitle("Popular") }
        if !term.isEmpty && rows.isEmpty {
            ContentUnavailableView.search(text:trackQuery)
        } else if rows.isEmpty, isCollection {
            Text("No tracks yet").font(.headline).foregroundStyle(palette.muted).padding(.vertical,12)
        } else {
            ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                VStack(alignment:.leading,spacing:1) {
                    TrackRow(track:row.element,playlistRowActions:rowActions(page,source:row.offset),
                         indexLabel:(route.kind == "album" && row.element.trackNumber > 0) ? "\(row.element.trackNumber)" : nil,
                         occurrenceID:row.duplicateURI ? "uid." + (row.uid ?? "row.\(row.offset)") : nil,
                         ambiguousCurrent:row.duplicateURI,
                         onSavedChanged: { if route.kind == "liked_songs" || page.virtualKind == "your_episodes" { await reload() } }) {
                        Task { await model.play(page,from:index,tracks:tracks,explicitOrder:isExplicitOrder,startPositionMs:resumePosition(row.element)) }
                    }.accessibilityIdentifier("detail.row.\(row.offset)")
                    if let episode = episodes.first(where:{ $0.uri == row.element.uri }) {
                        HStack(alignment:.firstTextBaseline,spacing:8) {
                            if !episode.releaseDate.isEmpty { Text(String(episode.releaseDate.prefix(10))).font(.caption) }
                            if episode.finished { Label("Played",systemImage:"checkmark.circle.fill").font(.caption) }
                            else if episode.playedMs > 0 && episode.durationMs > episode.playedMs {
                                Text(episode.durationMs-episode.playedMs < 60_000 ? "Less than a minute left" : "\((episode.durationMs-episode.playedMs)/60_000) min left").font(.caption)
                            }
                            Spacer()
                            if route.kind != "episode" {
                                NavigationLink(value:Route(kind:"episode",uri:episode.uri,title:episode.title)) {
                                    Text("Details").font(.caption.weight(.semibold)).frame(minHeight:44)
                                }.buttonStyle(.plain).accessibilityIdentifier("podcast.episode.details." + episode.uri)
                            }
                        }.foregroundStyle(palette.muted).padding(.leading,60)
                        if episode.playedMs > 0 && episode.durationMs > episode.playedMs && !episode.finished {
                            ProgressView(value:Double(episode.playedMs),total:Double(episode.durationMs))
                                .tint(palette.accent).padding(.leading,60).padding(.trailing,16)
                        }
                    }
                }.padding(.vertical,2)
            }
        }
        if nextOffset != nil {
            Button(loadingMore ? "Loading…" : route.kind == "audiobook" ? "Load more chapters" : "Load more episodes",systemImage:"arrow.down") {
                Task { await loadNextPage() }
            }.frame(minHeight:44).disabled(loadingMore).accessibilityIdentifier("podcast.loadMore")
        }
    }

    @ViewBuilder private func catalogExtras(_ page: DetailPage) -> some View {
        if let albums = page.albums, !albums.isEmpty {
            sectionTitle("Albums")
            ForEach(albums) { CardRow(card: $0).buttonStyle(.plain) }
        }
        if let singles = page.singles, !singles.isEmpty {
            sectionTitle("Singles")
            ForEach(singles) { CardRow(card: $0).buttonStyle(.plain) }
        }
        if route.kind == "artist" {
            artistShelf("Popular releases",cards:page.popular,kind:nil,page:page)
            artistShelf("Featuring",cards:page.featuring,kind:"artist_featuring",page:page)
            artistShelf("Fans also like",cards:page.related,kind:"artist_related",page:page)
            artistShelf("Appears on",cards:page.appearsOn,kind:"artist_appears_on",page:page)
        }
        if let trailer = page.trailer {
            sectionTitle("Trailer")
            NavigationLink(value:Route(kind:"episode",uri:trailer.uri,title:trailer.title)) {
                Label(trailer.title,systemImage:"play.rectangle").frame(minHeight:44)
            }.buttonStyle(.plain)
        }
        if let topics = page.topics, !topics.isEmpty {
            sectionTitle("Topics")
            ForEach(topics) { topic in
                if topic.uri.hasPrefix("spotify:page:") || topic.uri.hasPrefix("spotify:genre:") {
                    NavigationLink(value:Route(kind:"genre",uri:topic.uri,title:topic.title)) { Label(topic.title,systemImage:"chevron.right").frame(minHeight:44) }.buttonStyle(.plain)
                } else { Text(topic.title).font(.subheadline).foregroundStyle(palette.muted) }
            }
        }
        if route.kind == "episode", let episode = page.episodes?.first {
            if episode.transcriptAvailable { Text("Transcript available from Spotify").font(.subheadline).foregroundStyle(palette.muted).padding(.vertical,8) }
            if !episode.showUri.isEmpty {
                NavigationLink(value:Route(kind:"podcast",uri:episode.showUri)) {
                    Label("Go to show",systemImage:"mic").frame(minHeight:44)
                }.buttonStyle(.plain)
            }
        }
        if route.kind == "artist", !page.subtitle.isEmpty {
            sectionTitle("About")
            Text(page.subtitle).font(.subheadline).foregroundStyle(palette.muted)
        }
    }

    @ViewBuilder private func artistShelf(_ title: String, cards: [Card]?, kind: String?, page: DetailPage) -> some View {
        if let cards, !cards.isEmpty {
            HStack {
                sectionTitle(title)
                Spacer()
                if let kind {
                    NavigationLink(value:Route(kind:kind,uri:page.uri,title:title)) {
                        Text("See all").font(.subheadline.weight(.semibold)).frame(minHeight:44)
                    }.buttonStyle(.plain)
                }
            }
            ForEach(kind == nil ? cards : Array(cards.prefix(6))) { CardRow(card:$0).buttonStyle(.plain) }
        }
    }

    private func sectionTitle(_ label: String) -> some View {
        Text(label).font(.title2.bold()).foregroundStyle(palette.text)
            .accessibilityAddTraits(.isHeader).padding(.top, 16).padding(.bottom, 6)
    }

    private func ownsPlaylist(_ page: DetailPage) -> Bool {
        guard route.kind == "playlist", page.virtualKind == nil, let owner = page.ownerId, !owner.isEmpty,
              let user = model.currentUsername, !user.isEmpty else { return false }
        return owner.caseInsensitiveCompare(user) == .orderedSame
    }

    @MainActor private func reload() async {
        let generation = UUID(); pageGeneration = generation; loadingMore = false
        do {
            let fresh = try await model.loadDetail(route,oldest:oldest)
            guard !Task.isCancelled, generation == pageGeneration else { return }
            page = fresh; extraTracks = []; extraEpisodes = []; nextOffset = fresh.nextOffset; loadError = nil
            moods = []; selectedMood = nil; moodMessage = nil
        } catch { if !Task.isCancelled, generation == pageGeneration { loadError = error.localizedDescription } }
    }

    @MainActor private func loadNextPage() async {
        guard let offset = nextOffset, !loadingMore else { return }
        loadingMore = true
        let generation = pageGeneration
        defer { if generation == pageGeneration { loadingMore = false } }
        do {
            let next = try await model.loadMoreEpisodes(route,offset:offset,oldest:oldest)
            guard !Task.isCancelled, nextOffset == offset, generation == pageGeneration else { return }
            // Offset-based show pages may overlap when new episodes arrive.
            // Unlike playlist rows, each episode in one show has unique identity.
            var seen = Set(((page?.tracks ?? []) + extraTracks).map(\.uri))
            extraTracks += next.tracks.filter { seen.insert($0.uri).inserted }
            var known = Set(episodes.map(\.uri))
            extraEpisodes += (next.episodes ?? []).filter { known.insert($0.uri).inserted }
            nextOffset = next.nextOffset
        } catch { if !Task.isCancelled && generation == pageGeneration && !(error is CancellationError) { model.error = error.localizedDescription } }
    }
}

// Only actual catalog URIs are shareable; neither local paths nor device-only collections leave the app.
private func catalogShareURL(_ uri: String) -> URL? {
    let parts = uri.split(separator: ":", omittingEmptySubsequences: false)
    let kinds = ["track", "album", "artist", "playlist", "show", "episode", "audiobook"]
    guard parts.count == 3, parts[0] == "spotify", kinds.contains(String(parts[1])),
          !parts[2].isEmpty, parts[2].utf8.allSatisfy({ (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0) }) else { return nil }
    return URL(string: "https://open.spotify.com/\(parts[1])/\(parts[2])")
}

struct PlaylistSettingsView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let page: DetailPage
    let onDelete: () -> Void
    @State private var name: String
    @State private var description: String
    @State private var confirmDelete = false
    @State private var publicVisibility: Bool?

    init(page: DetailPage, onDelete: @escaping () -> Void) {
        self.page = page
        self.onDelete = onDelete
        _name = State(initialValue: page.title)
        _description = State(initialValue: page.description ?? "")
        _publicVisibility = State(initialValue:page.isPublic)
    }

    var body: some View {
        NavigationStack {
            CatalogForm {
                Section("Details") {
                    TextField("Name", text: $name)
                    TextField("Description", text: $description, axis: .vertical)
                        .lineLimit(2...5)
                    Button("Save changes") {
                        Task {
                            do {
                                try await model.updatePlaylist(page.uri, name: name, description: description)
                                dismiss()
                            } catch { model.error = error.localizedDescription }
                        }
                    }
                    .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                Section("Visibility") {
                    if let publicVisibility {
                        Text(publicVisibility ? "Public" : "Private").foregroundStyle(.secondary)
                        Button(publicVisibility ? "Make private" : "Make public") { Task { await changeVisibility(!publicVisibility) } }
                    } else {
                        Text("Visibility was not reported by Spotify.").font(.subheadline).foregroundStyle(.secondary)
                        Button("Make public") { Task { await changeVisibility(true) } }
                        Button("Make private") { Task { await changeVisibility(false) } }
                    }
                }
                Section {
                    Button("Delete playlist", role: .destructive) { confirmDelete = true }
                }
            }
            .navigationTitle("Edit playlist")
            .nativeThemeScreen()
            .confirmationDialog("Delete this playlist?", isPresented: $confirmDelete) {
                Button("Delete playlist", role: .destructive) {
                    Task {
                        do {
                            try await model.deletePlaylist(page.uri)
                            dismiss()
                            onDelete()
                        } catch { model.error = error.localizedDescription }
                    }
                }
            }
        }
    }

    private func changeVisibility(_ makePublic: Bool) async {
        do { try await model.setPlaylistPublic(page.uri, public: makePublic); publicVisibility = makePublic }
        catch { model.error = error.localizedDescription }
    }
}

struct MixSettingsView: View {
    @Environment(\.nativePalette) private var palette
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    let page: DetailPage
    @State private var options = MixOptions()
    @State private var saving = false
    @State private var saveFailed = false

    var body: some View {
        NavigationStack {
            CatalogForm {
                Toggle("Mix transitions", isOn: $options.enabled)
                    .accessibilityIdentifier("mix.enabled")
                Text("Applies when Rustify plays this context on this iPhone.")
                    .font(.caption).foregroundStyle(palette.muted)
                if saveFailed {
                    Text("Couldn't save Mix settings. Try again.")
                        .font(.caption).foregroundStyle(palette.danger)
                        .accessibilityIdentifier("mix.save.error")
                }
                if options.enabled {
                    Picker("Style", selection: $options.preset) {
                        Text("Auto").tag("auto")
                        Text("Fade").tag("fade")
                        Text("Rise").tag("rise")
                        Text("Blend").tag("blend")
                        Text("Wave").tag("wave")
                        Text("Melt").tag("melt")
                        Text("Slam").tag("slam")
                        Text("Dissolve").tag("dissolve")
                        Text("Surge").tag("surge")
                        Text("Afterglow").tag("afterglow")
                        Text("No transition").tag("no_transition")
                    }
                    Picker("Bars", selection: $options.bars) {
                        ForEach([2, 4, 8, 16], id: \.self) { Text("\($0)").tag($0) }
                    }
                    Toggle("Match beats", isOn: $options.beatmatch)
                    if page.tracks.count > 1 {
                        Section("Track transitions") {
                            ForEach(0..<max(0, page.tracks.count - 1), id: \.self) { index in
                                let first = page.tracks[index]
                                let second = page.tracks[index + 1]
                                let key = "\(first.uri) \(second.uri)"
                                NavigationLink {
                                    PairMixView(first: first, second: second, key: key, options: $options)
                                } label: {
                                    VStack(alignment: .leading) {
                                        Text(first.title).lineLimit(2)
                                        Text("→ \(second.title)")
                                            .font(.caption).foregroundStyle(palette.muted).lineLimit(2)
                                        if options.pairs[key] != nil {
                                            Text("Custom transition").font(.caption2).foregroundStyle(.tint)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            .navigationTitle("Mix")
            .nativeThemeScreen()
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(saving ? "Saving…" : "Save") {
                        guard !saving else { return }
                        let intent = options
                        saving = true; saveFailed = false
                        Task {
                            let accepted = await model.saveMix(intent, for: page.uri)
                            saving = false
                            if accepted { dismiss() } else { saveFailed = true }
                        }
                    }
                    .disabled(saving)
                    .accessibilityIdentifier("mix.save")
                }
            }
        }
        .task { options = model.mixOptions(for: page.uri) }
        .presentationDetents([.medium, .large])
    }
}

struct PairMixView: View {
    @Environment(\.nativePalette) private var palette
    @EnvironmentObject private var model: AppModel
    let first: Track
    let second: Track
    let key: String
    @Binding var options: MixOptions
    @State private var preview: MixPreview?
    @State private var previewError: String?

    private var current: MixPairOptions {
        options.pairs[key] ?? MixPairOptions(preset: options.preset, bars: options.bars,
                                             beatmatch: options.beatmatch)
    }

    var body: some View {
        CatalogForm {
            Section {
                Text(first.title).lineLimit(1)
                Label(second.title, systemImage: "arrow.down").lineLimit(1)
            }
            Section("Transition") {
                Picker("Style", selection: Binding(get: { current.preset }, set: { value in
                    var pair = current; pair.preset = value; options.pairs[key] = pair
                })) {
                    Text("Auto").tag("auto")
                    Text("Fade").tag("fade")
                    Text("Rise").tag("rise")
                    Text("Blend").tag("blend")
                    Text("Wave").tag("wave")
                    Text("Melt").tag("melt")
                    Text("Slam").tag("slam")
                    Text("Dissolve").tag("dissolve")
                    Text("Surge").tag("surge")
                    Text("Afterglow").tag("afterglow")
                    Text("No transition").tag("no_transition")
                }
                Picker("Bars", selection: Binding(get: { current.bars }, set: { value in
                    var pair = current; pair.bars = value; options.pairs[key] = pair
                })) {
                    ForEach([2, 4, 8, 16], id: \.self) { Text("\($0)").tag($0) }
                }
                Toggle("Match beats", isOn: Binding(get: { current.beatmatch }, set: { value in
                    var pair = current; pair.beatmatch = value; options.pairs[key] = pair
                }))
            }
            Section("Shape") {
                Picker("Volume", selection: Binding(get: { current.volume ?? "preset" }, set: { value in
                    var pair = current; pair.volume = value == "preset" ? nil : value; options.pairs[key] = pair
                })) {
                    Text("From preset").tag("preset")
                    Text("Smooth crossfade").tag("Smooth")
                    Text("Crossfade").tag("Linear")
                    Text("Overlap").tag("Overlap")
                    Text("Center cut").tag("Cut")
                    Text("Fade in fade out").tag("FadeInFadeOut")
                    Text("Cut in fade out").tag("CutInFadeOut")
                    Text("Fade in cut out").tag("FadeInCutOut")
                    Text("Fade in fast out").tag("FadeInFastOut")
                    Text("Slow in fast out").tag("SlowInFastOut")
                    Text("Switcheroo").tag("Switcheroo")
                }
                Picker("EQ", selection: Binding(get: { current.eq ?? "preset" }, set: { value in
                    var pair = current; pair.eq = value == "preset" ? nil : value; options.pairs[key] = pair
                })) {
                    Text("From preset").tag("preset")
                    Text("None").tag("None")
                    Text("Center bass swap").tag("BassSwap")
                    Text("End bass swap").tag("BassSwapAtEnd")
                    Text("Start bass swap").tag("BassSwapAtStart")
                    Text("3-band fade").tag("EqSwap")
                    Text("Quick bass cut").tag("BassCuts")
                    Text("Long bass cut").tag("NoBass")
                    Text("Start fade out").tag("StartFadeOut")
                    Text("Bass fade out").tag("BassFadeOut")
                    Text("Rise").tag("Rise")
                }
                Picker("Filter", selection: Binding(get: { current.filter ?? "preset" }, set: { value in
                    var pair = current; pair.filter = value == "preset" ? nil : value; options.pairs[key] = pair
                })) {
                    Text("From preset").tag("preset")
                    Text("None").tag("None")
                    Text("Low pass out").tag("LowPass")
                    Text("Low pass in").tag("LowPassIn")
                    Text("Low pass in/out").tag("LowPassInLowPass")
                    Text("Low pass in, high pass out").tag("LowPassInHighPass")
                    Text("High pass out").tag("HighPass")
                    Text("High pass in").tag("HighPassIn")
                    Text("High pass in/out").tag("HighPassInHighPass")
                    Text("High pass in, low pass out").tag("HighPassInLowPass")
                    Text("High pass half out").tag("HighPassHalf")
                    Text("Noise out end").tag("NoiseOutEnd")
                }
            }
            Section("Effects") {
                Picker("Effect", selection: Binding(get: { current.effect }, set: { value in
                    var pair = current; pair.effect = value; options.pairs[key] = pair
                })) {
                    Text("None").tag("none")
                    Text("Reverb out center").tag("reverb_out_centre")
                    Text("Reverb cut end").tag("reverb_cut_end")
                    Text("Reverb out end").tag("reverb_out_end")
                    Text("Echo ½ cut end").tag("echo_half_cut_end")
                    Text("Echo ½ out end").tag("echo_half_out_end")
                    Text("Echo ¾ cut end").tag("echo3_q_cut_end")
                    Text("Echo ¾ out end").tag("echo3_q_out_end")
                    Text("Echo 1 cut end").tag("echo1_cut_end")
                    Text("Echo 1 out end").tag("echo1_out_end")
                    Text("Delay ½ cut end").tag("delay_half_cut_end")
                    Text("Delay ¾ cut end").tag("delay3_q_cut_end")
                }
                Picker("Loop", selection: Binding(get: { current.looping }, set: { value in
                    var pair = current; pair.looping = value; options.pairs[key] = pair
                })) {
                    Text("None").tag("none")
                    Text("1 beat").tag("one_beat")
                    Text("2 beats").tag("two_beat")
                    Text("4 beats").tag("four_beat")
                    Text("8 beats").tag("eight_beat")
                    Text("16 beats").tag("sixteen_beat")
                    Text("Halving end").tag("halving_end")
                }
            }
            Section("Beat position") {
                Stepper("Outgoing: \(current.shiftOut) beats", value: Binding(get: { current.shiftOut }, set: { value in
                    var pair = current; pair.shiftOut = value; options.pairs[key] = pair
                }), in: -32...32)
                Stepper("Incoming: \(current.shiftIn) beats", value: Binding(get: { current.shiftIn }, set: { value in
                    var pair = current; pair.shiftIn = value; options.pairs[key] = pair
                }), in: -32...32)
            }
            Section("Waveform and exact timing") {
                if let preview {
                    Text("Outgoing · \(current.startOutMs ?? preview.leaveMs ?? 0) ms")
                        .font(.caption.monospacedDigit())
                    MixWaveform(wave: preview.outWave, beats: preview.outBeats,
                                durationMs: preview.outDurationMs,
                                startMs: Binding(get: { current.startOutMs ?? preview.leaveMs ?? 0 }, set: { value in
                                    var pair = current; pair.startOutMs = value; options.pairs[key] = pair
                                }),
                                lengthMs: preview.lengthMs ?? 0)
                        .frame(height: 68)
                    Slider(value: Binding(get: { Double(current.startOutMs ?? preview.leaveMs ?? 0) }, set: { value in
                        var pair = current; pair.startOutMs = Int(value); options.pairs[key] = pair
                    }), in: 0...Double(max(1, preview.outDurationMs - (preview.lengthMs ?? 0))))
                    HStack {
                        Button("−10 ms") { nudgeStart(outgoing: true, by: -10) }
                        Spacer()
                        Button("+10 ms") { nudgeStart(outgoing: true, by: 10) }
                    }
                    Text("Incoming · \(current.startInMs ?? preview.enterMs ?? 0) ms")
                        .font(.caption.monospacedDigit())
                    MixWaveform(wave: preview.inWave, beats: preview.inBeats,
                                durationMs: preview.inDurationMs,
                                startMs: Binding(get: { current.startInMs ?? preview.enterMs ?? 0 }, set: { value in
                                    var pair = current; pair.startInMs = value; options.pairs[key] = pair
                                }),
                                lengthMs: preview.lengthMs ?? 0)
                        .frame(height: 68)
                    Slider(value: Binding(get: { Double(current.startInMs ?? preview.enterMs ?? 0) }, set: { value in
                        var pair = current; pair.startInMs = Int(value); options.pairs[key] = pair
                    }), in: 0...Double(max(1, preview.inDurationMs - (preview.lengthMs ?? 0))))
                    HStack {
                        Button("−10 ms") { nudgeStart(outgoing: false, by: -10) }
                        Spacer()
                        Button("+10 ms") { nudgeStart(outgoing: false, by: 10) }
                    }
                    Button("Use automatic positions") {
                        var pair = current
                        pair.startOutMs = nil
                        pair.startInMs = nil
                        options.pairs[key] = pair
                    }
                } else if let previewError {
                    Text(previewError).foregroundStyle(palette.muted)
                } else {
                    ProgressView("Analyzing tracks")
                }
                Button("Refresh analysis") { Task { await refreshPreview() } }
                Button("Play transition", systemImage: "play.fill") {
                    Task {
                        do {
                            preview = try await model.previewMix(first: first, second: second,
                                                                 options: current, audition: true)
                            previewError = nil
                        } catch { previewError = error.localizedDescription }
                    }
                }
                .disabled(preview?.lengthMs == nil)
                Button("Stop preview", systemImage: "stop.fill") {
                    Task { await model.send("mix_stop_preview") }
                }
            }
            Section("Hand-shaped curves") {
                ForEach(["volume_out_curve", "volume_in_curve", "eq_out_curve", "eq_in_curve",
                         "filter_out_curve", "filter_in_curve"], id: \.self) { name in
                    NavigationLink {
                        MixCurveView(name: name, points: Binding(get: { current.curves[name] ?? [] }, set: { value in
                            var pair = current
                            if value.isEmpty { pair.curves.removeValue(forKey: name) }
                            else { pair.curves[name] = value }
                            options.pairs[key] = pair
                        }))
                    } label: {
                        HStack {
                            Text(curveTitle(name))
                            Spacer()
                            if let count = current.curves[name]?.count, count > 1 {
                                Text("\(count) points").foregroundStyle(palette.muted)
                            }
                        }
                    }
                }
            }
            if options.pairs[key] != nil {
                Button("Use global transition") { options.pairs.removeValue(forKey: key) }
            }
        }
        .navigationTitle("Track transition")
        .nativeThemeScreen()
        .navigationBarTitleDisplayMode(.inline)
        .task { await refreshPreview() }
        .onDisappear { Task { await model.send("mix_stop_preview") } }
    }

    private func refreshPreview() async {
        do {
            preview = try await model.previewMix(first: first, second: second, options: current)
            previewError = nil
        } catch { previewError = error.localizedDescription }
    }

    private func nudgeStart(outgoing: Bool, by delta: Int) {
        guard let preview else { return }
        var pair = current
        if outgoing {
            pair.startOutMs = min(max(0, preview.outDurationMs - (preview.lengthMs ?? 0)),
                                  max(0, (pair.startOutMs ?? preview.leaveMs ?? 0) + delta))
        } else {
            pair.startInMs = min(max(0, preview.inDurationMs - (preview.lengthMs ?? 0)),
                                 max(0, (pair.startInMs ?? preview.enterMs ?? 0) + delta))
        }
        options.pairs[key] = pair
    }

    private func curveTitle(_ name: String) -> String {
        let lane = name.contains("_out_") ? "outgoing" : "incoming"
        if name.hasPrefix("volume") { return "Volume · \(lane)" }
        if name.hasPrefix("eq") { return "EQ · \(lane)" }
        return "Filter · \(lane)"
    }
}

struct MixWaveform: View {
    let wave: [[Int]]
    let beats: [MixPreview.Beat]
    let durationMs: Int
    @Binding var startMs: Int
    let lengthMs: Int

    var body: some View {
        Canvas { context, size in
            guard durationMs > 0, size.width > 0 else { return }
            let start = size.width * CGFloat(startMs) / CGFloat(durationMs)
            let end = size.width * CGFloat(min(durationMs, startMs + lengthMs)) / CGFloat(durationMs)
            var overlap = Path()
            overlap.addRect(CGRect(x: start, y: 0, width: max(0, end - start), height: size.height))
            context.fill(overlap, with: .color(.cyan.opacity(0.12)))
            let count = min(wave.count, max(1, Int(size.width / 3)))
            if count > 0 {
                for index in 0..<count {
                    let sample = wave[index * wave.count / count]
                    let peak = Double(sample.max() ?? 0) / 255
                    let height = size.height * CGFloat(peak) * 0.85
                    var bar = Path()
                    bar.addRect(CGRect(x: CGFloat(index) * size.width / CGFloat(count),
                                       y: (size.height - height) / 2,
                                       width: max(1, size.width / CGFloat(count) - 1), height: height))
                    context.fill(bar, with: .color(.cyan.opacity(0.7)))
                }
            }
            for beat in beats where beat.bar {
                let x = size.width * CGFloat(beat.atMs) / CGFloat(durationMs)
                var marker = Path()
                marker.move(to: CGPoint(x: x, y: 0))
                marker.addLine(to: CGPoint(x: x, y: size.height))
                context.stroke(marker, with: .color(.white.opacity(0.2)), lineWidth: 1)
            }
            var cursor = Path()
            cursor.move(to: CGPoint(x: start, y: 0))
            cursor.addLine(to: CGPoint(x: start, y: size.height))
            context.stroke(cursor, with: .color(.white), lineWidth: 2)
        }
        .overlay {
            GeometryReader { geometry in
                Color.clear.contentShape(Rectangle())
                    .gesture(DragGesture(minimumDistance: 0).onChanged { gesture in
                        let fraction = min(1, max(0, gesture.location.x / max(1, geometry.size.width)))
                        startMs = min(max(0, durationMs - lengthMs), Int(CGFloat(durationMs) * fraction))
                    })
            }
        }
        .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 8))
        .accessibilityLabel("Drag to adjust transition start")
    }
}

struct MixCurveView: View {
    let name: String
    @Binding var points: [MixCurvePoint]
    @State private var movingIndex: Int?

    private var initialValues: (Double, Double) {
        if name == "volume_out_curve" { return (1, 0) }
        if name == "volume_in_curve" { return (0, 1) }
        if name.hasPrefix("eq") { return (0.5, 0.5) }
        return (0, 1)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                Text("Drag a point to shape the transition. Tap to add up to eight points.")
                    .foregroundStyle(.secondary)
                GeometryReader { geometry in
                    Canvas { context, size in
                        let width = max(1, size.width - 32)
                        let height = max(1, size.height - 32)
                        var grid = Path()
                        for fraction in [0.0, 0.25, 0.5, 0.75, 1.0] {
                            let x = 16 + width * CGFloat(fraction)
                            let y = 16 + height * CGFloat(fraction)
                            grid.move(to: CGPoint(x: x, y: 16))
                            grid.addLine(to: CGPoint(x: x, y: 16 + height))
                            grid.move(to: CGPoint(x: 16, y: y))
                            grid.addLine(to: CGPoint(x: 16 + width, y: y))
                        }
                        context.stroke(grid, with: .color(.white.opacity(0.12)), lineWidth: 1)
                        let shown = points.count >= 2 ? points.sorted { $0.position < $1.position } : [
                            MixCurvePoint(position: 0, value: initialValues.0),
                            MixCurvePoint(position: 1, value: initialValues.1)
                        ]
                        var line = Path()
                        for (index, point) in shown.enumerated() {
                            let p = CGPoint(x: 16 + width * CGFloat(point.position),
                                            y: 16 + height * CGFloat(1 - point.value))
                            if index == 0 { line.move(to: p) } else { line.addLine(to: p) }
                        }
                        context.stroke(line, with: .color(.cyan), lineWidth: 3)
                        for point in points {
                            let center = CGPoint(x: 16 + width * CGFloat(point.position),
                                                 y: 16 + height * CGFloat(1 - point.value))
                            context.fill(Path(ellipseIn: CGRect(x: center.x - 7, y: center.y - 7,
                                                                 width: 14, height: 14)),
                                         with: .color(.white))
                        }
                    }
                    .contentShape(Rectangle())
                    .gesture(DragGesture(minimumDistance: 0)
                        .onChanged { gesture in updatePoint(gesture.location, size: geometry.size) }
                        .onEnded { _ in movingIndex = nil })
                }
                .frame(height: 280)
                .background(.white.opacity(0.06), in: RoundedRectangle(cornerRadius: 12))
                Text("Horizontal: transition progress · Vertical: level")
                    .font(.caption).foregroundStyle(.secondary)
                ForEach(Array(points.enumerated()), id: \.offset) { index, point in
                    HStack {
                        Text("Point \(index + 1): \(Int(point.position * 100))% · \(Int(point.value * 100))%")
                            .font(.caption.monospacedDigit())
                        Spacer()
                        Button(role: .destructive) {
                            points.remove(at: index)
                        } label: {
                            Label("Remove", systemImage: "minus.circle")
                        }
                        .labelStyle(.iconOnly)
                    }
                }
                if !points.isEmpty {
                    Button("Reset curve", role: .destructive) { points = [] }
                }
            }
            .padding()
        }
        .navigationTitle("Mix curve")
        .nativeThemeScreen()
        .navigationBarTitleDisplayMode(.inline)
    }

    private func updatePoint(_ location: CGPoint, size: CGSize) {
        let width = max(1, size.width - 32)
        let height = max(1, size.height - 32)
        let x = min(1, max(0, Double((location.x - 16) / width)))
        let y = min(1, max(0, 1 - Double((location.y - 16) / height)))
        var draft = points
        if draft.count < 2 {
            draft = [MixCurvePoint(position: 0, value: initialValues.0),
                     MixCurvePoint(position: 1, value: initialValues.1)]
        }
        if movingIndex == nil {
            let nearest = draft.indices.min { a, b in
                distance(draft[a], x, y) < distance(draft[b], x, y)
            } ?? 0
            if distance(draft[nearest], x, y) > 0.08 && draft.count < 8 {
                draft.append(MixCurvePoint(position: x, value: y))
                movingIndex = draft.count - 1
            } else { movingIndex = nearest }
        }
        if let movingIndex, draft.indices.contains(movingIndex) {
            draft[movingIndex] = MixCurvePoint(position: x, value: y)
        }
        points = draft
    }

    private func distance(_ point: MixCurvePoint, _ x: Double, _ y: Double) -> Double {
        hypot(point.position - x, point.value - y)
    }
}

struct PlayerView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativeArtworkQuality) private var artworkQuality
    @Environment(\.displayScale) private var displayScale
    @Environment(\.nativeAppleSpotifyPlayer) private var appleSpotifyPlayer
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var seekTrack: String?
    @State private var seekGeneration: UInt64?
    @State private var showPlaybackTools = false
    @State private var seekSeconds = 0.0
    @State private var isSeeking = false
    @State private var showLyrics = false
    @State private var showQueue = false
    @State private var showCanvas = false
    @State private var showDJ = false
    @State private var showDevices = false
    @State private var showTranspose = false
    @State private var showCredits = false
    @State private var showSleep = false
    @State private var volume = 1.0
    @State private var isChangingVolume = false

    private var appleNative: Bool { skin == .apple && !appleSpotifyPlayer }

    var body: some View {
        ZStack {
            if appleNative {
                palette.background.ignoresSafeArea()
            } else {
                GeometryReader { geometry in
                    ArtworkTintSurface(url: model.player?.track?.preferredArtworkURL(
                        quality: artworkQuality, targetPixels: max(1, geometry.size.width) * displayScale), style: .player)
                }
                .ignoresSafeArea().allowsHitTesting(false)
            }
            VStack(spacing: 0) {
                playerHeader
                GeometryReader { geometry in
                    if let state = model.player, let track = state.track {
                        playerContent(state: state, track: track, size: geometry.size)
                    } else {
                        ContentUnavailableView("Nothing playing", systemImage: "music.note")
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
            }
        }
        .foregroundStyle(palette.text)
        .overlay(alignment: .top) { NativePlaybackNotice() }
        .sheet(isPresented: $showPlaybackTools) {
            VStack(alignment: .leading, spacing: 16) {
                HStack {
                    Text("Playback controls").font(.title2.bold())
                    Spacer()
                    Button { showPlaybackTools = false } label: {
                        Image(systemName: "xmark").frame(width: 44, height: 44)
                    }.buttonStyle(.plain).accessibilityLabel("Close playback controls")
                }
                if let state = model.player { volumeControls(state) }
                Spacer(minLength: 0)
            }
            .padding(20).foregroundStyle(palette.text)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(palette.chromeBackground.ignoresSafeArea())
            .presentationDragIndicator(.visible)
            .presentationDetents([.medium, .large])
        }
        .onChange(of: model.player?.playbackGeneration) { _, _ in
            seekTrack = nil
            seekGeneration = nil
            isSeeking = false
            seekSeconds = Double(model.player?.positionMs ?? 0) / 1000
        }
        .onChange(of: model.player?.positionMs, initial: true) { _, newValue in
            if !isSeeking { seekSeconds = Double(newValue ?? 0) / 1000 }
        }
        .onChange(of: model.player?.volume, initial: true) { _, newValue in
            if !isChangingVolume { volume = min(1, max(0, newValue ?? 1)) }
        }
        .sheet(isPresented: $showLyrics) { LyricsView() }
        .sheet(isPresented: $showQueue) { QueueView() }
        .sheet(isPresented: $showCanvas) { CanvasView() }
        .sheet(isPresented: $showDJ) { DJView() }
        .sheet(isPresented: $showDevices) { ConnectView() }
        .sheet(isPresented: $showTranspose) { NavigationStack { TransposeView() } }
        .sheet(isPresented: $showSleep) { SleepTimerView() }
        .sheet(isPresented: $showCredits) {
            if let uri = model.player?.track?.uri { TrackCreditsView(uri: uri) }
        }
    }

    private var playerHeader: some View {
        HStack(spacing: 8) {
            Button { dismiss() } label: {
                Image(systemName: "chevron.down").font(.system(size: 21, weight: .medium))
                    .frame(width: 44, height: 44).contentShape(Rectangle())
                    .background { if skin == .glass { Color.clear.nativeGlassPlate(Circle()) } }
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Close player")
            .accessibilityIdentifier("player.close")
            VStack(spacing: 2) {
                if let context = playingContext {
                    Text(context.0).font(.caption2.weight(.semibold)).tracking(0.8)
                        .foregroundStyle(palette.muted).lineLimit(1)
                    Text(context.1).font(.subheadline.bold()).lineLimit(typeSize.isAccessibilitySize ? 2 : 1)
                } else {
                    Text("Now playing").font(.subheadline.bold())
                }
            }
            .frame(maxWidth: .infinity)
            .multilineTextAlignment(.center)
            .accessibilityElement(children: .combine)
            RustifyActionMenu(header: playerMenuHeader, items: playerMenuItems) {
                Image(systemName: "ellipsis").font(.system(size: 22, weight: .medium))
                    .frame(width: 44, height: 44).contentShape(Rectangle())
                    .background { if skin == .glass { Color.clear.nativeGlassPlate(Circle()) } }
            }
            .buttonStyle(.plain)
            .accessibilityLabel("More player options")
            .accessibilityIdentifier("player.more")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 2)
    }

    private var playerMenuHeader: RustifyMenuHeader {
        guard let track = model.player?.track else { return .init(title: "Playback") }
        return .init(title: track.title, subtitle: track.artistNames, artwork: track.preferredArtworkURL(quality: artworkQuality, targetPixels: 72 * displayScale))
    }

    private var playerMenuItems: [RustifyActionItem] {
        guard let track = model.player?.track else { return [] }
        var items: [RustifyActionItem] = []
        if track.uri.hasPrefix("spotify:track:") {
            let saved = model.savedURIs.contains(track.uri)
            items.append(.init(title: saved ? "Remove from Liked Songs" : "Add to Liked Songs", icon: saved ? "checkmark.circle" : "heart") { Task { await model.setSaved(track.uri, saving: !saved) } })
            items.append(.init(title: "Lyrics", icon: "text.quote") { showLyrics = true })
            items.append(.init(title: "Credits", icon: "person.2") { showCredits = true })
            items.append(.init(title: "Canvas", icon: "film") { showCanvas = true })
        }
        items.append(.init(title: "Queue", icon: "list.bullet") { showQueue = true })
        items.append(.init(title: "Connect to a device", icon: "hifispeaker.2") { showDevices = true })
        if let url = catalogShareURL(track.uri) { items.append(.share(url)) }
        items.append(.init(title: "Sleep timer", icon: "moon.zzz") { showSleep = true })
        items.append(.group("Playback controls", icon: "slider.horizontal.3", items: [
            .init(title: "Volume and playback controls", icon: "slider.horizontal.3") { showPlaybackTools = true },
            .init(title: "Transpose", icon: "pianokeys", disabled: model.player?.isRemotePlayback == true) { showTranspose = true },
            .init(title: "DJ", icon: "waveform", disabled: model.player?.isRemotePlayback == true) { showDJ = true }
        ]))
        if let label = model.player?.formatLabel, !label.isEmpty {
            let hz = model.player?.sampleRate
            let detail = hz.flatMap { $0 > 0 ? "\(String(format: "%g", Double($0) / 1000)) kHz" : nil }
            items.insert(.init(title: label, icon: "waveform", subtitle: detail, disabled: true), at: 0)
        }
        return items
    }

    private var playingContext: (String, String)? {
        guard let state = model.player else { return nil }
        let uri = state.contextUri
        let label = state.contextLabel?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let type: String
        if uri == "spotify:collection:tracks" { type = "PLAYING FROM YOUR LIBRARY" }
        else if uri.hasPrefix("spotify:playlist:") { type = "PLAYING FROM PLAYLIST" }
        else if uri.hasPrefix("spotify:album:") { type = "PLAYING FROM ALBUM" }
        else if uri.hasPrefix("spotify:artist:") { type = "PLAYING FROM ARTIST" }
        else if uri.hasPrefix("spotify:show:") { type = "PLAYING FROM SHOW" }
        else { type = "NOW PLAYING" }
        if !label.isEmpty && label != state.track?.title && !label.hasPrefix("spotify:") {
            return (type, label)
        }
        if uri == "spotify:collection:tracks" { return (type, "Liked Songs") }
        if !uri.isEmpty, let list = model.library?.playlists.first(where: { $0.uri == uri }) {
            return (type, list.title)
        }
        if !uri.isEmpty, let album = state.track?.album, album.uri == uri, !album.name.isEmpty {
            return (type, album.name)
        }
        return nil
    }

    private func playerContent(state: PlayerSnapshot, track: Track, size: CGSize) -> some View {
        let landscape = size.width >= 570 && size.width > size.height && !typeSize.isAccessibilitySize
        let inset: CGFloat = size.width < 360 ? 16 : (appleNative ? 28 : (skin == .glass ? 20 : 24))
        let coverSize = landscape ? max(1, min(338, size.width * 0.34, size.height - 32)) :
            max(1, min(size.width - 2 * inset, 436, typeSize.isAccessibilitySize ? 436 : max(158, size.height - (appleNative ? 308 : 252))))
        return ScrollView {
            if landscape {
                HStack(alignment: .center, spacing: 32) {
                    cover(track, side: coverSize)
                    controlColumn(state, track: track)
                }
                .padding(.vertical, 12).padding(.horizontal, inset)
                .frame(maxWidth: 980, minHeight: size.height)
                .frame(maxWidth: .infinity)
            } else {
                VStack(spacing: 0) {
                    Spacer(minLength: 12)
                    cover(track, side: coverSize)
                    Spacer(minLength: 24)
                    controlColumn(state, track: track)
                }
                .padding(.horizontal, inset).padding(.bottom, 8)
                .frame(maxWidth: 528, minHeight: size.height)
                .frame(maxWidth: .infinity)
            }
        }
        .scrollIndicators(.hidden)
    }

    private func cover(_ track: Track, side: CGFloat) -> some View {
        Artwork(art: track.art, size: side, cornerRadius: skin.artworkCorner(side, flat: 3))
            .shadow(color: .black.opacity(skin == .glass ? 0.29 : 0.21), radius: 15, y: 6)
            .accessibilityHidden(true)
    }

    private func controlColumn(_ state: PlayerSnapshot, track: Track) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            trackInfo(track)
            timeline(state).padding(.top, appleNative ? 9 : 3)
            if appleNative, !state.isSpeech {
                HStack(spacing: 0) {
                    Spacer(minLength: 0)
                    transportButton("backward.end.fill", label: "Previous", action: "previous", enabled: state.permitsPrevious)
                    Spacer(minLength: 0)
                    playButton(state)
                    Spacer(minLength: 0)
                    transportButton("forward.end.fill", label: "Next", action: "next", enabled: state.permitsNext)
                    Spacer(minLength: 0)
                }
                .padding(.top, 9)
                HStack(spacing: 26) {
                    transportButton("shuffle", label: state.shuffle ? "Shuffle on" : "Shuffle off", active: state.shuffle, action: "shuffle", enabled: state.permitsShuffle)
                    transportButton(state.repeat == "track" || state.repeat == "one" ? "repeat.1" : "repeat", label: "Repeat: \(state.repeat)",
                                    active: state.repeat != "off", action: "repeat", enabled: state.permitsRepeat)
                }
                .frame(maxWidth: .infinity)
                .nativeGlassPlate(Capsule())
                .padding(.horizontal, 42).padding(.top, 8)
            } else {
                transport(state).padding(.top, 6)
            }
            actionRow(track)
                .padding(.horizontal, skin == .glass ? 8 : 0)
                .background { if skin == .glass { Color.clear.nativeGlassPlate(Capsule()) } }
                .padding(.top, skin.usesMaterial && (skin != .apple || appleNative) ? 12 : 6)
        }
        .frame(maxWidth: .infinity)
    }

    private func trackInfo(_ track: Track) -> some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 5) {
                Text(track.title)
                    .font(.title.weight(.bold))
                    .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                Text(track.artistNames)
                    .font(.body)
                    .foregroundStyle(palette.muted)
                    .lineLimit(typeSize.isAccessibilitySize ? nil : 1)
            }
            Spacer(minLength: 0)
            if track.uri.hasPrefix("spotify:track:") {
                let saved = model.savedURIs.contains(track.uri)
                Button {
                    Task { await model.setSaved(track.uri, saving: !saved) }
                } label: {
                    Image(systemName: saved ? "checkmark.circle.fill" : "plus.circle")
                        .font(.title2)
                        .foregroundStyle(saved ? palette.play : palette.text)
                        .frame(width: 44, height: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(saved ? "Remove from Library" : "Save to Library")
            }
        }
    }

    private func timeline(_ state: PlayerSnapshot) -> some View {
        let duration = Double(state.durationMs) / 1000
        return PlaybackVisualPosition(clock: model.playbackClock, fallbackMs: state.positionMs,
                                      uri: state.track?.uri, generation: state.playbackGeneration,
                                      interactivelyPaused: isSeeking) { position in
            let canSeek = state.permitsSeek
            let dragging = isSeeking && canSeek
            let value = min(duration, max(0, dragging ? seekSeconds : Double(position) / 1000))
            let fraction = duration > 0 ? value / duration : 0
            VStack(spacing: 0) {
            GeometryReader { proxy in
                let width = max(1, proxy.size.width)
                let thumbX = min(width - 6, max(6, width * CGFloat(fraction)))
                ZStack(alignment: .leading) {
                    Capsule().fill(palette.muted.opacity(0.35)).frame(height: 4)
                    Capsule().fill(isSeeking ? palette.play : palette.text)
                        .frame(width: max(0, width * CGFloat(fraction)), height: 4)
                    Circle().fill(isSeeking ? palette.play : palette.text)
                        .frame(width: isSeeking ? 13 : 10, height: isSeeking ? 13 : 10)
                        .offset(x: thumbX - (isSeeking ? 6.5 : 5))
                }
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
                .gesture(DragGesture(minimumDistance: 0, coordinateSpace: .local)
                    .onChanged { event in
                        guard duration > 0, canSeek, model.player?.permitsSeek == true else { return }
                        if !isSeeking {
                            seekTrack = state.track?.uri
                            seekGeneration = state.playbackGeneration
                            isSeeking = true
                        }
                        seekSeconds = duration * Double(min(1, max(0, event.location.x / width)))
                    }
                    .onEnded { event in
                        guard isSeeking else { return }
                        let final = duration * Double(min(1, max(0, event.location.x / width)))
                        isSeeking = false
                        defer { seekTrack = nil; seekGeneration = nil }
                        guard seekTrack == model.player?.track?.uri,
                              seekGeneration == model.player?.playbackGeneration,
                              model.player?.permitsSeek == true else { return }
                        commitSeek(final, state: state)
                    })
            }
            .frame(height: 44)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Track position")
            .accessibilityValue(Text("\(time(value)) of \(time(duration))"))
            .accessibilityHint(canSeek ? "" : "Seeking is unavailable on this device")
            .accessibilityAdjustableAction { direction in
                guard duration > 0, canSeek, model.player?.permitsSeek == true else { return }
                switch direction {
                case .increment: commitSeek(value + 10, state: state)
                case .decrement: commitSeek(value - 10, state: state)
                @unknown default: break
                }
            }
            HStack {
                Text(time(value))
                Spacer()
                Text(duration > 0 ? "−\(time(duration - value))" : "–:––")
            }
            .font(.caption.monospacedDigit())
            .foregroundStyle(palette.muted)
            .accessibilityHidden(true)
            }
        }
    }

    private func commitSeek(_ seconds: Double, state: PlayerSnapshot) {
        guard state.track?.uri == model.player?.track?.uri,
              state.playbackGeneration == model.player?.playbackGeneration,
              state.durationMs > 0, state.permitsSeek, model.player?.permitsSeek == true else { return }
        let duration = Double(state.durationMs) / 1000
        let bounded = max(0, min(duration, seconds))
        seekSeconds = bounded
        let milliseconds = bounded >= duration ? state.durationMs : UInt64(bounded * 1000)
        Task { await model.send("seek", ["position_ms": milliseconds, "expected_generation": state.playbackGeneration]) }
    }

    @ViewBuilder
    private func transport(_ state: PlayerSnapshot) -> some View {
        HStack(spacing: 0) {
            if state.isSpeech {
                let rates: [Double] = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 2.5, 3]
                RustifyActionMenu(header: .init(title: "Playback speed"), items: rates.map { rate in
                    .init(title: paceText(rate), selected: state.pace == rate) {
                        Task { await model.setPodcastPace(rate) }
                    }
                }) {
                    Text((state.isRemotePlayback ? state.verifiedPlaybackRate : state.pace).map(paceText) ?? "—")
                        .font(.subheadline.weight(.semibold).monospacedDigit())
                        .frame(width: 50, height: 52)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Playback speed")
                .accessibilityIdentifier("player.pace")
                .disabled(!state.permitsPace || model.podcastPacePending)
                .opacity(state.permitsPace && !model.podcastPacePending ? 1 : 0.5)
                Spacer(minLength: 0)
                skipTime(-15, state: state)
                Spacer(minLength: 0)
                playButton(state)
                Spacer(minLength: 0)
                skipTime(15, state: state)
                Spacer(minLength: 0)
                transportButton("forward.end.fill", label: "Next episode", action: "next", enabled: state.permitsNext)
            } else {
                transportButton("shuffle", label: state.shuffle ? "Shuffle on" : "Shuffle off", active: state.shuffle, action: "shuffle", enabled: state.permitsShuffle)
                Spacer(minLength: 0)
                transportButton("backward.end.fill", label: "Previous", action: "previous", enabled: state.permitsPrevious)
                Spacer(minLength: 0)
                playButton(state)
                Spacer(minLength: 0)
                transportButton("forward.end.fill", label: "Next", action: "next", enabled: state.permitsNext)
                Spacer(minLength: 0)
                transportButton(state.repeat == "track" || state.repeat == "one" ? "repeat.1" : "repeat", label: "Repeat: \(state.repeat)",
                                active: state.repeat != "off", action: "repeat", enabled: state.permitsRepeat)
            }
        }
        .frame(maxWidth: .infinity)
    }

    private func paceText(_ rate: Double) -> String { String(format: "%g×", rate) }

    private func playButton(_ state: PlayerSnapshot) -> some View {
        Button { Task { await model.send("toggle_pause") } } label: {
            Image(systemName: state.isTransportOn ? "pause.fill" : "play.fill")
                .font(.system(size: appleNative ? 37 : 27, weight: .bold))
                .offset(x: state.isTransportOn ? 0 : 1)
                .foregroundStyle(appleNative ? palette.text : palette.inverseText)
                .frame(width: 64, height: 64)
                .background(appleNative ? Color.clear : palette.text, in: Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(state.isTransportOn ? "Pause" : "Play")
        .accessibilityIdentifier("player.play")
        .disabled(!state.permitsToggle).opacity(state.permitsToggle ? 1 : 0.38)
    }

    private func skipTime(_ seconds: Double, state: PlayerSnapshot) -> some View {
        Button { Task { await model.seekRelative(seconds) } } label: {
            Image(systemName: seconds < 0 ? "gobackward.15" : "goforward.15")
                .font(.system(size: 27, weight: .medium)).frame(width: 44, height: 52)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(seconds < 0 ? "Back 15 seconds" : "Forward 15 seconds")
        .accessibilityIdentifier(seconds < 0 ? "player.back15" : "player.forward15")
        .disabled(!state.permitsSeek || state.durationMs == 0)
        .opacity(state.permitsSeek && state.durationMs > 0 ? 1 : 0.38)
    }

    private func transportButton(_ symbol: String, label: String, active: Bool = false,
                                 action: String, enabled: Bool = true) -> some View {
        Button { Task { await model.send(action) } } label: {
            Image(systemName: symbol)
                .font(.system(size: (action == "next" || action == "previous") ? (appleNative ? 30 : 25) : 20, weight: .medium))
                .foregroundStyle(active ? palette.play : palette.text)
                .frame(width: 44, height: 52)
                .overlay(alignment: .bottom) {
                    if active { Circle().fill(palette.play).frame(width: 4, height: 4) }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .disabled(!enabled).opacity(enabled ? 1 : 0.38)
    }

    private func volumeControls(_ state: PlayerSnapshot) -> some View {
        VStack(spacing: 14) {
            HStack(spacing: 12) {
                Image(systemName: "speaker.fill").accessibilityHidden(true)
                Slider(value: $volume, in: 0...1) { editing in
                    isChangingVolume = editing
                    if !editing && state.permitsVolume { Task { await model.send("volume", ["value": volume]) } }
                }
                .tint(palette.play)
                .disabled(!state.permitsVolume).opacity(state.permitsVolume ? 1 : 0.38)
                .accessibilityLabel("Volume")
                Image(systemName: "speaker.wave.3.fill").accessibilityHidden(true)
            }
            .font(.caption)
            .foregroundStyle(palette.muted)
            HStack {
                Button(state.abRepeat == "off" ? "Set A" : state.abRepeat == "start" ? "Set B" : "Clear A–B",
                       systemImage: "repeat.1") {
                    let action = state.abRepeat == "off" ? "start" : state.abRepeat == "start" ? "end" : "clear"
                    Task { await model.send("ab_repeat", ["action": action]) }
                }
                .buttonStyle(.bordered)
                .disabled(!state.abRepeatAvailable || state.isRemotePlayback)
                Spacer()
                if state.djSpeaking {
                    Label("DJ speaking", systemImage: "sparkles")
                        .font(.caption)
                        .foregroundStyle(palette.muted)
                }
            }
        }
    }

    private func actionRow(_ track: Track) -> some View {
        HStack(spacing: 4) {
            Button { showDevices = true } label: {
                if let state = model.player, state.isRemotePlayback {
                    HStack(spacing: 5) {
                        Image(systemName: "hifispeaker.2").font(.system(size: 20))
                        Text(state.remoteDeviceName ?? "Spotify device").font(.caption.weight(.medium)).lineLimit(1)
                    }
                    .foregroundStyle(palette.accent)
                    .frame(minHeight: 44).contentShape(Rectangle())
                } else {
                    footerIcon("hifispeaker.2")
                }
            }
            .buttonStyle(.plain)
            .accessibilityLabel(model.player?.remoteDeviceName.map { "Devices, playing on \($0)" } ?? "Devices")
            .accessibilityIdentifier("player.devices")
            Spacer()
            if let url = catalogShareURL(track.uri) {
                ShareLink(item: url) { footerIcon("square.and.arrow.up") }
                    .buttonStyle(.plain).accessibilityLabel("Share")
            }
            Button { showQueue = true } label: { footerIcon("list.bullet") }
                .buttonStyle(.plain).accessibilityLabel("Queue").accessibilityIdentifier("player.queue")
        }
    }

    private func footerIcon(_ symbol: String) -> some View {
        Image(systemName: symbol).font(.system(size: 20, weight: .regular))
            .foregroundStyle(palette.text)
            .frame(width: 44, height: 44).contentShape(Rectangle())
    }

    private func time(_ seconds: Double) -> String {
        let count = max(0, Int(seconds))
        return "\(count / 60):\(String(format: "%02d", count % 60))"
    }
}

struct SleepTimerView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            CatalogForm {
                Section {
                    LabeledContent("Current timer", value: model.sleepTimerDescription)
                    ForEach([5, 10, 15, 30, 45, 60], id: \.self) { minutes in
                        Button("\(minutes) minutes") {
                            model.setSleepTimer(minutes: minutes)
                            dismiss()
                        }
                    }
                    Button("End of current track") {
                        model.setSleepTimerForTrack()
                        dismiss()
                    }
                    .disabled(model.player?.track == nil)
                }
                if model.sleepTimerDescription != "Off" {
                    Section {
                        Button("Turn off timer", role: .destructive) {
                            model.clearSleepTimer()
                            dismiss()
                        }
                    }
                }
            }
            .navigationTitle("Sleep timer")
            .nativeThemeScreen()
        }
        .presentationDetents([.medium])
    }
}

struct ConnectView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.dismiss) private var dismiss
    @State private var devices: ConnectDevices?
    @State private var localReceiver: LocalConnectReceiver?
    @State private var remote: RemotePlayback?
    @State private var loadError: String?
    @State private var refreshError: String?
    @State private var commandError: String?
    @State private var loading = false
    @State private var pendingDeviceID: String?
    @State private var mutating = false
    @State private var volume = 0.0
    @State private var changingVolume = false
    @State private var receiverObservedAt = Date()

    private var currentID: String? {
        if connectDisabled { return nil }
        if let remote { return remote.active ? remote.deviceId : nil }
        return devices?.devices.first(where: \.isActive)?.id
    }

    private var currentDevice: ConnectDevices.Device? { devices?.devices.first(where: { $0.id != nil && $0.id == currentID }) }
    private var onThisPhone: Bool { currentID != nil && (currentID == localReceiver?.localId || remote?.isLocal == true || currentDevice?.isLocal == true) }
    private var connectDisabled: Bool { localReceiver?.enabled == false }
    private var commandsOnHold: Bool { connectDisabled || (localReceiver?.retryAfterSeconds ?? 0) > 0 || localReceiver?.quotaExceeded == true }
    private var refreshOnHold: Bool {
        connectDisabled || localReceiver == nil ||
        (localReceiver?.retryAfterSeconds ?? 0) > 0 ||
        (localReceiver?.quotaExceeded == true &&
         (localReceiver?.quotaProbeAllowed == false || (localReceiver?.quotaProbeWait ?? 0) > 0))
    }
    private var discovering: Bool { loading || localReceiver?.publicRefreshing == true }
    private var otherDevices: [ConnectDevices.Device] {
        if connectDisabled { return [] }
        var seen = Set<String>()
        // Registration alone does not prove that the local endpoint is eligible for transfer.
        // The chooser lists the authoritative cluster devices only.
        return (devices?.devices ?? []).filter { row in
            guard row.id != currentID || currentID == nil else { return false }
            if let id = row.id { return seen.insert(id).inserted }
            return true
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 23) {
                HStack {
                    Spacer()
                    Button { dismiss() } label: {
                        Image(systemName: "xmark").font(.system(size: 20, weight: .medium))
                            .frame(width: 44, height: 44)
                            .background { if skin == .glass { Color.clear.nativeGlassPlate(Circle()) } }
                    }.buttonStyle(.plain).accessibilityLabel("Close devices").accessibilityIdentifier("connect.close")
                }
                currentPanel
                VStack(alignment: .leading, spacing: 10) {
                    HStack(spacing: 8) {
                        Text(currentID == nil ? "Select a device" : "Select another device")
                            .font(.headline).accessibilityAddTraits(.isHeader)
                        if discovering { ProgressView().controlSize(.small).accessibilityLabel("Checking for devices") }
                        Spacer()
                    }
                    if otherDevices.isEmpty {
                        if pendingDeviceID == nil && !discovering {
                            Text(connectDisabled ? "Spotify Connect is turned off. You can enable it in Settings." : "No other Spotify Connect devices are available. Make sure another eligible device is signed into your account.")
                                .font(.subheadline).foregroundStyle(palette.muted)
                        }
                    } else {
                        ForEach(Array(otherDevices.enumerated()), id: \.offset) { _, item in
                            deviceRow(item)
                        }
                    }
                }
                if let commandError {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Couldn’t complete your request").font(.subheadline.bold())
                        Text(commandError).font(.footnote).foregroundStyle(palette.muted)
                    }.accessibilityElement(children: .combine)
                }
                if let loadError {
                    Text(loadError).font(.footnote).foregroundStyle(palette.muted)
                }
                if let refreshError, refreshError != localReceiver?.publicStatus {
                    Label(refreshError, systemImage: "exclamationmark.circle")
                        .font(.footnote).foregroundStyle(palette.muted)
                }
                if let receiver = localReceiver {
                    if !receiver.connected && !commandsOnHold {
                        Text("This iPhone isn’t available to receive playback right now.")
                            .font(.footnote).foregroundStyle(palette.muted)
                    }
                    if receiver.publicConnected == false, let message = receiver.publicStatus, !message.isEmpty, !commandsOnHold {
                        Label(message, systemImage: "info.circle")
                            .font(.footnote).foregroundStyle(palette.muted)
                    }
                }
                if !connectDisabled && localReceiver?.quotaExceeded == true {
                    VStack(alignment: .leading, spacing: 6) {
                        Label("Spotify's request limit has been reached. Remote controls are unavailable.", systemImage: "exclamationmark.circle")
                            .font(.footnote).foregroundStyle(palette.muted)
                        if localReceiver?.quotaProbeAllowed == false {
                            Text("Spotify did not provide a reset time. Refresh is unavailable until access is restored.")
                                .font(.footnote).foregroundStyle(palette.muted)
                        } else if let wait = localReceiver?.quotaProbeWait, wait > 0 {
                            TimelineView(.periodic(from: .now, by: 1)) { clock in
                                let elapsed = UInt64(max(0, clock.date.timeIntervalSince(receiverObservedAt)))
                                let left = wait > elapsed ? wait - elapsed : 0
                                if left > 0 {
                                    Text("You can check again in \(left / 60)m \(left % 60)s.")
                                        .font(.footnote).foregroundStyle(palette.muted)
                                }
                            }
                        }
                    }
                } else if !connectDisabled && commandsOnHold, let wait = localReceiver?.retryAfterSeconds {
                    TimelineView(.periodic(from: .now, by: 1)) { clock in
                        let elapsed = UInt64(max(0, clock.date.timeIntervalSince(receiverObservedAt)))
                        let left = wait > elapsed ? wait - elapsed : 0
                        if left > 0 {
                            Label("Spotify asked us to wait. Try again in \(left / 60)m \(left % 60)s.", systemImage: "clock")
                                .font(.footnote).foregroundStyle(palette.muted)
                        }
                    }
                }
                Button {
                    Task { await refreshDevices() }
                } label: {
                    Label("Refresh devices", systemImage: "arrow.clockwise")
                        .font(.subheadline.weight(.medium)).foregroundStyle(palette.text)
                        .frame(minHeight: 44)
                }
                .buttonStyle(.plain)
                .disabled(discovering || mutating || pendingDeviceID != nil || refreshOnHold)
                .accessibilityIdentifier("connect.refresh")
            }
            .padding(.horizontal, 20).padding(.bottom, 25)
        }
        .foregroundStyle(palette.text)
        .background(palette.chromeBackground.opacity(skin == .glass && !palette.prefersOpaqueMaterial ? 0.75 : 1))
        .refreshable { await refreshDevices() }
        .presentationDetents([.large])
        .presentationContentInteraction(.scrolls)
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(skin == .glass ? 32 : 20)
        .presentationBackground(skin == .glass && !palette.prefersOpaqueMaterial ? AnyShapeStyle(.regularMaterial) : AnyShapeStyle(palette.chromeBackground))
        .task {
            await load()
            // A quota recovery probe is an explicit user action, never an automatic
            // consequence of reopening this sheet.
            if localReceiver?.quotaExceeded != true { await refreshDevices() }
            // Poll cached observations only. Discovery is explicit/coalesced in the bridge.
            while !Task.isCancelled {
                await load()
                let retry = localReceiver?.retryAfterSeconds ?? 0
                do { try await Task.sleep(for: .seconds(retry > 0 ? min(8, Int(retry)) : 3)) }
                catch { break }
            }
        }
    }

    private var currentPanel: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .center, spacing: 16) {
                Image(systemName: onThisPhone ? "iphone" : icon(currentDevice?.type ?? "speaker"))
                    .font(.system(size: 29, weight: .medium))
                    .foregroundStyle(currentID == nil ? palette.muted : palette.accent)
                    .frame(width: 37)
                VStack(alignment: .leading, spacing: 5) {
                    Text(loadError == nil ? "Current device" : "Last known device").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                    Text(connectDisabled ? "Connect off" : (onThisPhone ? "This iPhone" : (remote?.active == true ? (remote?.deviceName ?? currentDevice?.name ?? "Spotify device") : (currentDevice?.name ?? "No active device"))))
                        .font(.body.weight(.medium))
                        .foregroundStyle(currentID == nil ? palette.muted : palette.accent)
                        .accessibilityIdentifier("connect.current")
                }
                Spacer(minLength: 0)
            }
            if currentID == nil && otherDevices.contains(where: { $0.id != nil && $0.id == localReceiver?.preferredDeviceId && ($0.canTransfer ?? !$0.isRestricted) }) {
                Text("Your selected device is set for the next playback.")
                    .font(.caption).foregroundStyle(palette.muted)
            }
            if !connectDisabled, !onThisPhone, let remote, remote.active {
                if let title = remote.title, !title.isEmpty {
                    Text([title, remote.artists].compactMap { $0 }.joined(separator: " · "))
                        .font(.caption).foregroundStyle(palette.muted)
                }
                if remote.supportsVolume == true {
                    HStack(spacing: 12) {
                        Image(systemName: "speaker")
                        Slider(value: $volume, in: 0...100) { editing in
                            changingVolume = editing
                            if !editing { Task { await control("volume", value: Int(volume.rounded())) } }
                        }
                        .tint(palette.accent)
                        .accessibilityLabel("Device volume")
                        .accessibilityIdentifier("connect.volume")
                        Image(systemName: "speaker.wave.3")
                    }
                    .disabled(mutating || pendingDeviceID != nil || commandsOnHold || remote.controlsAvailable == false || loadError != nil)
                }
            }
        }
        .padding(17)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background {
            if skin == .glass { Color.clear.nativeGlassPlate(RoundedRectangle(cornerRadius: 23)) }
            else {
                RoundedRectangle(cornerRadius: 16)
                    .fill(LinearGradient(colors: [palette.accent.opacity(currentID == nil ? 0.035 : 0.11), palette.elevatedSurface],
                                         startPoint: .topLeading, endPoint: .bottomTrailing))
            }
        }
    }

    private func icon(_ type: String) -> String {
        let kind = type.lowercased()
        if kind.contains("phone") || kind.contains("smartphone") { return "iphone" }
        if kind.contains("tablet") { return "ipad" }
        if kind.contains("computer") || kind.contains("desktop") { return "desktopcomputer" }
        if kind.contains("tv") { return "tv" }
        if kind.contains("car") || kind.contains("automobile") { return "car" }
        if kind.contains("cast") { return "hifispeaker.2" }
        return "hifispeaker"
    }

    private func deviceRow(_ item: ConnectDevices.Device) -> some View {
        let local = item.isLocal == true || (item.id != nil && item.id == localReceiver?.localId)
        let canTransfer = item.canTransfer ?? !item.isRestricted
        let pending = item.id != nil && item.id == pendingDeviceID
        let preferred = !connectDisabled && currentID == nil && item.id != nil && item.id == localReceiver?.preferredDeviceId
        return Button {
            guard let id = item.id else { return }
            Task { await transfer(to: id) }
        } label: {
            HStack(spacing: 18) {
                Image(systemName: local ? "iphone" : icon(item.type)).font(.title2).frame(width: 32)
                VStack(alignment: .leading, spacing: 3) {
                    Text(local ? "This iPhone" : item.name).font(.body).foregroundStyle(palette.text)
                    if pending { Text(currentID == nil ? "Selecting…" : "Connecting…").font(.subheadline).foregroundStyle(palette.muted) }
                    else if !canTransfer { Text("Unavailable").font(.subheadline).foregroundStyle(palette.muted) }
                    else if preferred { Text("Play here next").font(.subheadline).foregroundStyle(palette.accent) }
                    else if item.isRestricted { Text("Limited playback controls").font(.subheadline).foregroundStyle(palette.muted) }
                }
                Spacer(minLength: 0)
                if pending { ProgressView().controlSize(.regular) }
                else if preferred { Image(systemName: "checkmark").foregroundStyle(palette.accent).accessibilityHidden(true) }
            }
            .frame(minHeight: 60, alignment: .leading).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(item.id == nil || !canTransfer || pendingDeviceID != nil || commandsOnHold || mutating || loadError != nil)
        .accessibilityAddTraits(preferred ? [.isSelected] : [])
        .accessibilityIdentifier("connect.device." + (item.id ?? item.name))
    }

    private func load() async {
        guard !loading, !mutating, pendingDeviceID == nil, !Task.isCancelled else { return }
        loading = true
        defer { loading = false }
        await refreshSnapshot()
    }

    private func refreshDevices() async {
        guard !loading, !mutating, pendingDeviceID == nil, !refreshOnHold, !Task.isCancelled else { return }
        loading = true
        defer { loading = false }
        do {
            let _: EmptyResult = try await RustService.shared.call("connect_refresh")
            if !Task.isCancelled { refreshError = nil }
        } catch {
            if !Task.isCancelled { refreshError = error.localizedDescription }
        }
        await refreshSnapshot()
    }

    private func refreshSnapshot() async {
        do {
            let value: LocalConnectReceiver = try await RustService.shared.call("connect_receiver_status")
            guard !Task.isCancelled else { return }
            receiverObservedAt = Date()
            localReceiver = value
            if !value.enabled {
                devices = nil
                remote = nil
                loadError = nil
                refreshError = nil
                commandError = nil
                return
            }
            if value.publicConnected == true && value.quotaExceeded != true && (value.retryAfterSeconds ?? 0) == 0 {
                refreshError = nil
            }
            if (value.retryAfterSeconds ?? 0) > 0, commandError?.contains("(429)") == true { commandError = nil }
            let discovered = try await model.connectDevices()
            let state = try await model.remotePlayback()
            guard !Task.isCancelled else { return }
            devices = discovered
            remote = state
            if !changingVolume { volume = min(100, max(0, Double(state.volumePercent ?? 0))) }
            loadError = nil
        } catch {
            if !Task.isCancelled { loadError = error.localizedDescription }
        }
    }

    private func transfer(to id: String) async {
        guard pendingDeviceID == nil, !mutating, !commandsOnHold, loadError == nil, currentID != id,
              currentID != nil || localReceiver?.preferredDeviceId != id else { return }
        pendingDeviceID = id
        commandError = nil
        do {
            try await model.selectConnectDevice(id)
            // The shared model waits for the actual active endpoint. Never claim success early.
            await refreshSnapshot()
        } catch { commandError = error.localizedDescription }
        pendingDeviceID = nil
    }

    private func control(_ command: String, value: Int? = nil) async {
        guard !mutating, !commandsOnHold, pendingDeviceID == nil, loadError == nil else { return }
        mutating = true
        do {
            try await model.controlRemote(command, deviceID: currentID, value: value)
            commandError = nil
        } catch { commandError = error.localizedDescription }
        mutating = false
        await load()
    }
}

struct DJView: View {
    @Environment(\.nativePalette) private var palette
    @EnvironmentObject private var model: AppModel
    @State private var request = ""
    @State private var requestID: String?
    private var busy: Bool { requestID != nil }
    @State private var autoSkipVoice = false

    var body: some View {
        NavigationStack {
            CatalogForm {
                Section {
                    Text("Ask DJ for a mood, genre, or idea. DJ is available only for eligible accounts.")
                        .foregroundStyle(palette.muted)
                    Button("Let DJ pick", systemImage: "sparkles") {
                        Task { await run("dj_start") }
                    }
                    .buttonStyle(CatalogActionStyle(emphasis: true))
                    .disabled(busy)
                }
                Section("Request") {
                    TextField("What would you like to hear?", text: $request, axis: .vertical)
                        .lineLimit(2...4)
                        .accessibilityIdentifier("dj.request")
                    Button("Send to DJ", systemImage: "arrow.up") {
                        Task { await run("dj_request", request) }
                    }
                    .disabled(busy || request.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .accessibilityIdentifier("dj.send")
                    if busy {
                        HStack {
                            ProgressView()
                            Text("Waiting for DJ…").foregroundStyle(palette.muted)
                            Spacer()
                            Button("Cancel") { cancel() }.accessibilityIdentifier("dj.cancel")
                        }
                    }
                }
                Section {
                    Toggle("Auto-skip voice", isOn: $autoSkipVoice)
                        .onChange(of: autoSkipVoice) { _, enabled in
                            Task { await model.setDJAutoSkip(enabled) }
                        }
                    if model.player?.djSpeaking == true {
                        Button("Skip speech", systemImage: "forward.end.fill") {
                            Task { await model.send("dj_skip_voice") }
                        }
                    }
                    Button("Load more DJ tracks", systemImage: "forward.end") {
                        Task { await run("dj_more") }
                    }
                    .disabled(busy || model.player?.contextUri != "spotify:playlist:37i9dQZF1EYkqdzj48dyYq")
                }
            }
            .navigationTitle("Spotify DJ")
            .nativeThemeScreen()
        }
        .task { autoSkipVoice = UserDefaults.standard.bool(forKey: "djAutoSkipVoice") }
        .onDisappear { cancel() }
        .presentationDetents([.medium, .large])
    }

    private func run(_ action: String, _ text: String? = nil) async {
        guard requestID == nil else { return }
        let id = UUID().uuidString
        requestID = id
        await model.requestDJ(action, text: text, requestID: id)
        if requestID == id { requestID = nil }
    }

    private func cancel() {
        guard let id = requestID else { return }
        requestID = nil
        Task { await model.cancelDJ(id) }
    }
}

struct CanvasView: View {
    @EnvironmentObject private var model: AppModel
    @State private var canvas: CanvasData?
    @State private var loadError: String?

    var body: some View {
        NavigationStack {
            Group {
                if let url = canvas?.url.flatMap(URL.init(string:)) {
                    if canvas?.kind.lowercased().contains("video") == true {
                        LoopingVideo(url: url)
                    } else {
                        AsyncImage(url: url) { image in
                            image.resizable().scaledToFit()
                        } placeholder: {
                            ProgressView()
                        }
                    }
                } else if let loadError {
                    ContentUnavailableView("Canvas unavailable", systemImage: "film",
                                           description: Text(loadError))
                } else {
                    ContentUnavailableView("No Canvas for this track", systemImage: "film")
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(canvas?.url.flatMap(URL.init(string:)) != nil ? Color.black : Color.clear)
            .navigationTitle("Canvas")
            .nativeThemeScreen()
        }
        .task(id: model.player?.track?.uri) {
            guard let uri = model.player?.track?.uri else { return }
            canvas = nil
            loadError = nil
            do { canvas = try await model.loadCanvas(uri) }
            catch { loadError = error.localizedDescription }
        }
    }
}

private struct LoopingVideo: UIViewRepresentable {
    let url: URL

    func makeUIView(context: Context) -> VideoLayerView { VideoLayerView(url: url) }
    func updateUIView(_ uiView: VideoLayerView, context: Context) { uiView.load(url) }
}

private final class VideoLayerView: UIView {
    override class var layerClass: AnyClass { AVPlayerLayer.self }
    private var player: AVPlayer?
    private var observer: NSObjectProtocol?
    private var currentURL: URL?

    init(url: URL) {
        super.init(frame: .zero)
        load(url)
    }

    required init?(coder: NSCoder) { nil }

    func load(_ url: URL) {
        guard currentURL != url else { return }
        if let observer { NotificationCenter.default.removeObserver(observer) }
        player?.pause()
        currentURL = url
        let item = AVPlayerItem(url: url)
        let player = AVPlayer(playerItem: item)
        player.isMuted = true
        (layer as? AVPlayerLayer)?.videoGravity = .resizeAspectFill
        (layer as? AVPlayerLayer)?.player = player
        observer = NotificationCenter.default.addObserver(forName: .AVPlayerItemDidPlayToEndTime,
                                                          object: item, queue: .main) { [weak player] _ in
            player?.seek(to: .zero)
            player?.play()
        }
        self.player = player
        player.play()
    }

    deinit {
        if let observer { NotificationCenter.default.removeObserver(observer) }
        player?.pause()
    }
}

struct QueueView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativeReduceMotion) private var reduceNativeMotion
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.dismiss) private var dismiss
    @State private var editMode: EditMode = .inactive
    @State private var detent: PresentationDetent = .large
    @State private var showTimer = false
    @State private var queueVisibilityID = UUID()
    @State private var queuePresented = false
    @State private var requestedOpeningRefresh = false

    var body: some View {
        let snapshot = model.player
        let upcoming = snapshot?.upcoming ?? []
        let groups = grouped(snapshot?.upcomingItems ?? [])
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                Button { dismiss() } label: {
                    Image(systemName: "chevron.down").font(.system(size: 20, weight: .medium))
                        .frame(width: 44, height: 44)
                }
                .accessibilityLabel("Close queue")
                Text("Queue").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                Spacer()
                if snapshot?.canEditUpcoming == true && groups.contains(where: { $0.rows.count > 1 }) {
                    Button(editMode == .active ? "Done" : "Edit") {
                        if reduceNativeMotion { editMode = editMode == .active ? .inactive : .active }
                        else { withAnimation { editMode = editMode == .active ? .inactive : .active } }
                    }
                    .font(.subheadline.weight(.semibold)).frame(minHeight: 44)
                    .accessibilityIdentifier("queue.edit")
                }
            }
            .buttonStyle(.plain).padding(.horizontal, 12).padding(.top, 9)
            if let current = model.player?.track {
                VStack(alignment: .leading, spacing: 9) {
                    sectionHeading("Now playing")
                    HStack(spacing: 12) {
                        Artwork(art: current.art, size: 52, cornerRadius: skin.artworkCorner(52, flat: 3))
                        VStack(alignment: .leading, spacing: 3) {
                            Text(current.title).font(.body.weight(.medium)).foregroundStyle(palette.play)
                                .lineLimit(typeSize.isAccessibilitySize ? nil : 1)
                            Text(current.artistNames).font(.subheadline).foregroundStyle(palette.muted)
                                .lineLimit(typeSize.isAccessibilitySize ? nil : 1)
                        }
                        .accessibilityElement(children: .combine)
                        Spacer()
                        let playing = model.player?.isTransportOn == true
                        Button { Task { await model.send("toggle_pause") } } label: {
                            Image(systemName: playing ? "pause.circle.fill" : "play.circle.fill")
                                .font(.system(size: 24)).frame(width: 44, height: 44)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(playing ? "Pause" : "Play")
                        .disabled(model.player?.permitsToggle == false)
                        .opacity(model.player?.permitsToggle == false ? 0.38 : 1)
                    }
                }
                .padding(.horizontal, 16).padding(.top, 8).padding(.bottom, 12)
            }
            sectionHeading("Up next · \(upcoming.count)")
                .padding(.horizontal, 16).padding(.vertical, 6)
            if upcoming.isEmpty {
                Text("No tracks queued").font(.body).foregroundStyle(palette.muted)
                    .padding(.horizontal, 16).padding(.vertical, 8)
                Spacer()
            } else {
                List {
                    if let snapshot, snapshot.canEditUpcoming, !groups.isEmpty {
                        ForEach(groups) { group in
                            Section {
                                ForEach(group.rows) { item in
                                    TrackRow(track: item.track, canStart: true, representsUpcoming: true) { play(item, snapshot: snapshot) }
                                        .accessibilityIdentifier("queue.item.\(item.source).\(item.sourceIndex)")
                                }
                                .onMove { source, destination in
                                    move(source, to: destination, rows: group.rows, snapshot: snapshot)
                                }
                                .listRowBackground(Color.clear).listRowSeparator(.hidden)
                                .listRowInsets(EdgeInsets(top: 1, leading: 16, bottom: 1, trailing: 12))
                            } header: {
                                sectionHeading(group.title).accessibilityIdentifier("queue.group.\(group.source)")
                            }
                        }
                    } else {
                        ForEach(Array(upcoming.enumerated()), id: \.offset) { _, track in
                            TrackRow(track: track, canStart: false, representsUpcoming: true) {}
                                .listRowBackground(Color.clear).listRowSeparator(.hidden)
                                .listRowInsets(EdgeInsets(top: 1, leading: 16, bottom: 1, trailing: 12))
                        }
                    }
                }
                .listStyle(.plain)
                .scrollContentBackground(.hidden)
                .environment(\.editMode, $editMode)
            }
            if let player = model.player {
                HStack(spacing: 8) {
                    footer("Shuffle", symbol: "shuffle", active: player.shuffle) { Task { await model.send("shuffle") } }
                        .disabled(!player.permitsShuffle).opacity(player.permitsShuffle ? 1 : 0.38)
                    footer("Repeat", symbol: player.repeat == "track" ? "repeat.1" : "repeat",
                           active: player.repeat != "off") { Task { await model.send("repeat") } }
                        .disabled(!player.permitsRepeat).opacity(player.permitsRepeat ? 1 : 0.38)
                    footer("Timer", symbol: "moon.zzz", active: model.sleepTimerDescription != "Off") { showTimer = true }
                }
                .padding(.horizontal, 16).padding(.vertical, 8)
            }
        }
        .foregroundStyle(palette.text)
        .nativeThemeScreen()
        .presentationDetents([.medium, .large], selection: $detent)
        .presentationDragIndicator(.visible)
        .sheet(isPresented: $showTimer) { SleepTimerView() }
        .onAppear {
            model.queueDidAppear(queueVisibilityID)
            queuePresented = true
        }
        .onDisappear {
            queuePresented = false
            model.queueDidDisappear(queueVisibilityID)
        }
        .task(id: queuePresented) {
            guard queuePresented, !requestedOpeningRefresh, !Task.isCancelled else { return }
            requestedOpeningRefresh = true
            await model.refreshRemoteQueueOnOpen(queueVisibilityID)
        }
        .onChange(of: model.player?.remoteDeviceId) { _, _ in editMode = .inactive }
    }

    private struct QueueGroup: Identifiable {
        let source: String
        let title: String
        let rows: [UpcomingQueueRow]
        var id: String { source }
    }

    private func grouped(_ items: [UpcomingQueueRow]) -> [QueueGroup] {
        [("queue", "Next in queue"), ("context", "Next from context"), ("autoplay", "Autoplay")].compactMap { source, label in
            let rows = items.filter { $0.source == source }
            return rows.isEmpty ? nil : QueueGroup(source: source, title: label, rows: rows)
        }
    }

    private func stillCurrent(_ old: PlayerSnapshot) -> Bool {
        guard let now = model.player, now.canEditUpcoming else { return false }
        return now.playbackGeneration == old.playbackGeneration && now.contextRevision == old.contextRevision &&
            now.upcomingRevision == old.upcomingRevision
    }

    private func play(_ item: UpcomingQueueRow, snapshot: PlayerSnapshot) {
        guard stillCurrent(snapshot), let payload = item.guardPayload(for: snapshot) else { return }
        Task { await model.send("play_upcoming", ["item_guard": payload]) }
    }

    private func move(_ offsets: IndexSet, to destination: Int, rows: [UpcomingQueueRow], snapshot: PlayerSnapshot) {
        guard stillCurrent(snapshot), offsets.count == 1, let from = offsets.first, rows.indices.contains(from) else { return }
        let to = destination > from ? destination - 1 : destination
        guard from != to, rows.indices.contains(to),
              let a = rows[from].guardPayload(for: snapshot), let b = rows[to].guardPayload(for: snapshot) else { return }
        Task { await model.send("queue_move", ["from_guard": a, "to_guard": b]) }
    }

    private func sectionHeading(_ title: String) -> some View {
        Text(title).font(.subheadline.bold()).foregroundStyle(palette.text)
            .accessibilityAddTraits(.isHeader)
    }

    private func footer(_ title: String, symbol: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(spacing: 4) {
                Image(systemName: symbol).font(.body.weight(.medium))
                Text(title).font(.caption.weight(.medium)).lineLimit(typeSize.isAccessibilitySize ? nil : 1)
            }
            .padding(.vertical, 6).frame(maxWidth: .infinity, minHeight: 48)
            .foregroundStyle(active ? palette.play : palette.text)
            .background {
                if skin == .glass { Color.clear.nativeGlassPlate(RoundedRectangle(cornerRadius: 13)) }
                else { RoundedRectangle(cornerRadius: 5).fill(palette.elevatedSurface) }
            }
        }
        .buttonStyle(.plain).accessibilityAddTraits(active ? [.isSelected] : [])
    }
}

struct LyricsView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.dismiss) private var dismiss
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.nativeReduceMotion) private var reduceNativeMotion
    @Environment(\.scenePhase) private var scenePhase
    @ScaledMetric(relativeTo: .title2) private var baseLyricSize: CGFloat = 26
    @State private var followsPlayback = true
    @State private var showOptions = false
    @AppStorage("lyrics.showFurigana") private var showFurigana = true
    @AppStorage("lyrics.showRomanization") private var showRomanization = false
    @AppStorage("lyrics.mode") private var mode = "fill"
    @AppStorage("lyrics.offsetMs") private var offsetMs = 0
    @AppStorage("lyrics.size") private var size = 1
    @State private var document: PreparedLyricsDocument?
    @State private var loadedURI: String?
    @State private var loadError: String?
    @State private var activeLine = -1
    @State private var anchor = PlaybackClockAnchor.empty

    private struct CursorKey: Hashable {
        let document: UUID?
        let uri: String?
        let generation: UInt64?
        let confirmed: UInt64
        let measuredAt: TimeInterval
        let advancing: Bool
        let rate: Double
        let offset: Int
        let foreground: Bool
    }

    private var fontSize: CGFloat { baseLyricSize * [0.81, 1.0, 1.23][max(0, min(2, size))] }

    var body: some View {
        let uri = model.player?.track?.uri
        let generation = model.player?.playbackGeneration
        let shown = loadedURI == uri ? document : nil
        let style = LyricStyle(fontSize: fontSize, mode: mode, furigana: showFurigana,
                               romanization: showRomanization, rtl: shown?.rtl == true, offset: offsetMs)
        return NavigationStack {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 20) {
                        if let track = model.player?.track {
                            HStack(spacing: 10) {
                                Artwork(art: track.art, size: 42)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(track.title).font(.headline)
                                    Text(track.artistNames).font(.subheadline).foregroundStyle(palette.muted)
                                }
                            }
                            .accessibilityElement(children: .combine)
                            .padding(.bottom, 5)
                        }
                        if let shown, !shown.lines.isEmpty {
                            ForEach(shown.lines.indices, id: \.self) { index in
                                let line = shown.lines[index]
                                let row = PreparedLyricRow(line: line, style: style, timed: shown.timed,
                                                           current: shown.timed && shown.contains(index, primary: activeLine),
                                                           clock: model.playbackClock, uri: uri, generation: generation,
                                                           fallbackPosition: model.player?.positionMs ?? 0)
                                if shown.timed && model.player?.permitsSeek == true {
                                    Button {
                                        // A row from a prior song must never seek the new one.
                                        guard uri == model.player?.track?.uri,
                                              generation == model.player?.playbackGeneration,
                                              model.player?.permitsSeek == true else { return }
                                        model.playbackClock.suspend()
                                        let position = lyricPosition(line.startMs, offset: -max(-5000, min(5000, offsetMs)))
                                        Task { await model.send("seek", ["position_ms": position, "expected_generation": generation ?? 0]) }
                                    } label: { row.equatable() }
                                    .buttonStyle(.plain)
                                    .accessibilityAddTraits(shown.contains(index, primary: activeLine) ? .isSelected : [])
                                    .accessibilityHint("Seek to this line")
                                    .accessibilityIdentifier("lyrics.line.\(index)")
                                    .id(index)
                                } else {
                                    row.equatable().accessibilityIdentifier("lyrics.line.\(index)").id(index)
                                }
                            }
                            if let provider = shown.provider {
                                Text(provider).font(.caption).foregroundStyle(palette.muted)
                            }
                        } else if shown != nil || loadError != nil || uri == nil {
                            ContentUnavailableView("Lyrics unavailable", systemImage: "text.quote",
                                                   description: Text(loadError ?? "No lyrics for this track."))
                        } else {
                            ProgressView("Loading lyrics").frame(maxWidth: .infinity)
                        }
                    }
                    .padding(.horizontal, 24).padding(.vertical, 18)
                    .frame(maxWidth: 650, alignment: .leading)
                    .frame(maxWidth: .infinity)
                    .foregroundStyle(palette.text)
                }
                .safeAreaInset(edge: .top, spacing: 0) {
                    if let shown, shown.hasEstimatedTiming, mode != "line" {
                        let mixed = shown.lines.contains { $0.hasTiming && !$0.estimated }
                        Label(mixed ? "Some word timing is estimated" : "Estimated word timing", systemImage: "clock")
                            .font(.caption.weight(.medium)).foregroundStyle(palette.muted)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 24).padding(.vertical, 6)
                            .background(palette.chromeBackground)
                            .accessibilityIdentifier("lyrics.timing.estimated")
                            .accessibilityHint("Line timestamps are supplied by the provider; word and letter progress is interpolated where detailed cues are missing.")
                    }
                }
                .onScrollPhaseChange { _, phase in
                    if phase == .interacting && shown?.timed == true { followsPlayback = false }
                }
                .safeAreaInset(edge: .bottom) {
                    if !followsPlayback && shown?.timed == true && activeLine >= 0 {
                        Button("Follow lyrics", systemImage: "scope") {
                            followsPlayback = true
                            scroll(to: activeLine, proxy: proxy, animated: false)
                        }
                        .buttonStyle(CatalogActionStyle(emphasis: false))
                        .padding(.vertical, 6)
                    }
                }
                .onChange(of: activeLine) { old, index in
                    if followsPlayback { scroll(to: index, proxy: proxy, animated: old >= 0 && shown?.adjacent(old, index) == true) }
                }
                .onChange(of: shown?.id) { _, _ in
                    if followsPlayback { scroll(to: activeLine, proxy: proxy, animated: false) }
                }
            }
            .navigationTitle("Lyrics")
            .navigationBarTitleDisplayMode(.inline)
            .nativeThemeScreen()
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Close lyrics", systemImage: "chevron.down") { dismiss() }.labelStyle(.iconOnly)
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button { showOptions = true } label: {
                        Image(systemName: "textformat").frame(width: 44, height: 44)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Lyrics options")
                }
            }
        }
        .sheet(isPresented: $showOptions) {
            LyricsSettingsPanel(mode: $mode, size: $size, showFurigana: $showFurigana,
                                showRomanization: $showRomanization, offset: $offsetMs,
                                hasFurigana: shown?.hasFurigana == true,
                                hasRomanization: shown?.hasRomanization == true)
        }
        .onReceive(model.playbackClock.$anchor) { anchor = $0 }
        .task(id: CursorKey(document: shown?.id, uri: uri, generation: generation, confirmed: anchor.confirmedMs,
                            measuredAt: anchor.measuredAt, advancing: anchor.advancing, rate: anchor.rate, offset: offsetMs,
                            foreground: scenePhase == .active)) {
            await updateCursor(shown, uri: uri, generation: generation, sample: anchor,
                               fallback: model.player?.positionMs ?? 0, offset: offsetMs,
                               foreground: scenePhase == .active)
        }
        .task(id: uri) {
            document = nil; loadedURI = nil; loadError = nil; followsPlayback = true; activeLine = -1
            guard let uri else { return }
            do {
                let result = try await model.loadLyrics(uri)
                guard !Task.isCancelled, model.player?.track?.uri == uri else { return }
                let prepared = PreparedLyricsDocument(result, duration: model.player?.track?.durationMs ?? 0)
                guard !Task.isCancelled, model.player?.track?.uri == uri else { return }
                document = prepared; loadedURI = uri
            } catch {
                guard !Task.isCancelled, model.player?.track?.uri == uri else { return }
                loadError = error.localizedDescription
            }
        }
    }

    @MainActor private func updateCursor(_ document: PreparedLyricsDocument?, uri: String?, generation: UInt64?,
                                         sample: PlaybackClockAnchor, fallback: UInt64, offset: Int, foreground: Bool) async {
        guard let document, document.timed else {
            if !Task.isCancelled && activeLine != -1 { activeLine = -1 }
            return
        }
        let matches = uri != nil && sample.uri == uri && sample.generation == generation
        while !Task.isCancelled {
            guard model.player?.track?.uri == uri, model.player?.playbackGeneration == generation,
                  self.document?.id == document.id else { return }
            let now = PlaybackMonotonicTime.now()
            let confirmedOrEstimated = matches ?
                (foreground ? sample.position(at: now) : sample.confirmedMs) : fallback
            let position = lyricPosition(confirmedOrEstimated, offset: offset)
            let next = document.cursor(at: position)
            if activeLine != next.line { activeLine = next.line }
            guard foreground, matches, sample.stillAdvancing(at: now), let boundary = next.next else { return }
            let remaining = sample.measuredAt + PlaybackClockAnchor.maximumProjection - now
            let distance = boundary > position ? Double(boundary - position) / (1000 * max(0.5, sample.rate)) : 0
            let adjusting = sample.correctionMs != 0 && now - sample.measuredAt < 0.35
            // Sleep until the next cue, not until the next display frame. During
            // small drift correction use a short bounded recheck around the cue.
            let delay = max(0.004, min(remaining, adjusting ? min(distance, 0.04) : distance))
            do { try await Task.sleep(for: .seconds(delay)) } catch { return }
        }
    }

    private func scroll(to line: Int, proxy: ScrollViewProxy, animated: Bool) {
        guard line >= 0 else { return }
        if reduceMotion || reduceNativeMotion || !animated { proxy.scrollTo(line, anchor: .center) }
        else { withAnimation(.easeOut(duration: 0.24)) { proxy.scrollTo(line, anchor: .center) } }
    }
}

private struct LyricsSettingsPanel: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Binding var mode: String
    @Binding var size: Int
    @Binding var showFurigana: Bool
    @Binding var showRomanization: Bool
    @Binding var offset: Int
    let hasFurigana: Bool
    let hasRomanization: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("Lyrics settings").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                Spacer()
                Button { dismiss() } label: {
                    Image(systemName: "xmark").font(.body.weight(.medium))
                        .frame(width: 44, height: 44).contentShape(Rectangle())
                }
                .buttonStyle(.plain).accessibilityLabel("Close lyrics settings")
            }
            .padding(.horizontal, 16).padding(.top, 8)
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    section("Highlight") {
                        VStack(spacing: 0) {
                            choice("By line", chosen: mode == "line", id: "lyrics.mode.line") { mode = "line" }
                            choice("By word", chosen: mode == "word", id: "lyrics.mode.word") { mode = "word" }
                            choice("Progressive letters", chosen: mode == "fill", id: "lyrics.mode.fill") { mode = "fill" }
                        }
                    }
                    section("Size") {
                        VStack(spacing: 0) {
                            choice("Small", chosen: size == 0, id: "lyrics.size.small") { size = 0 }
                            choice("Medium", chosen: size == 1, id: "lyrics.size.medium") { size = 1 }
                            choice("Large", chosen: size == 2, id: "lyrics.size.large") { size = 2 }
                        }
                    }
                    if hasFurigana || hasRomanization {
                        section("Readings") {
                            VStack(alignment: .leading, spacing: 4) {
                                if hasFurigana { Toggle("Furigana", isOn: $showFurigana).frame(minHeight: 48) }
                                if hasRomanization { Toggle("Romanization", isOn: $showRomanization).frame(minHeight: 48) }
                            }
                            .tint(palette.accent)
                        }
                    }
                    section("Synchronization") {
                        VStack(alignment: .leading, spacing: 5) {
                            HStack {
                                Text("Timing offset").font(.body)
                                Spacer()
                                Button { offset = max(-5000, offset - 100) } label: { timeButton("minus") }
                                    .disabled(offset <= -5000).accessibilityLabel("Decrease timing offset")
                                Text("\(offset) ms").font(.subheadline.monospacedDigit())
                                    .frame(minWidth: 57)
                                    .accessibilityLabel("Timing offset")
                                    .accessibilityValue("\(offset) milliseconds")
                                Button { offset = min(5000, offset + 100) } label: { timeButton("plus") }
                                    .disabled(offset >= 5000).accessibilityLabel("Increase timing offset")
                            }
                            .buttonStyle(.plain)
                            Text("Adjust the highlighting if it leads or lags the audio.")
                                .font(.caption).foregroundStyle(palette.muted)
                            if offset != 0 {
                                Button("Reset offset") { offset = 0 }
                                    .font(.subheadline.weight(.medium)).foregroundStyle(palette.accent)
                                    .frame(minHeight: 44)
                            }
                        }
                    }
                }
                .padding(.horizontal, 16).padding(.vertical, 12)
            }
        }
        .foregroundStyle(palette.text)
        .background(palette.chromeBackground.ignoresSafeArea())
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
    }

    private func section<Rows: View>(_ title: String, @ViewBuilder rows: () -> Rows) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title).font(.subheadline.bold()).foregroundStyle(palette.muted).accessibilityAddTraits(.isHeader)
            rows().padding(.horizontal, skin == .glass ? 12 : 0)
                .background {
                    if skin == .glass { RoundedRectangle(cornerRadius: 12).fill(palette.surface) }
                }
        }
    }

    private func choice(_ title: String, chosen: Bool, id: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack {
                Text(title).font(.body)
                Spacer()
                if chosen { Image(systemName: "checkmark").font(.body.weight(.semibold)).foregroundStyle(palette.accent) }
            }
            .foregroundStyle(palette.text)
            .frame(minHeight: 49).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(chosen ? .isSelected : [])
        .accessibilityIdentifier(id)
    }

    private func timeButton(_ icon: String) -> some View {
        Image(systemName: icon).font(.subheadline.weight(.semibold)).foregroundStyle(palette.text)
            .frame(width: 40, height: 40)
            .background(palette.elevatedSurface, in: Circle())
            .frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
    }
}

// Prepared from provider timestamps once, before the active line's clock runs.
// Byte bounds are conservatively validated against complete Swift Characters.
private struct LyricSegmentMark: TextAttribute { let index: Int }

private func markedLyricText(_ segments: [PreparedLyricSegment]) -> Text {
    segments.enumerated().reduce(Text(verbatim: "")) { text, part in
        text + Text(verbatim: part.element.text).customAttribute(LyricSegmentMark(index: part.offset))
    }
}

private enum LyricHighlight: Equatable {
    case solid(Bool)
    case sweep(UInt64)
}

// SwiftUI still owns shaping, shaping of ligatures, line wrapping and bidi.
// Animation changes only drawing of the current visible line, not its layout.
// CharacterIndex identifies shaped clusters; marks sharing a cluster move as
// one, so combining accents/ZWJ glyphs never fly apart or get truncated.
private struct LyricSweepRenderer: TextRenderer {
    let segments: [PreparedLyricSegment]
    let position: UInt64
    let wholeWord: Bool
    let fontSize: CGFloat
    let reduceMotion: Bool

    var displayPadding: EdgeInsets { EdgeInsets(top: fontSize * 0.13, leading: 0, bottom: 1, trailing: 0) }

    private func smooth(_ x: Double) -> Double {
        let t = min(1, max(0, x))
        return t * t * (3 - 2 * t)
    }

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        typealias Slice = Text.Layout.RunSlice
        typealias Index = Text.Layout.CharacterIndex
        var live: [Int: [Slice]] = [:]
        for line in layout {
            for run in line {
                guard let mark = run[LyricSegmentMark.self], segments.indices.contains(mark.index) else {
                    context.draw(run); continue
                }
                let timing = segments[mark.index]
                let progress = timing.progress(at: position, wholeWord: wholeWord)
                if progress <= 0 || (progress >= 1 && (reduceMotion || wholeWord || !timing.stillSettling(at: position))) {
                    var local = context
                    local.opacity = progress <= 0 ? 0.55 : 1
                    local.draw(run)
                } else {
                    live[mark.index, default: []].append(contentsOf: run)
                }
            }
        }
        for (index, slices) in live {
            let timing = segments[index]
            let progress = timing.progress(at: position, wholeWord: wholeWord)
            // Text.Layout character indices are logical, even across RTL runs
            // and wrapping. Equal/overlapping indices identify one grapheme or
            // ligature, for which all constituent slices draw together.
            let ordered = slices.sorted {
                guard let a = $0.characterIndices.min(), let b = $1.characterIndices.min() else {
                    return $0.characterIndices.isEmpty && !$1.characterIndices.isEmpty
                }
                return a < b
            }
            var groups: [[Slice]] = []
            var maxIndex: Index?
            for slice in ordered {
                if let first = slice.characterIndices.min(), let last = maxIndex, first <= last, !groups.isEmpty {
                    groups[groups.count - 1].append(slice)
                } else {
                    groups.append([slice])
                    maxIndex = nil
                }
                if let end = slice.characterIndices.max(), maxIndex.map({ end > $0 }) ?? true { maxIndex = end }
            }
            let bounds = groups.map { group in
                group.reduce(CGRect.null) { $0.union($1.typographicBounds.rect) }
            }
            let widths = bounds.map { rect in
                rect.width.isFinite ? max(1, Double(rect.width)) : 1
            }
            let total = max(1, widths.reduce(0, +))
            var before = 0.0
            for i in groups.indices {
                let width = widths[i]
                let lit = wholeWord ? smooth(progress) : smooth((progress * total - before) / width)
                var up = 0.0
                if !reduceMotion && !wholeWord, let a = timing.startMs, let b = timing.endMs, b > a {
                    let duration = Double(b - a)
                    if timing.held {
                        let moment = Double(a) + duration * (before + width * 0.5) / total
                        let rise = smooth((Double(position) - max(Double(a), moment - 180)) / 260)
                        up = rise * (1 - smooth((Double(position) - moment - 120) / 580))
                    } else {
                        up = max(0, sin(progress * .pi)) * min(1, duration / 260) * 0.45
                    }
                }
                var local = context
                local.opacity = 0.55 + 0.45 * lit
                if up > 0 && !bounds[i].isNull {
                    let rect = bounds[i]
                    let scale = 1 + 0.025 * up
                    local.translateBy(x: rect.midX, y: rect.midY - fontSize * 0.10 * up)
                    local.scaleBy(x: scale, y: scale)
                    local.translateBy(x: -rect.midX, y: -rect.midY)
                }
                for slice in groups[i] { local.draw(slice) }
                before += width
            }
        }
    }
}

private struct LyricStyle: Equatable {
    let fontSize: CGFloat
    let mode: String
    let furigana: Bool
    let romanization: Bool
    let rtl: Bool
    let offset: Int
}

// The whole document never receives a per-frame playback position. Noncurrent
// rows compare equal across snapshots; only the visible current row hosts a
// local clock. Its text renderer changes only when a word/character actually
// changes, not on every display tick.
private struct PreparedLyricRow: View, Equatable {
    let line: PreparedLyricLine
    let style: LyricStyle
    let timed: Bool
    let current: Bool
    let clock: PlaybackPresentationClock
    let uri: String?
    let generation: UInt64?
    let fallbackPosition: UInt64

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.line == rhs.line && lhs.style == rhs.style && lhs.timed == rhs.timed &&
            lhs.current == rhs.current && lhs.uri == rhs.uri && lhs.generation == rhs.generation &&
            (lhs.current == false || lhs.fallbackPosition == rhs.fallbackPosition)
    }

    var body: some View {
        if timed && current {
            // Build the shaped-text attributes once for this active-row view;
            // TimelineView updates only renderer parameters.
            let marked = markedLyricText(line.segments)
            let ruby = line.chunks.map { markedLyricText($0.segments) }
            PlaybackVisualPosition(clock: clock, fallbackMs: fallbackPosition, uri: uri, generation: generation,
                                   minimumInterval: 1.0 / 60.0) { position in
                let adjusted = lyricPosition(position, offset: style.offset)
                let lit: LyricHighlight = style.mode != "line" && line.hasTiming ?
                    .sweep(adjusted) : .solid(adjusted >= line.startMs)
                LyricTextBlock(line: line, style: style, highlight: lit, current: current,
                               markedText: marked, rubyText: ruby).equatable()
            }
        } else {
            LyricTextBlock(line: line, style: style, highlight: .solid(!timed || current), current: current).equatable()
        }
    }
}

private struct LyricTextBlock: View, Equatable {
    @Environment(\.nativePalette) private var palette
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.nativeReduceMotion) private var reduceNativeMotion
    let line: PreparedLyricLine
    let style: LyricStyle
    let highlight: LyricHighlight
    let current: Bool
    var markedText: Text? = nil
    var rubyText: [Text] = []

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.line == rhs.line && lhs.style == rhs.style && lhs.highlight == rhs.highlight && lhs.current == rhs.current
    }

    var body: some View {
        VStack(alignment: style.rtl ? .trailing : .leading, spacing: 4) {
            if style.furigana && !line.chunks.isEmpty {
                LyricFlowLayout(spacing: 2, rtl: style.rtl) {
                    ForEach(line.chunks.indices, id: \.self) { index in
                        let chunk = line.chunks[index]
                        VStack(spacing: 0) {
                            Text(chunk.reading ?? " ")
                                .font(.system(size: style.fontSize * 0.52, weight: .medium))
                                .foregroundStyle(palette.muted)
                                .opacity(chunk.reading == nil ? 0 : 1)
                            lyricText(rubyText.indices.contains(index) ? rubyText[index] : nil, words: chunk.words, segments: chunk.segments)
                        }
                        .fixedSize(horizontal: false, vertical: true)
                    }
                }
            } else {
                lyricText(markedText, words: line.words, segments: line.segments)
            }
            if style.romanization && !line.roman.isEmpty {
                Text(line.roman).font(.system(size: style.fontSize * 0.7)).foregroundStyle(palette.muted)
            }
        }
        .multilineTextAlignment(style.rtl ? .trailing : .leading)
        .frame(maxWidth: .infinity, minHeight: 44, alignment: style.rtl ? .trailing : .leading)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityLabel(line.words + (style.romanization && !line.roman.isEmpty ? ", " + line.roman : ""))
        .accessibilityAddTraits(current ? .isSelected : [])
    }

    @ViewBuilder
    private func lyricText(_ marked: Text?, words: String, segments: [PreparedLyricSegment]) -> some View {
        switch highlight {
        case .solid(let lit):
            Text(verbatim: words).font(.system(size: style.fontSize, weight: .bold))
                .foregroundStyle(lit ? palette.text : palette.muted)
        case .sweep(let position):
            (marked ?? markedLyricText(segments)).font(.system(size: style.fontSize, weight: .bold))
                .foregroundStyle(palette.text)
                .textRenderer(LyricSweepRenderer(segments: segments, position: position,
                    wholeWord: style.mode == "word", fontSize: style.fontSize, reduceMotion: reduceMotion || reduceNativeMotion))
        }
    }
}

struct LyricFlowLayout: Layout {
    let spacing: CGFloat
    let rtl: Bool

    struct Cache {
        var width: CGFloat = -1
        var sizes: [CGSize] = []
        var origins: [CGPoint] = []
        var result: CGSize = .zero
    }

    func makeCache(subviews: Subviews) -> Cache { Cache() }
    func updateCache(_ cache: inout Cache, subviews: Subviews) { cache = Cache() }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache) -> CGSize {
        arrange(width: max(1, proposal.width ?? 320), subviews: subviews, cache: &cache)
        return cache.result
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize,
                       subviews: Subviews, cache: inout Cache) {
        arrange(width: max(1, bounds.width), subviews: subviews, cache: &cache)
        for (index, origin) in cache.origins.enumerated() {
            let size = cache.sizes[index]
            let x = rtl ? bounds.width - origin.x - size.width : origin.x
            subviews[index].place(at: CGPoint(x: bounds.minX + x, y: bounds.minY + origin.y),
                                  anchor: .topLeading, proposal: ProposedViewSize(width: size.width, height: nil))
        }
    }

    private func arrange(width: CGFloat, subviews: Subviews, cache: inout Cache) {
        if cache.width == width && cache.sizes.count == subviews.count { return }
        cache = Cache(); cache.width = width
        var x: CGFloat = 0, y: CGFloat = 0, rowHeight: CGFloat = 0
        for subview in subviews {
            let natural = subview.sizeThatFits(.unspecified)
            let size = subview.sizeThatFits(ProposedViewSize(width: min(width, natural.width), height: nil))
            if x > 0 && x + size.width > width {
                x = 0; y += rowHeight + spacing; rowHeight = 0
            }
            cache.origins.append(CGPoint(x: x, y: y)); cache.sizes.append(size)
            x += size.width + spacing; rowHeight = max(rowHeight, size.height)
        }
        cache.result = CGSize(width: width, height: y + rowHeight)
    }
}

struct EqualizerView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.scenePhase) private var scenePhase
    @State private var options = EqualizerOptions()
    @State private var selectedBand = 1
    @State private var graphInfo: EqualizerGraphInfo?
    @State private var response: [Double]?
    @State private var dragExtent: Double?
    @State private var previewTask: Task<Void, Never>?
    @State private var changeRevision: UInt64 = 0
    @State private var ready = false
    private let effects = ["None", "Underwater", "Underwater Wave", "Lo-Fi", "Telephone", "Echo", "Chorus", "Reverb"]
    private let presets: [(String, [Double])] = [
        ("Flat", [0, 0, 0, 0, 0, 0]),
        ("Acoustic", [4, 3, 1, 1.5, 2.5, 2]),
        ("Bass Booster", [5, 4, 3, 1, 0, 0]),
        ("Bass Reducer", [-3, -3, -1, 0, 0, 0]),
        ("Classical", [4, 3, 0, 0, 0, 3]),
        ("Dance", [5, 3, 0, 1, 3, 4]),
        ("Deep", [4, 2, 0, 1, 3, 2]),
        ("Electronic", [4, 2, 0, 0, 3, 5]),
        ("Hip-Hop", [5, 3, 0, 1, 2, 1]),
        ("Jazz", [3, 1, 0, 1, 2, 3]),
        ("Latin", [3, 0, 0, 1, 3, 4]),
        ("Loudness", [5, 3, 0, 0, 3, 4]),
        ("Lounge", [3, 0, 0, 0, 2, 3]),
        ("Piano", [3, 1, 0, 0, 2, 3]),
        ("Pop", [-1, -1, 2, 3, 2, 0]),
        ("R&B", [4, 2, 0, 1, 2, 1]),
        ("Rock", [4, 2, 0, 1, 3, 4]),
        ("Small Speakers", [4, 2, 0, -1, -2, -2]),
        ("Spoken Word", [-2, -1, 0, 2, 3, 1]),
        ("Treble Booster", [0, 0, 0, 1, 3, 5]),
        ("Treble Reducer", [0, 0, 0, -2, -3, -3]),
        ("Vocal Booster", [-1, -2, 0, 3, 3, 2])
    ]

    private var bands: [Int] {
        options.pro ? Array(EqualizerOptions.frequencies.indices) : EqualizerOptions.basicIndices
    }
    private var currentPreset: String {
        presets.first(where: { presetGains($0.1) == options.gains })?.0 ?? "Custom"
    }
    private var extent: Double {
        if let dragExtent { return dragExtent }
        return max(6, ceil((response?.map { abs($0) }.max() ?? 0) / 6) * 6)
    }

    var body: some View {
        SettingsPage("Equalizer") {
            SettingsRows {
                Toggle("Enable equalizer", isOn: Binding(
                    get: { options.enabled },
                    set: { options.enabled = $0; commit() }
                ))
                .tint(palette.accent)
                .frame(minHeight: 50)
                .accessibilityIdentifier("eq.enabled")
                Text(model.player?.isRemotePlayback == true ?
                     "Applies to this iPhone only, not to the connected device." :
                     "Applies to audio played on this iPhone.")
                    .font(.caption).foregroundStyle(palette.muted).padding(.bottom, 13)
                HStack(spacing: 3) {
                    modeButton("Basic · 6", pro: false)
                    modeButton("Pro · 12", pro: true)
                }
                .padding(3)
                .background(palette.elevatedSurface, in: RoundedRectangle(cornerRadius: 8))
                .padding(.bottom, 4)
                RustifyActionMenu(header: .init(title: "Choose preset", symbol: "waveform"),
                                  items: presets.map { preset in
                    .init(title: preset.0, selected: currentPreset == preset.0) {
                        options.gains = presetGains(preset.1); commit()
                    }
                }) {
                    HStack {
                        Text("Preset").foregroundStyle(palette.text)
                        Spacer()
                        Text(currentPreset).foregroundStyle(palette.muted).lineLimit(1)
                        Image(systemName: "chevron.right").foregroundStyle(palette.muted).font(.caption)
                    }
                    .frame(minHeight: 46).contentShape(Rectangle())
                }
                .accessibilityIdentifier("eq.preset")
            }
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    SettingsHeading("Frequency response")
                    Spacer(minLength: 6)
                    Button("Reset") {
                        options.gains = Array(repeating: 0, count: 12)
                        commit()
                    }
                    .buttonStyle(.plain).font(.subheadline.weight(.semibold))
                    .foregroundStyle(palette.muted)
                    .frame(minHeight: 44, alignment: .trailing)
                    .accessibilityIdentifier("eq.reset")
                }
                VStack(spacing: 3) {
                    EditableEqualizerGraph(bands: bands, gains: options.gains, values: response, extent: extent,
                                           responseUpperHz: graphInfo.map { $0.sampleRate / 2 },
                                           enabled: options.enabled, selectedBand: selectedBand,
                                           onSelect: { selectedBand = $0 },
                                           onStart: beginDrag, onChange: changeGain,
                                           onEnd: endDrag, onAdjust: increment)
                    graphLegend
                }
                .padding(.vertical, 7)
                .padding(.horizontal, 6)
                .background {
                    if skin == .glass {
                        Color.clear.nativeGlassPlate(RoundedRectangle(cornerRadius: 14))
                    } else {
                        RoundedRectangle(cornerRadius: 8).fill(palette.surface)
                    }
                }
                bandReadout
                Text(graphInfo.map { "Computed filter response · \(Int($0.sampleRate)) Hz · before preamp and effects" }
                     ?? "Filter response unavailable. Band gain controls remain available.")
                    .foregroundStyle(palette.muted).font(.caption)
                    .lineLimit(nil).fixedSize(horizontal: false, vertical: true)
                if let graphInfo, graphInfo.sampleRate / 2 < EqualizerResponseMath.maximumHz {
                    Text("Above Nyquist is unavailable at this sample rate. The DSP limits high filter centers.")
                        .foregroundStyle(palette.muted).font(.caption)
                }
                if let response, response.contains(where: { abs($0) > extent + 0.05 }) {
                    Text("Response extends beyond this scale while dragging.")
                        .foregroundStyle(palette.muted).font(.caption)
                }
                if !options.enabled {
                    Text("Equalizer bypassed. Stored band settings are retained.")
                        .foregroundStyle(palette.muted).font(.caption)
                }
            }
            SettingsGroup("Output") {
                Toggle("Manual preamp", isOn: Binding(
                    get: { options.preamp != nil },
                    set: { options.preamp = $0 ? 0 : nil; commit() }
                ))
                .frame(minHeight: 49).tint(palette.accent)
                .accessibilityIdentifier("eq.preamp.enabled")
                if let gain = options.preamp {
                    HStack(spacing: 7) {
                        Text("Preamp")
                        Spacer()
                        controlButton("minus", label: "Decrease preamp gain", id: "eq.preamp.minus",
                                      enabled: options.enabled && gain > -18) {
                            options.preamp = max(-18, gain - 0.5); commit()
                        }
                        Text(Self.signed(gain)).font(.subheadline.monospacedDigit())
                            .frame(minWidth: 58).foregroundStyle(palette.muted)
                            .accessibilityLabel("Preamp gain").accessibilityValue(Self.signed(gain))
                        controlButton("plus", label: "Increase preamp gain", id: "eq.preamp.plus",
                                      enabled: options.enabled && gain < 6) {
                            options.preamp = min(6, gain + 0.5); commit()
                        }
                    }
                } else {
                    Text("Automatic headroom preserves gain margin.")
                        .font(.caption).foregroundStyle(palette.muted).padding(.bottom, 8)
                }
                RustifyActionMenu(header: .init(title: "Audio effect", symbol: "waveform"),
                                  items: effects.enumerated().map { index, name in
                    .init(title: name, selected: options.effect == index) { options.effect = index; commit() }
                }) {
                    HStack {
                        Text("Effect")
                        Spacer()
                        Text(effects[options.effect]).foregroundStyle(palette.muted)
                        Image(systemName: "chevron.right").foregroundStyle(palette.muted).font(.caption)
                    }
                    .frame(minHeight: 48).contentShape(Rectangle())
                }
                .accessibilityIdentifier("eq.effect")
            }
            SettingsGroup("Spectrum") { EqualizerLiveSpectrum() }
        }
        .task {
            guard !ready else { return }
            options = model.equalizerOptions()
            ready = true
        }
        .task(id: scenePhase == .active) {
            guard scenePhase == .active else { return }
            while !Task.isCancelled {
                let result = try? await model.equalizerGraphInfo()
                guard !Task.isCancelled else { return }
                let available = result?.matchesModel == true ? result : nil
                if graphInfo != available { graphInfo = available }
                do { try await Task.sleep(for: .seconds(2)) } catch { return }
            }
        }
        .onChange(of: graphInfo, initial: true) { _, _ in recomputeResponse() }
        .onChange(of: options, initial: true) { _, _ in recomputeResponse() }
        .onDisappear {
            if dragExtent != nil { endDrag() }
            previewTask?.cancel()
        }
    }

    private var graphLegend: some View {
        HStack(spacing: 13) {
            HStack(spacing: 5) {
                Circle().strokeBorder(palette.text, lineWidth: 1.5).frame(width: 9, height: 9)
                Text("Band gain")
            }
            HStack(spacing: 5) {
                Rectangle().fill(palette.accent).frame(width: 19, height: 2)
                Text("Filter response")
            }
            Spacer(minLength: 0)
        }
        .font(.caption).foregroundStyle(palette.muted)
        .padding(.horizontal, 10).padding(.bottom, 5)
    }

    private var bandReadout: some View {
        let indices = bands
        let position = indices.firstIndex(of: selectedBand) ?? 0
        let gain = options.gains[selectedBand]
        return ViewThatFits(in: .horizontal) {
            HStack(spacing: 2) {
                bandSelection(position: position, indices: indices)
                Spacer(minLength: 5)
                gainButtons(gain)
            }
            VStack(spacing: 5) {
                bandSelection(position: position, indices: indices)
                gainButtons(gain)
            }
        }
    }

    private func bandSelection(position: Int, indices: [Int]) -> some View {
        HStack(spacing: 0) {
            controlButton("chevron.left", label: "Previous band", id: "eq.band.previous", enabled: position > 0) {
                selectedBand = indices[position - 1]
            }
            Text("\(Int(EqualizerOptions.frequencies[selectedBand])) Hz")
                .font(.body.weight(.semibold).monospacedDigit())
                .foregroundStyle(palette.text)
                .accessibilityIdentifier("eq.selected")
                .fixedSize(horizontal: true, vertical: false)
            controlButton("chevron.right", label: "Next band", id: "eq.band.next",
                          enabled: position + 1 < indices.count) {
                selectedBand = indices[position + 1]
            }
        }
    }

    private func gainButtons(_ gain: Double) -> some View {
        HStack(spacing: 2) {
            controlButton("minus", label: "Decrease band gain", id: "eq.gain.minus",
                          enabled: options.enabled && gain > -6) { increment(selectedBand, -0.5) }
            Text(Self.signed(gain)).font(.body.monospacedDigit().weight(.medium))
                .foregroundStyle(palette.text)
                .fixedSize(horizontal: true, vertical: false).frame(minWidth: 66)
                .accessibilityLabel("Selected band gain")
                .accessibilityValue(Self.signed(gain))
            controlButton("plus", label: "Increase band gain", id: "eq.gain.plus",
                          enabled: options.enabled && gain < 6) { increment(selectedBand, 0.5) }
        }
    }

    private func controlButton(_ icon: String, label: String, id: String, enabled: Bool,
                               action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon).font(.subheadline.weight(.medium))
                .foregroundStyle(enabled ? palette.text : palette.muted.opacity(0.5))
                .frame(width: 32, height: 32)
                .background(palette.elevatedSurface, in: Circle())
                .frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .buttonStyle(.plain).disabled(!enabled)
        .accessibilityLabel(label).accessibilityIdentifier(id)
    }

    private func modeButton(_ label: String, pro: Bool) -> some View {
        let selected = options.pro == pro
        return Button {
            guard options.pro != pro else { return }
            options.pro = pro
            if !bands.contains(selectedBand) {
                let frequency = EqualizerOptions.frequencies[selectedBand]
                selectedBand = bands.min(by: {
                    abs(log(EqualizerOptions.frequencies[$0] / frequency)) <
                    abs(log(EqualizerOptions.frequencies[$1] / frequency))
                }) ?? 1
            }
            commit()
        } label: {
            Text(label).font(.subheadline.weight(selected ? .semibold : .medium))
                .foregroundStyle(selected ? palette.onAccent : palette.muted)
                .frame(maxWidth: .infinity, minHeight: 42)
                .background(selected ? palette.accent : Color.clear, in: RoundedRectangle(cornerRadius: 6))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier(pro ? "eq.mode.pro" : "eq.mode.basic")
    }

    private func presetGains(_ basic: [Double]) -> [Double] {
        var gains = Array(repeating: 0.0, count: 12)
        for (index, band) in EqualizerOptions.basicIndices.enumerated() { gains[band] = basic[index] }
        return gains
    }

    private func recomputeResponse() {
        guard let graphInfo, graphInfo.matchesModel else { response = nil; return }
        response = EqualizerResponseMath.values(gains: options.effectiveGains, enabled: options.enabled,
                                                 info: graphInfo)
    }

    private func beginDrag(_ band: Int) {
        guard options.enabled else { return }
        selectedBand = band
        if dragExtent == nil {
            // New interactive edits supersede the UI rollback of an older write.
            changeRevision &+= 1
            dragExtent = extent
        }
        previewTask?.cancel()
        previewTask = Task { @MainActor in
            var sent: EqualizerOptions?
            // At most one queued preview each 120ms, plus a final commit.
            while !Task.isCancelled {
                let latest = options
                if sent != latest { model.previewEqualizer(latest); sent = latest }
                do { try await Task.sleep(for: .milliseconds(120)) } catch { return }
            }
        }
    }

    private func changeGain(_ band: Int, _ value: Double) {
        guard options.enabled, bands.contains(band) else { return }
        let bounded = min(6, max(-6, (value * 10).rounded() / 10))
        if options.gains[band] != bounded { options.gains[band] = bounded }
        selectedBand = band
    }

    private func endDrag() {
        previewTask?.cancel(); previewTask = nil
        dragExtent = nil
        commit()
    }

    private func increment(_ band: Int, _ step: Double) {
        guard options.enabled, bands.contains(band) else { return }
        changeGain(band, options.gains[band] + step)
        commit()
    }

    private func commit() {
        guard ready else { return }
        previewTask?.cancel(); previewTask = nil
        changeRevision &+= 1
        let revision = changeRevision
        let snapshot = options.sanitized
        Task { @MainActor in
            let success = await model.saveEqualizer(snapshot)
            guard !success, revision == changeRevision else { return }
            options = model.equalizerOptions()
            if !bands.contains(selectedBand) { selectedBand = bands.first ?? 1 }
        }
    }

    fileprivate static func signed(_ db: Double) -> String {
        let normalized = abs(db) < 0.05 ? 0 : db
        return String(format: "%+.1f dB", normalized)
    }
}

// Analytical small-signal response of Rust's EqConfig::response before
// compensation/effects, with actual per-output metadata. No microphone,
// acoustic measurement, or arbitrary curve smoothing is involved.
enum EqualizerResponseMath {
    static let minimumHz = 30.0
    static let maximumHz = 15000.0
    static let count = 129

    static func x(_ hz: Double) -> Double {
        log(min(maximumHz, max(minimumHz, hz)) / minimumHz) / log(maximumHz / minimumHz)
    }

    static func values(gains: [Double], enabled: Bool, info: EqualizerGraphInfo) -> [Double] {
        guard info.matchesModel, gains.count == 12 else { return [] }
        guard enabled else { return Array(repeating: 0, count: count) }
        let rate = info.sampleRate
        // The Rust bridge installs f32 gains, while the DSP calculates
        // coefficients with f64. Mirror that conversion, not a spline fit.
        let filters = zip(info.centerHz, gains).compactMap { hz, raw -> (Double, Double, Double)? in
            let gain = Double(Float(raw))
            guard gain.isFinite, abs(gain) > 0 else { return nil }
            let w = 2 * Double.pi * min(0.45, hz / rate)
            let alpha = pow(sin(w) / (2 * info.q), 2)
            return (cos(w), alpha, pow(10, gain / 20))
        }
        return (0..<count).map { index in
            let fraction = Double(index) / Double(count - 1)
            let hz = min(rate * 0.5, minimumHz * pow(maximumHz / minimumHz, fraction))
            let w = 2 * Double.pi * hz / rate
            let s = sin(w), c = cos(w)
            var db = 0.0
            for (cw, alpha, aSquared) in filters {
                let u = pow(c - cw, 2), v = s * s * alpha
                let numerator = u + v * aSquared
                let denominator = u + v / aSquared
                if numerator > 0 && denominator > 0 { db += 10 * log10(numerator / denominator) }
            }
            return db.isFinite ? db : 0
        }
    }
}

private struct EditableEqualizerGraph: View {
    @Environment(\.nativePalette) private var palette
    let bands: [Int]
    let gains: [Double]
    let values: [Double]?
    let extent: Double
    let responseUpperHz: Double?
    let enabled: Bool
    let selectedBand: Int
    let onSelect: (Int) -> Void
    let onStart: (Int) -> Void
    let onChange: (Int, Double) -> Void
    let onEnd: () -> Void
    let onAdjust: (Int, Double) -> Void
    @State private var dragging: Int?
    @State private var pickOffset: CGFloat = 0

    private func plot(_ size: CGSize) -> CGRect {
        CGRect(x: 31, y: 15, width: max(1, size.width - 47), height: max(1, size.height - 50))
    }
    private func x(_ hz: Double, _ rect: CGRect) -> CGFloat { rect.minX + rect.width * EqualizerResponseMath.x(hz) }
    private func y(_ gain: Double, _ rect: CGRect) -> CGFloat {
        rect.midY - rect.height / 2 * min(1, max(-1, gain / extent))
    }

    var body: some View {
        GeometryReader { geometry in
            let rect = plot(geometry.size)
            ZStack(alignment: .topLeading) {
                Canvas { context, _ in
                    drawGrid(context, plot: rect)
                    if let values, values.count > 1 {
                        drawResponse(context, plot: rect, values: values)
                    }
                    if let upper = responseUpperHz, upper < EqualizerResponseMath.maximumHz {
                        let start = x(upper, rect)
                        context.fill(Path(CGRect(x: start, y: rect.minY, width: rect.maxX - start, height: rect.height)),
                                     with: .color(palette.muted.opacity(0.12)))
                        var boundary = Path()
                        boundary.move(to: CGPoint(x: start, y: rect.minY))
                        boundary.addLine(to: CGPoint(x: start, y: rect.maxY))
                        context.stroke(boundary, with: .color(palette.muted.opacity(0.65)),
                                       style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
                    }
                }
                .accessibilityHidden(true)
                ForEach(bands, id: \.self) { band in
                    let selected = selectedBand == band
                    let point = CGPoint(x: x(EqualizerOptions.frequencies[band], rect), y: y(gains[band], rect))
                    ZStack {
                        if selected { Circle().fill(palette.accent.opacity(0.17)).frame(width: 29, height: 29) }
                        Circle()
                            .fill(selected ? palette.accent : palette.chromeBackground)
                            .overlay { Circle().strokeBorder(selected ? palette.accent : palette.text.opacity(0.8),
                                                             lineWidth: selected ? 2.0 : 1.5) }
                            .frame(width: selected ? 17 : 12, height: selected ? 17 : 12)
                    }
                    .frame(width: 34, height: 34)
                    .opacity(enabled ? 1 : 0.55)
                    .position(point)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("\(Int(EqualizerOptions.frequencies[band])) Hz gain")
                    .accessibilityValue(EqualizerView.signed(gains[band]))
                    .accessibilityIdentifier("eq.band.\(band)")
                    .accessibilityAddTraits(selected ? .isSelected : [])
                    .accessibilityAction { onSelect(band) }
                    .accessibilityAdjustableAction { direction in
                        guard enabled else { return }
                        onSelect(band)
                        switch direction {
                        case .increment: onAdjust(band, 0.5)
                        case .decrement: onAdjust(band, -0.5)
                        @unknown default: break
                        }
                    }
                }
            }
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0, coordinateSpace: .local)
                .onChanged { event in
                    guard enabled, !bands.isEmpty else { return }
                    if dragging == nil {
                        let location = event.startLocation
                        guard rect.insetBy(dx: -10, dy: -10).contains(location),
                              let nearest = bands.min(by: {
                                  abs(x(EqualizerOptions.frequencies[$0], rect) - location.x) <
                                  abs(x(EqualizerOptions.frequencies[$1], rect) - location.x)
                              }) else { return }
                        dragging = nearest
                        let offset = location.y - y(gains[nearest], rect)
                        pickOffset = abs(offset) < 18 ? offset : 0
                        onStart(nearest)
                    }
                    guard let band = dragging else { return }
                    let gain = (rect.midY - (event.location.y - pickOffset)) / (rect.height / 2) * extent
                    onChange(band, min(6, max(-6, gain)))
                }
                .onEnded { _ in
                    guard dragging != nil else { return }
                    dragging = nil; pickOffset = 0; onEnd()
                })
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("eq.graph")
        }
        .frame(height: 235)
    }

    private func drawGrid(_ context: GraphicsContext, plot: CGRect) {
        var grid = Path()
        let marks = max(1, Int(extent / 6))
        let spacing = extent <= 6 ? 3.0 : 6.0
        let steps = max(marks, Int((extent / spacing).rounded()))
        for step in -steps...steps {
            let db = Double(step) * spacing
            if abs(db) > extent + 0.01 { continue }
            let height = y(db, plot)
            var line = Path(); line.move(to: CGPoint(x: plot.minX, y: height)); line.addLine(to: CGPoint(x: plot.maxX, y: height))
            context.stroke(line, with: .color(palette.muted.opacity(db == 0 ? 0.55 : 0.16)),
                           lineWidth: db == 0 ? 1.2 : 0.7)
            let label = db == 0 ? "0" : String(format: "%+.0f", db)
            context.draw(Text(label).font(.system(size: 10).monospacedDigit()).foregroundStyle(palette.muted),
                         at: CGPoint(x: plot.minX - 5, y: height), anchor: .trailing)
        }
        for (hz, label) in [(30.0,"30"), (100.0,"100"), (300.0,"300"), (1000.0,"1k"), (3000.0,"3k"), (15000.0,"15k")] {
            let width = x(hz, plot)
            grid.move(to: CGPoint(x: width, y: plot.minY)); grid.addLine(to: CGPoint(x: width, y: plot.maxY))
            context.draw(Text(label).font(.system(size: 10)).foregroundStyle(palette.muted),
                         at: CGPoint(x: width, y: plot.maxY + 10), anchor: .top)
        }
        context.stroke(grid, with: .color(palette.muted.opacity(0.15)), lineWidth: 0.7)
        context.draw(Text("dB").font(.system(size: 9, weight: .medium)).foregroundStyle(palette.muted),
                     at: CGPoint(x: plot.minX - 5, y: plot.minY - 5), anchor: .bottomTrailing)
        context.draw(Text("Hz").font(.system(size: 9, weight: .medium)).foregroundStyle(palette.muted),
                     at: CGPoint(x: plot.midX, y: plot.maxY + 23), anchor: .top)
    }

    private func drawResponse(_ context: GraphicsContext, plot: CGRect, values: [Double]) {
        var curve = Path()
        let lastFraction = responseUpperHz.map { EqualizerResponseMath.x($0) } ?? 1
        var lastX = plot.minX
        for (index, gain) in values.enumerated() {
            let fraction = Double(index) / Double(values.count - 1)
            guard fraction <= lastFraction else { break }
            let point = CGPoint(x: plot.minX + plot.width * fraction, y: y(gain, plot))
            if index == 0 { curve.move(to: point) } else { curve.addLine(to: point) }
            lastX = point.x
        }
        var shaded = curve
        shaded.addLine(to: CGPoint(x: lastX, y: plot.midY))
        shaded.addLine(to: CGPoint(x: plot.minX, y: plot.midY))
        shaded.closeSubpath()
        context.fill(shaded, with: .color(palette.accent.opacity(enabled ? 0.13 : 0)))
        context.stroke(curve, with: .color(enabled ? palette.accent : palette.muted.opacity(0.75)),
                       style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
    }
}

// Kept in a separate view so a spectrum refresh never rebuilds the graph
// response or restarts a gesture. A remote device's audio isn't represented.
private struct EqualizerLiveSpectrum: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.scenePhase) private var scenePhase
    @State private var levels = Array(repeating: 0.0, count: 24)

    private var active: Bool {
        scenePhase == .active && model.player?.playing == true && model.player?.isRemotePlayback != true
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if active {
                Canvas { context, size in
                    let spacing: CGFloat = 2
                    let width = max(1, (size.width - spacing * 23) / 24)
                    for index in 0..<24 {
                        let height = max(1, size.height * levels[index])
                        let rect = CGRect(x: CGFloat(index) * (width + spacing), y: size.height - height,
                                          width: width, height: height)
                        context.fill(Path(roundedRect: rect, cornerRadius: 2), with: .color(palette.accent.opacity(0.75)))
                    }
                }
                .frame(height: 64)
                .accessibilityLabel("Live local audio spectrum")
            } else {
                Text(model.player?.isRemotePlayback == true ?
                     "Unavailable for another playback device." : "Play audio on this iPhone to see the live spectrum.")
                    .font(.caption).foregroundStyle(palette.muted)
                    .frame(minHeight: 38, alignment: .leading)
            }
        }
        .task(id: active) {
            levels = Array(repeating: 0, count: 24)
            guard active else { return }
            while !Task.isCancelled {
                if let data = try? await model.spectrum(), data.levels.count == 24, !Task.isCancelled {
                    levels = data.levels.map { $0.isFinite ? min(1, max(0, $0)) : 0 }
                }
                do { try await Task.sleep(for: .milliseconds(160)) } catch { return }
            }
        }
    }
}

struct TransposeView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @State private var settings = TransposeOptions()
    @State private var confirmReset = false
    @State private var currentShift = 0
    @State private var overriding = false
    @State private var tempo: TempoInfo?
    @State private var ready = false

    private var song: Track? {
        guard let track = model.player?.track,
              track.uri.hasPrefix("spotify:track:") || track.uri.hasPrefix("spotify:local:") else { return nil }
        return track
    }

    var body: some View {
        SettingsPage("Transpose") {
            SettingsGroup("All songs") {
                Stepper(value: $settings.all, in: -12...12) {
                    LabeledContent("Transpose", value: signed(settings.all))
                }
                .frame(minHeight: 50)
                .onChange(of: settings.all) { _, value in
                    guard ready else { return }
                    if !overriding { currentShift = value }
                    save()
                }
                Text("Pitch changes in semitones. Tempo stays the same.")
                    .font(.subheadline).foregroundStyle(palette.muted)
                    .padding(.bottom, 7)
            }
            if let song {
                SettingsGroup(song.title) {
                    if let tempo {
                        if let key = tempo.key, let name = keyName(key, shift: currentShift) {
                            LabeledContent("Key", value: name)
                            LabeledContent("Recorded", value: keyName(key, shift: 0) ?? key)
                        }
                        if let bpm = tempo.bpm { LabeledContent("Tempo", value: "\(Int(bpm.rounded())) BPM") }
                    }
                    Toggle("Different key for this song", isOn: $overriding)
                        .frame(minHeight: 50)
                        .onChange(of: overriding) { _, enabled in
                            guard ready else { return }
                            if enabled { settings.songs[song.uri] = currentShift }
                            else { settings.songs.removeValue(forKey: song.uri); currentShift = settings.all }
                            save()
                        }
                    if overriding {
                        Stepper(value: $currentShift, in: -12...12) {
                            LabeledContent("Semitones", value: signed(currentShift))
                        }
                        .frame(minHeight: 48)
                        .onChange(of: currentShift) { _, value in
                            guard ready else { return }
                            settings.songs[song.uri] = value
                            save()
                        }
                        if let key = tempo?.key, keyName(key, shift: 0) != nil {
                            Picker("Move to key", selection: $currentShift) {
                                ForEach(-12...12, id: \.self) { shift in
                                    Text("\(keyName(key, shift: shift) ?? "") · \(signed(shift))").tag(shift)
                                }
                            }
                        }
                    }
                }
            }
            if !settings.songs.isEmpty {
                Button("Reset song overrides", role: .destructive) { confirmReset = true }
                    .frame(minHeight: 44)
            }
        }
        .confirmationDialog("Reset all song overrides?", isPresented: $confirmReset, titleVisibility: .visible) {
            Button("Reset song overrides", role: .destructive) {
                settings.songs.removeAll()
                overriding = false
                currentShift = settings.all
                save()
            }
            Button("Cancel", role: .cancel) {}
        }
        .task(id: song?.uri) {
            ready = false
            settings = model.transposeOptions()
            overriding = song.map { settings.songs[$0.uri] != nil } ?? false
            currentShift = song.map { settings.shift(for: $0.uri) } ?? settings.all
            tempo = nil
            ready = true
            if let song, song.uri.hasPrefix("spotify:track:") {
                tempo = try? await model.tempo(for: song.uri)
            }
        }
    }

    private func save() { Task { await model.saveTranspose(settings) } }

    private func signed(_ amount: Int) -> String {
        amount > 0 ? "+\(amount)" : "\(amount)"
    }

    private func keyName(_ place: String, shift: Int) -> String? {
        guard let suffix = place.last, suffix == "A" || suffix == "B",
              let position = Int(place.dropLast()), (1...12).contains(position) else { return nil }
        let minor = suffix == "A"
        let home = minor ? 9 : 0
        let root = ((home + 7 * (position - 8) + shift) % 12 + 12) % 12
        let notes = minor
            ? ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "G♯", "A", "B♭", "B"]
            : ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"]
        return "\(notes[root]) \(minor ? "minor" : "major")"
    }
}

struct ProxyView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.nativePalette) private var palette
    @State private var options = ProxyOptions()
    @State private var loaded = false
    @State private var busy = false
    @State private var loadError: String?
    @State private var saveError: String?

    private var manual: Bool { !["auto", "off"].contains(options.mode) }
    private var valid: Bool {
        !manual || (!options.host.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty &&
                    (1...65535).contains(options.port))
    }

    var body: some View {
        SettingsPage("Proxy") {
            if loaded {
                SettingsGroup("Connection") {
                    LabeledContent("Proxy mode") {
                        Picker("Proxy mode", selection: $options.mode) {
                            Text("Automatic").tag("auto")
                            Text("No proxy").tag("off")
                            Text("HTTP").tag("http")
                            Text("SOCKS4").tag("socks4")
                            Text("SOCKS5").tag("socks5")
                        }
                        .pickerStyle(.menu).labelsHidden()
                    }
                    .frame(minHeight: 50)
                }
                if manual {
                    SettingsGroup("Server") {
                        TextField("Host", text: $options.host)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled().keyboardType(.URL)
                            .frame(minHeight: 48)
                        LabeledContent("Port") {
                            TextField("Port", value: $options.port, format: .number.grouping(.never))
                                .keyboardType(.numberPad).multilineTextAlignment(.trailing)
                                .frame(maxWidth: 110)
                        }
                        .frame(minHeight: 48)
                    }
                    if ["http", "socks5"].contains(options.mode) {
                        SettingsGroup("Credentials") {
                            TextField("Username", text: $options.username)
                                .textInputAutocapitalization(.never).autocorrectionDisabled()
                                .textContentType(.username).frame(minHeight: 48)
                            SecureField("Password", text: $options.password)
                                .textContentType(.password).frame(minHeight: 48)
                        }
                    }
                }
                VStack(alignment: .leading, spacing: 6) {
                    Button {
                        Task { await save() }
                    } label: {
                        HStack(spacing: 8) {
                            if busy { ProgressView() }
                            Text(busy ? "Reconnecting…" : "Apply and reconnect").font(.body.weight(.semibold))
                        }
                        .frame(minHeight: 44)
                    }
                    .disabled(!valid || busy)
                    .accessibilityIdentifier("settings.proxy.apply")
                    if let saveError {
                        Text(saveError).font(.subheadline).foregroundStyle(palette.muted)
                    } else if manual && ["http", "socks5"].contains(options.mode) {
                        Text("Credentials are saved in the iOS Keychain.")
                            .font(.subheadline).foregroundStyle(palette.muted)
                    }
                }
            } else if let loadError {
                VStack(alignment: .leading, spacing: 8) {
                    SettingsHeading("Can’t load proxy settings")
                    Text(loadError).font(.subheadline).foregroundStyle(palette.muted)
                    Button("Try again") { Task { await load() } }.frame(minHeight: 44)
                }
            } else {
                ProgressView("Loading proxy settings").tint(palette.accent)
            }
        }
        .task { if !loaded { await load() } }
    }

    private func load() async {
        loadError = nil
        do { options = try await model.proxyOptions(); loaded = true }
        catch { loadError = error.localizedDescription }
    }

    private func save() async {
        guard valid, !busy else { return }
        busy = true
        defer { busy = false }
        saveError = nil
        do { try await model.applyProxy(options); dismiss() }
        catch { saveError = error.localizedDescription }
    }
}
