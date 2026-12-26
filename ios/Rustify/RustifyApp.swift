import SwiftUI
import ImageIO
import UniformTypeIdentifiers
import UIKit

@main
struct RustifyApp: App {
    @StateObject private var model = AppModel()
    @AppStorage("nativePalette") private var paletteID = "spotify"
    @AppStorage("nativeCustomAccent") private var customAccent = "#7C82FF"
    @AppStorage("nativeCustomPalettes") private var customPalettesJSON = "[]"
    @AppStorage("nativeArtworkQuality") private var artworkQualityID = "automatic"

    private var palette: NativePalette {
        NativePalette.selected(paletteID, customAccent: customAccent,
                               customPalettesJSON: customPalettesJSON)
    }

    var body: some Scene {
        WindowGroup {
            Group {
                if model.authenticated { MainView() }
                else { LoginView() }
            }
            .environmentObject(model)
            .environment(\.nativeBackdropArtwork, model.player?.track?.preferredArtworkURL(
                quality: NativeArtworkQuality(rawValue: artworkQualityID) ?? .automatic, targetPixels: 512))
            .modifier(NativePaletteScope(source: palette))
            .task { await model.start() }
            .alert("Rustify", isPresented: Binding(
                get: { model.error != nil },
                set: { if !$0 { model.error = nil } }
            )) {
                Button("OK") { model.error = nil }
            } message: {
                Text(model.error ?? "")
            }
        }
    }
}

// The five bars echo Rustify's existing app icon, not Spotify's brand mark.
private struct RustifyMark: View {
    let side: CGFloat
    var body: some View {
        HStack(spacing: side * 0.065) {
            ForEach(Array([0.47, 0.72, 1.0, 0.61, 0.44].enumerated()), id: \.offset) { item in
                Capsule().frame(width: side * 0.145, height: side * item.element)
            }
        }
        .frame(width: side, height: side)
        .accessibilityHidden(true)
    }
}

struct LoginView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var showProxy = false

    var body: some View {
        GeometryReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: 8) {
                        RustifyMark(side: 22).foregroundStyle(palette.text)
                        Text("Rustify").font(.headline.weight(.bold))
                    }
                    .accessibilityElement(children: .combine)
                    .padding(.top, 22)
                    Spacer(minLength: proxy.size.height < 580 ? 30 : 72)
                    VStack(alignment: .leading, spacing: 15) {
                        if let code = model.deviceCode {
                            Text("Finish signing in").font(.largeTitle.bold())
                            Text("Enter this code on Spotify.").font(.body).foregroundStyle(palette.muted)
                            Text(code.userCode)
                                .font(.system(.largeTitle, design: .monospaced, weight: .bold))
                                .tracking(2).textSelection(.enabled)
                                .accessibilityLabel(Text("Sign-in code: \(code.userCode)"))
                            HStack(spacing: 10) {
                                ProgressView().controlSize(.small)
                                Text("Waiting for approval").font(.subheadline).foregroundStyle(palette.muted)
                            }
                        } else {
                            RustifyMark(side: 64)
                                .foregroundStyle(palette.accent)
                                .padding(.bottom, 6)
                            Text(model.needsFreshSignIn ? "Sign in again" : "Sign in to Rustify")
                                .font(.system(.largeTitle, design: .default, weight: .bold))
                                .accessibilityAddTraits(.isHeader)
                            Text(model.needsFreshSignIn ? "Your Spotify session has expired. Reconnect to continue." :
                                "Connect your Spotify account to listen to your library.")
                                .font(.body).foregroundStyle(palette.muted)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    Spacer(minLength: 46)
                    VStack(spacing: 4) {
                        if let code = model.deviceCode {
                            if let url = code.verificationURL {
                                Link(destination: url) { primaryLabel("Continue on Spotify") }
                                    .buttonStyle(.plain)
                            } else {
                                Text("Use the sign-in code above.")
                                    .font(.subheadline).foregroundStyle(palette.muted)
                                    .frame(maxWidth: .infinity, minHeight: 48)
                            }
                        } else if let warning = model.signOutWarning {
                            Text(warning).font(.subheadline).foregroundStyle(palette.muted)
                            Button("Retry sign-out") { Task { await model.signOut() } }
                                .frame(minHeight:48).disabled(model.signOutPending)
                                .accessibilityIdentifier("login.retrySignOut")
                        } else {
                            Button { Task { await model.beginLogin() } } label: {
                                primaryLabel(model.busy ? "Please wait…" : "Sign in with Spotify")
                            }
                            .buttonStyle(.plain).disabled(model.busy || model.signOutPending)
                            .accessibilityIdentifier("login.spotify")
                        }
                        if model.canCancelLogin {
                            Button {
                                Task { await model.cancelLogin() }
                            } label: {
                                Text("Cancel sign-in").font(.subheadline.weight(.semibold))
                                    .frame(maxWidth: .infinity, minHeight: 48)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("login.cancel")
                        }
                        Button { showProxy = true } label: {
                            Text("Proxy settings").font(.subheadline.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 48)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                    .padding(.bottom, 10)
                }
                .frame(maxWidth: 420, alignment: .leading)
                .padding(.horizontal, typeSize.isAccessibilitySize ? 20 : 28)
                .frame(maxWidth: .infinity, minHeight: proxy.size.height, alignment: .center)
            }
        }
        .nativeThemeScreen()
        .sheet(isPresented: $showProxy) {
            NavigationStack {
                ProxyView()
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) { Button("Close") { showProxy = false } }
                    }
            }
        }
    }

    private func primaryLabel(_ title: String) -> some View {
        Text(title).font(.body.weight(.bold))
            .foregroundStyle(palette.onAccent)
            .frame(maxWidth: .infinity, minHeight: 52)
            .padding(.vertical, 1)
            .background(palette.accent, in: Capsule())
    }
}

struct Route: Hashable {
    let kind: String
    let uri: String
    var title: String? = nil
    static func == (lhs: Self, rhs: Self) -> Bool { lhs.kind == rhs.kind && lhs.uri == rhs.uri }
    func hash(into hasher: inout Hasher) { hasher.combine(kind); hasher.combine(uri) }
}

struct MainView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.nativeReduceMotion) private var reduceMotion
    @State private var showPlayer = false
    @State private var showConnect = false
    @State private var showCreate = false
    @State private var showAccount = false
    @State private var accountDestination: AccountDestination?
    @State private var keyboardVisible = false
    @State private var selectedTab: MainTab = .home
    @State private var homePath = NavigationPath()
    @State private var searchPath = NavigationPath()
    @State private var libraryPath = NavigationPath()
    @State private var accountProfile: ProfileData?

    private enum AccountDestination: String, Identifiable {
        case settings, profile, devices, timer
        var id: String { rawValue }
    }
    private enum MainTab: String, CaseIterable {
        case home, search, library
        var title: String {
            switch self { case .home: "Home"; case .search: "Search"; case .library: "Your Library" }
        }
    }

    var body: some View {
        ZStack(alignment: .leading) {
            TabView(selection: $selectedTab) {
                tabRoot(Group {
                    if skin == .apple { AppleHomeView() } else { HomeView() }
                }, path: $homePath).tag(MainTab.home)
                    .tabItem { Label("Home", systemImage: "house") }
                tabRoot(SearchView(), path: $searchPath).tag(MainTab.search)
                    .tabItem { Label("Search", systemImage: "magnifyingglass") }
                tabRoot(LibraryView(), path: $libraryPath).tag(MainTab.library)
                    .tabItem { Label("Your Library", systemImage: "books.vertical") }
            }
            .toolbar(.hidden, for: .tabBar)
            .environment(\.openRustifyAccount, { setDrawer(true) })
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if !keyboardVisible { bottomChrome }
            }
            .accessibilityHidden(showAccount)

            if showAccount { accountDrawer.zIndex(1) }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in keyboardVisible = true }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in keyboardVisible = false }
        .fullScreenCover(isPresented: $showPlayer) { PlayerView() }
        .sheet(isPresented: $showConnect) { ConnectView() }
        .sheet(isPresented: $showCreate) { CreateCollectionView() }
        .sheet(item: $accountDestination) { destination in
            switch destination {
            case .devices: ConnectView()
            case .timer: SleepTimerView()
            default: EmptyView() // Account/profile use the active tab's navigation path.
            }
        }
        .environment(\.nativeAccountProfile, accountProfile)
        .overlay(alignment: .top) { NativePlaybackNotice() }
    }

    private var bottomChrome: some View {
        VStack(spacing: skin.usesMaterial ? 6 : 1) {
            if let track = model.player?.track {
                MiniPlayerAccessory(track: track, onOpen: { showPlayer = true }, onDevices: { showConnect = true })
                    .padding(.horizontal, skin.usesMaterial ? 16 : 8)
            }
            if skin == .apple {
                HStack(spacing: 0) {
                    appleTabButton(.home, title: "Home", icon: "house")
                    appleTabButton(.library, title: "Library", icon: "square.stack")
                    appleTabButton(.search, title: "Search", icon: "magnifyingglass")
                }
                .padding(.horizontal, 8).padding(.vertical, 3)
                .nativeGlassPlate(Capsule())
                .frame(maxWidth: 480)
                .padding(.horizontal, 28)
                .padding(.bottom, 2)
            } else if skin == .glass {
                HStack(spacing: 9) {
                    HStack(spacing: 0) {
                        ForEach(MainTab.allCases, id: \.self) { tab in tabButton(tab, floating: true) }
                    }
                    .padding(3)
                    .nativeGlassPlate(Capsule())
                    Button { showCreate = true } label: {
                        Image(systemName: "plus")
                            .font(.system(size: 23, weight: .medium)).foregroundStyle(palette.text)
                            .frame(width: 52, height: 52).contentShape(Circle())
                    }
                    .buttonStyle(.plain)
                    .nativeGlassPlate(Circle())
                    .accessibilityLabel("Create").accessibilityIdentifier("nav.create")
                }
                .frame(maxWidth: 540)
                .padding(.horizontal, 16)
                .padding(.bottom, 2)
            } else {
                HStack(spacing: 0) {
                    ForEach(MainTab.allCases, id: \.self) { tab in tabButton(tab, floating: false) }
                    Button { showCreate = true } label: {
                        navLabel("Create", selected: false, floating: false) {
                            Image(systemName: "plus").font(.system(size: 25, weight: .regular))
                        }
                    }
                    .buttonStyle(.plain).accessibilityIdentifier("nav.create")
                }
            }
        }
        .padding(.top, skin.usesMaterial ? 4 : 3)
        .background {
            if skin == .spotify {
                LinearGradient(stops: [.init(color: palette.chromeBackground.opacity(0.90), location: 0),
                                       .init(color: palette.dockBackground, location: 0.48)],
                               startPoint: .top, endPoint: .bottom)
                .ignoresSafeArea(edges: .bottom)
            } else {
                // A soft edge beneath the actual glass keeps scrolling album labels
                // out of the dock's text without putting the controls on a solid bar.
                LinearGradient(stops: [
                    .init(color: .clear, location: 0),
                    .init(color: palette.chromeBackground.opacity(0.56), location: 0.25),
                    .init(color: palette.dockBackground.opacity(0.92), location: 0.52),
                    .init(color: palette.dockBackground.opacity(0.99), location: 0.72),
                    .init(color: palette.dockBackground, location: 1)
                ], startPoint: .top, endPoint: .bottom)
                .ignoresSafeArea(edges: .bottom)
                .allowsHitTesting(false)
            }
        }
    }

    private func appleTabButton(_ tab: MainTab, title: String, icon: String) -> some View {
        let selected = selectedTab == tab
        return Button { selectedTab = tab } label: {
            VStack(spacing: 3) {
                Image(systemName: selected && tab != .search ? icon + ".fill" : icon)
                    .font(.system(size: 23, weight: selected ? .semibold : .regular))
                    .frame(height: 25)
                if !typeSize.isAccessibilitySize {
                    Text(title).font(.caption2.weight(selected ? .semibold : .medium)).lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, minHeight: 49)
            .foregroundStyle(selected ? palette.accent : palette.muted)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title).accessibilityAddTraits(selected ? [.isSelected] : [])
        .accessibilityIdentifier("nav.tab." + tab.rawValue)
    }

    private func tabButton(_ tab: MainTab, floating: Bool) -> some View {
        let selected = selectedTab == tab
        return Button { selectedTab = tab } label: {
            navLabel(tab.title, selected: selected, floating: floating) {
                if tab == .library {
                    Canvas { context, size in
                        let scale = min(size.width, size.height) / 24
                        var lines = Path()
                        lines.move(to: CGPoint(x: 3*scale, y: 3*scale)); lines.addLine(to: CGPoint(x: 3*scale, y: 21*scale))
                        lines.move(to: CGPoint(x: 9*scale, y: 3*scale)); lines.addLine(to: CGPoint(x: 9*scale, y: 21*scale))
                        lines.move(to: CGPoint(x: 15*scale, y: 3*scale)); lines.addLine(to: CGPoint(x: 20.5*scale, y: 20.5*scale))
                        context.stroke(lines, with: .foreground, style: StrokeStyle(lineWidth: (selected ? 2.9 : 1.9) * scale, lineCap: .round))
                    }
                    .frame(width: 24, height: 24).accessibilityHidden(true)
                } else {
                    Image(systemName: tab == .home ? (selected ? "house.fill" : "house") : "magnifyingglass")
                        .font(.system(size: 23, weight: selected ? .semibold : .regular))
                }
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(tab.title))
        .accessibilityAddTraits(selected ? [.isSelected] : [])
        .accessibilityIdentifier("nav.tab.\(tab.rawValue)")
    }

    private func navLabel<Icon: View>(_ title: String, selected: Bool, floating: Bool,
                                      @ViewBuilder icon: () -> Icon) -> some View {
        VStack(spacing: 3) {
            icon().frame(height: 24)
            if !typeSize.isAccessibilitySize || !floating {
                Text(title).font(.caption2.weight(selected ? .semibold : .medium))
                    .lineLimit(1).minimumScaleFactor(0.75)
            }
        }
        .foregroundStyle(selected ? palette.text : palette.muted)
        .frame(maxWidth: .infinity, minHeight: floating ? 45 : 52)
        .background {
            if floating && selected { Capsule().fill(palette.text.opacity(0.12)) }
        }
        .contentShape(Rectangle())
    }

    private func setDrawer(_ show: Bool) {
        withAnimation(reduceMotion ? nil : .easeOut(duration: 0.22)) { showAccount = show }
    }
    private func openAccountDestination(_ destination: AccountDestination) {
        setDrawer(false)
        let route: Route
        switch destination {
        case .settings: route = Route(kind: "settings", uri: "")
        case .profile:
            guard let username = model.currentUsername else { return }
            route = Route(kind: "profile", uri: "spotify:user:\(username)")
        default: accountDestination = destination; return
        }
        switch selectedTab {
        case .home: homePath.append(route)
        case .search: searchPath.append(route)
        case .library: libraryPath.append(route)
        }
    }

    private var accountDrawer: some View {
        GeometryReader { frame in
            ZStack(alignment: .leading) {
                Button { setDrawer(false) } label: {
                    Color.black.opacity(0.58).ignoresSafeArea().contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Close account menu")
                .accessibilityIdentifier("account.close")
                .transition(.opacity)
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        if let username = model.currentUsername {
                            Button { openAccountDestination(.profile) } label: {
                                HStack(spacing: 12) {
                                    NativeAccountAvatar(initial: String(username.prefix(1)), size: 48)
                                    VStack(alignment: .leading, spacing: 3) {
                                        Text(accountProfile?.name.nonemptyAccountName ?? username)
                                            .font(.title3.bold()).lineLimit(2)
                                        Text("View profile").font(.subheadline).foregroundStyle(palette.muted)
                                    }
                                    Spacer(minLength: 0)
                                }
                                .frame(maxWidth: .infinity, minHeight: 63, alignment: .leading)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain).accessibilityIdentifier("account.profile")
                        }
                        Rectangle().fill(palette.muted.opacity(0.20)).frame(height: 1)
                            .padding(.vertical, 14).accessibilityHidden(true)
                        drawerRow("Listening devices", icon: "hifispeaker.2", id: "account.devices") { openAccountDestination(.devices) }
                        drawerRow("Sleep timer", icon: "moon", id: "account.sleep") { openAccountDestination(.timer) }
                        drawerRow("Settings and privacy", icon: "gearshape", id: "account.settings") { openAccountDestination(.settings) }
                    }
                    .padding(.horizontal, 20)
                    .padding(.top, 8)
                }
                .frame(width: min(390, max(220, frame.size.width * 0.89)), alignment: .leading)
                .frame(maxHeight: .infinity)
                .background {
                    if skin == .glass { NativeScreenBackdrop() }
                    else { palette.elevatedSurface.ignoresSafeArea() }
                }
                .foregroundStyle(palette.text)
                .accessibilityAddTraits(.isModal)
                .accessibilityAction(.escape) { setDrawer(false) }
                .simultaneousGesture(DragGesture(minimumDistance: 22).onEnded { event in
                    if event.translation.width < -66 && abs(event.translation.height) < -event.translation.width * 0.7 {
                        setDrawer(false)
                    }
                })
                .task(id: model.currentUsername) {
                    guard let user = model.currentUsername, accountProfile?.username != user else { return }
                    let loaded = try? await model.loadProfile("spotify:user:\(user)")
                    if !Task.isCancelled, let loaded { accountProfile = loaded }
                }
                .transition(.move(edge: .leading))
            }
        }
    }

    private func drawerRow(_ title: String, icon: String, id: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 16) {
                Image(systemName: icon).font(.system(size: 20, weight: .regular)).frame(width: 24)
                Text(title).font(.body.weight(.semibold))
                Spacer(minLength: 0)
            }
            .frame(maxWidth: .infinity, minHeight: 55, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).accessibilityIdentifier(id)
    }

    private func tabRoot<Screen: View>(_ screen: Screen, path: Binding<NavigationPath>) -> some View {
        NavigationStack(path: path) {
            screen.navigationDestination(for: Route.self) { route in
                if route.kind == "settings" {
                    SettingsView(onBack: { if !path.wrappedValue.isEmpty { path.wrappedValue.removeLast() } })
                        .toolbar(.visible, for: .navigationBar)
                }
                else if route.kind == "genre" { GenreView(uri: route.uri).toolbar(.visible, for: .navigationBar) }
                else if route.kind == "profile" { ProfileView(uri: route.uri).toolbar(.visible, for: .navigationBar) }
                else if route.kind == "author" { GenreView(uri: route.uri, isAuthor: true).toolbar(.visible, for: .navigationBar) }
                else if route.kind == "library_folder" {
                    LibraryView(folderURI: route.uri, folderTitle: route.title ?? "Your Library")
                }
                else if ["home_section", "artist_shelf", "artist_related", "artist_featuring", "artist_appears_on"].contains(route.kind) {
                    CatalogCollectionView(route: route)
                }
                else { DetailView(route: route) }
            }
        }
        .toolbar(.hidden, for: .tabBar)
    }
}

// Compact adaptation of the upstream Apple Music layout. It uses the same
// real Spotify-backed Home sections, never a simulated Apple Music catalog.
// Large covers and a page heading are intentional; existing skins use HomeView.
private struct AppleHomeView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeLayoutMetrics) private var metrics
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var showSettings = false

    var body: some View {
        GeometryReader { frame in
            let cover = min(frame.size.width - 40, max(132, min(202, (frame.size.width - 48) / 1.95) * metrics.coverScale))
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 28) {
                    header
                    if let message = model.homeError {
                        VStack(alignment:.leading,spacing:4) {
                            Text("Home could not refresh").font(.headline)
                            Text(message).font(.subheadline).foregroundStyle(palette.muted)
                            Button("Retry") { Task { await model.loadHome() } }.frame(minHeight:44)
                        }.padding(.horizontal,16)
                    }
                    if let home = model.home {
                        if home.sections.allSatisfy({ $0.cards.isEmpty }) {
                            ContentUnavailableView {
                                Label("Nothing here yet", systemImage: "music.note.list")
                            } description: {
                                Text("Open your library or refresh recommendations.")
                            } actions: {
                                Button("Refresh") { Task { await model.loadHome() } }
                            }
                        }
                        ForEach(home.sections.filter { !$0.cards.isEmpty }) { section in
                            shelf(section, side: cover)
                        }
                    } else if model.homeError == nil {
                        ProgressView("Loading Home").frame(maxWidth: .infinity, minHeight: 180)
                    }
                }
                .padding(.bottom, 30)
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .navigationBar)
        .nativeThemeScreen()
        .refreshable { await model.loadHome() }
        .fullScreenCover(isPresented: $showSettings) { SettingsPresentation() }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .center) {
                Text("Home").font(.largeTitle.bold()).accessibilityAddTraits(.isHeader)
                Spacer()
                ProfileAvatar { showSettings = true }
                    .accessibilityLabel("Profile and settings")
            }
            let chips = model.homeChips.filter { !$0.id.isEmpty }
            if !chips.isEmpty {
                ScrollView(.horizontal) {
                    HStack(spacing: 8) {
                        BrowseFilterChip(title: "All", isSelected: model.homeFacet.isEmpty) {
                            Task { await model.selectHomeFacet("") }
                        }
                        ForEach(chips) { chip in
                            BrowseFilterChip(title: chip.label, isSelected: model.homeFacet == chip.id) {
                                Task { await model.selectHomeFacet(chip.id) }
                            }
                        }
                    }
                }.scrollIndicators(.hidden)
            }
        }
        .padding(.horizontal, 20).padding(.top, 14)
    }

    @ViewBuilder private func shelf(_ section: HomeData.Section, side: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(section.title.isEmpty ? "Explore" : section.title).font(.title2.bold())
                        .accessibilityAddTraits(.isHeader)
                    if !section.subtitle.isEmpty && section.subtitle != section.title {
                        Text(section.subtitle).font(.subheadline).foregroundStyle(palette.muted)
                    }
                }
                Spacer(minLength: 10)
                if let uri = section.uri, !uri.isEmpty {
                    NavigationLink(value: Route(kind: uri.hasPrefix("spotify:section:") ? "home_section" : "genre", uri: uri, title: section.title)) {
                        Image(systemName: "chevron.right").font(.body.weight(.semibold))
                            .foregroundStyle(palette.muted).frame(width: 44, height: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain).accessibilityLabel("Open \(section.title)")
                }
            }
            .padding(.horizontal, 20)
            if typeSize.isAccessibilitySize {
                ForEach(section.cards) { card in CardRow(card: card).buttonStyle(.plain) }
                    .padding(.horizontal, 20)
            } else {
                ScrollView(.horizontal) {
                    LazyHStack(alignment: .top, spacing: 15) {
                        ForEach(section.cards) { card in
                            CardTile(card: card, size: side).frame(width: side, alignment: .topLeading)
                        }
                    }
                    .padding(.horizontal, 20)
                }
                .scrollIndicators(.hidden)
            }
        }
    }
}

private struct SettingsPresentation: View {
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            SettingsView(onBack: { dismiss() })
                .navigationDestination(for: Route.self) { route in
                    switch route.kind {
                    case "profile": ProfileView(uri: route.uri)
                    case "genre": GenreView(uri: route.uri)
                    case "author": GenreView(uri: route.uri, isAuthor: true)
                    case "library_folder": LibraryView(folderURI: route.uri, folderTitle: route.title ?? "Your Library")
                    case "home_section", "artist_shelf", "artist_related", "artist_featuring", "artist_appears_on":
                        CatalogCollectionView(route: route)
                    case "settings": SettingsView()
                    default: DetailView(route: route)
                    }
                }
        }
    }
}

private extension String {
    var nonemptyAccountName: String? { isEmpty ? nil : self }
}

struct NativeAccountAvatar: View {
    @Environment(\.nativeAccountProfile) private var profile
    @Environment(\.nativePalette) private var palette
    let initial: String
    let size: CGFloat
    var body: some View {
        Text(initial.uppercased())
            .font(.system(size: size * 0.44, weight: .bold))
            .foregroundStyle(palette.onAccent)
            .frame(width: size, height: size)
            .background(palette.accent, in: Circle())
            .overlay {
                if let url = profile?.image.url {
                    AsyncImage(url: url) { phase in
                        if let image = phase.image {
                            image.resizable().scaledToFill()
                                .frame(width: size, height: size).clipShape(Circle())
                        }
                    }
                }
            }
            .accessibilityHidden(true)
    }
}

private struct ProfileAvatar: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.openRustifyAccount) private var openAccount
    let action: () -> Void
    var body: some View {
        Button(action: openAccount ?? action) {
            NativeAccountAvatar(initial: String((model.currentUsername ?? "R").prefix(1)), size: 32)
                .frame(width: 44, height: 44)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Profile and settings")
        .accessibilityIdentifier("nav.settings")
    }
}

private struct MiniPlayerAccessory: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativeLayoutMetrics) private var metrics
    @Environment(\.nativeArtworkQuality) private var artworkQuality
    @Environment(\.displayScale) private var displayScale
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var artColor: ThemeRGB?
    let track: Track
    let onOpen: () -> Void
    let onDevices: () -> Void
    @State private var menuPresented = false

    var body: some View {
        let playing = model.player?.isTransportOn == true
        let tintStrength = skin == .spotify ? metrics.coverColorStrength : 1
        let artURL = track.preferredArtworkURL(quality: artworkQuality, targetPixels: 48 * displayScale)
        let colorURL = tintStrength > 0 ? artURL : nil
        HStack(spacing: 2) {
            Button(action: onOpen) {
                HStack(spacing: 10) {
                    Artwork(art: track.art, size: 42, cornerRadius: skin == .glass ? 10 : skin.artworkCorner(42))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(track.title).font(.subheadline.weight(.semibold)).lineLimit(1)
                        if !typeSize.isAccessibilitySize {
                            if let state = model.player, state.isRemotePlayback {
                                Label(state.remoteDeviceName ?? "Spotify device", systemImage: "speaker.wave.2")
                                    .font(.caption.weight(.medium)).foregroundStyle(palette.accent).lineLimit(1)
                            } else {
                                Text(track.artistNames).font(.caption)
                                    .foregroundStyle(palette.muted).lineLimit(1)
                            }
                        }
                    }
                    Spacer(minLength: 0)
                }
                .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .highPriorityGesture(LongPressGesture(minimumDuration: 0.48).onEnded { _ in menuPresented = true })
            .accessibilityAction(named: Text("Player options")) { menuPresented = true }
            .layoutPriority(1)
            .accessibilityLabel(Text("\(track.title), \(track.artistNames)"))
            .accessibilityHint(model.player?.remoteDeviceName.map { "Playing on \($0). Open full player." } ?? "Open full player")
            .accessibilityIdentifier("player.mini.open")
            if !typeSize.isAccessibilitySize {
                accessoryButton("hifispeaker.2", label: "Connect to a device", action: onDevices)
                    .foregroundStyle(model.player?.isRemotePlayback == true ? palette.accent : palette.text)
            }
            accessoryButton(playing ? "pause.fill" : "play.fill", label: playing ? "Pause" : "Play") {
                Task { await model.send("toggle_pause") }
            }
            .disabled(model.player?.permitsToggle == false)
            .opacity(model.player?.permitsToggle == false ? 0.38 : 1)
            if skin == .apple && !typeSize.isAccessibilitySize {
                accessoryButton("forward.end.fill", label: "Next") {
                    Task { await model.send("next") }
                }
                .disabled(model.player?.permitsNext == false)
                .opacity(model.player?.permitsNext == false ? 0.38 : 1)
            }
        }
        .padding(.leading, skin == .apple ? 13 : 8)
        .padding(.trailing, 4)
        .padding(.vertical, 3)
        .foregroundStyle(palette.text)
        .background {
            if skin == .apple {
                Capsule().fill(palette.playingPanel(artColor).opacity(0.55)).nativeGlassPlate(Capsule())
            } else if skin == .glass {
                RoundedRectangle(cornerRadius: 20, style: .continuous)
                    .fill(palette.playingPanel(artColor).opacity(0.40))
                    .nativeGlassPlate(RoundedRectangle(cornerRadius: 20, style: .continuous))
            } else {
                RoundedRectangle(cornerRadius: 7).fill(palette.playingPanel(artColor, strength: tintStrength))
            }
        }
        .overlay(alignment: .bottom) {
            if let state = model.player, state.durationMs > 0 {
                GeometryReader { frame in
                    let fraction = min(1, CGFloat(state.positionMs) / CGFloat(state.durationMs))
                    Capsule().fill(palette.muted.opacity(0.25))
                        .overlay(alignment: .leading) {
                            Capsule().fill(palette.text).frame(width: frame.size.width * fraction)
                        }
                }
                .frame(height: 2)
                .padding(.horizontal, skin == .apple ? 29 : (skin == .glass ? 20 : 8))
                .padding(.bottom, skin.usesMaterial ? 2 : 0)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
            }
        }
        .task(id: colorURL) {
            artColor = nil
            guard let colorURL else { return }
            let color = await ArtworkColors.shared.color(for: colorURL)
            guard !Task.isCancelled else { return }
            artColor = color
        }
         .rustifyActionSheet(isPresented: $menuPresented, header: .init(title: track.title, subtitle: track.artistNames, artwork: artURL), items: [
            .init(title: "Next", icon: "forward.end.fill", disabled: model.player?.permitsNext == false) { Task { await model.send("next") } },
            .init(title: "Devices", icon: "hifispeaker.2", action: onDevices)
        ])
    }

    private func accessoryButton(_ symbol: String, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 21, weight: .medium))
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(label))
    }
}

private actor ArtworkColors {
    static let shared = ArtworkColors()
    private var colors: [URL: ThemeRGB] = [:]
    private var order: [URL] = []

    func color(for url: URL) async -> ThemeRGB? {
        if let saved = colors[url] { return saved }
        // Bundled/locally imported cover files are already in this app's sandbox.
        // Never interpret arbitrary file URLs returned by a service as artwork.
        let data: Data
        if url.isFileURL {
            let path = url.standardizedFileURL.resolvingSymlinksInPath().path
            let roots = [NSHomeDirectory(), Bundle.main.bundleURL.path, FileManager.default.temporaryDirectory.path]
            guard roots.contains(where: { path.hasPrefix(URL(fileURLWithPath: $0).standardizedFileURL.resolvingSymlinksInPath().path + "/") }),
                  let bytes = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, bytes <= 6_000_000,
                  let local = try? Data(contentsOf: url, options: .mappedIfSafe) else { return nil }
            data = local
        } else {
            guard let scheme = url.scheme, ["http", "https"].contains(scheme),
                  let (remote, _) = try? await URLSession.shared.data(from: url) else { return nil }
            data = remote
        }
        guard !Task.isCancelled, data.count <= 6_000_000,
              let source = CGImageSourceCreateWithData(data as CFData, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceThumbnailMaxPixelSize: 32,
                kCGImageSourceCreateThumbnailWithTransform: true
              ] as CFDictionary) else { return nil }
        let side = 12
        var rgba = [UInt8](repeating: 0, count: side * side * 4)
        let sample = rgba.withUnsafeMutableBytes { bytes -> ThemeRGB? in
            guard let context = CGContext(data: bytes.baseAddress, width: side, height: side,
                        bitsPerComponent: 8, bytesPerRow: side*4, space: CGColorSpaceCreateDeviceRGB(),
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
            context.interpolationQuality = .medium
            context.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
            let pixels = bytes.bindMemory(to: UInt8.self)
            var r = 0.0, g = 0.0, b = 0.0, total = 0.0
            // Avoid neutral borders flattening colored covers into the same gray.
            for index in stride(from: 0, to: side * side * 4, by: 4) where pixels[index+3] > 160 {
                let red = Double(pixels[index])/255, green = Double(pixels[index+1])/255, blue = Double(pixels[index+2])/255
                let spread = max(red, green, blue) - min(red, green, blue)
                let weight = 0.16 + 5 * spread * spread
                r += weight * red; g += weight * green; b += weight * blue; total += weight
            }
            return total > 0 ? ThemeRGB(r: r/total, g: g/total, b: b/total) : nil
        }
        if let sample {
            if colors[url] == nil { order.append(url) }
            colors[url] = sample
            if order.count > 48 { colors.removeValue(forKey: order.removeFirst()) }
        }
        return sample
    }
}

private struct CreateCollectionView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var naming = false
    @State private var name = ""
    @State private var showImporter = false
    @State private var working = false
    @State private var operationError: String?
    @State private var detent: PresentationDetent = .height(241)
    @FocusState private var nameFocused: Bool

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: naming ? 16 : 2) {
                HStack(spacing: 6) {
                    if naming {
                        Button {
                            nameFocused = false; naming = false
                            detent = typeSize.isAccessibilitySize ? .large : .height(241)
                        } label: { Image(systemName: "chevron.left").frame(width: 44, height: 44) }
                        .buttonStyle(.plain).accessibilityLabel("Back").disabled(working)
                    }
                    Text(naming ? "New playlist" : "Create").font(.title2.bold())
                        .accessibilityAddTraits(.isHeader)
                    Spacer(minLength: 0)
                    Button { dismiss() } label: {
                        Image(systemName: "xmark").font(.body.weight(.medium)).frame(width: 44, height: 44)
                    }
                    .buttonStyle(.plain).accessibilityLabel("Close").disabled(working)
                }
                if naming {
                    TextField("Playlist name", text: $name)
                        .focused($nameFocused).submitLabel(.done)
                        .font(.title3.weight(.medium))
                        .accessibilityIdentifier("create.name")
                        .onSubmit { if !trimmed.isEmpty { submit() } }
                        .padding(14)
                        .background(palette.chromeBackground, in: RoundedRectangle(cornerRadius: 8))
                    Button { submit() } label: {
                        Text(working ? "Creating…" : "Create playlist").font(.body.weight(.bold))
                            .foregroundStyle(palette.onAccent)
                            .frame(maxWidth: .infinity, minHeight: 48)
                            .background(palette.accent, in: Capsule())
                    }
                    .buttonStyle(.plain).disabled(working || trimmed.isEmpty)
                    .opacity(working || trimmed.isEmpty ? 0.55 : 1)
                } else {
                    actionRow("Playlist", description: "Build a playlist with songs you love.",
                              symbol: "music.note.list", id: "create.playlist") {
                        naming = true; detent = typeSize.isAccessibilitySize ? .large : .medium
                    }
                    actionRow("Import audio", description: "Add files from this device.",
                              symbol: "square.and.arrow.down", id: "create.import") { showImporter = true }
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 17)
        }
        .foregroundStyle(palette.text)
        .scrollDismissesKeyboard(.interactively)
        .onChange(of: naming) { _, value in nameFocused = value }
        .onAppear { if typeSize.isAccessibilitySize { detent = .large } }
        .presentationDetents([.height(241), .medium, .large], selection: $detent)
        .presentationDragIndicator(.visible)
        .presentationBackground { if skin == .glass { NativeScreenBackdrop() } else { palette.elevatedSurface } }
        .interactiveDismissDisabled(working)
        .alert("Create", isPresented: Binding(get: { operationError != nil }, set: { if !$0 { operationError = nil } })) {
            Button("OK") { operationError = nil }
        } message: { Text(operationError ?? "") }
        .fileImporter(isPresented: $showImporter, allowedContentTypes: [.audio], allowsMultipleSelection: true) { result in
            switch result {
            case .success(let urls):
                guard !working else { return }
                working = true
                Task {
                    defer { working = false }
                    do { try await model.importLocalFilesResult(urls); dismiss() }
                    catch { operationError = error.localizedDescription }
                }
            case .failure(let error):
                let ns = error as NSError
                if ns.domain != NSCocoaErrorDomain || ns.code != NSUserCancelledError { operationError = error.localizedDescription }
            }
        }
    }

    private var trimmed: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }
    private func submit() {
        let playlist = trimmed
        guard !playlist.isEmpty, !working else { return }
        working = true; nameFocused = false
        Task {
            defer { working = false }
            do { try await model.createPlaylistResult(playlist); dismiss() }
            catch { operationError = error.localizedDescription }
        }
    }

    private func actionRow(_ title: String, description: String, symbol: String, id: String,
                           action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 13) {
                Image(systemName: symbol).font(.system(size: 22, weight: .regular))
                    .foregroundStyle(palette.text)
                    .frame(width: 46, height: 46)
                    .background(palette.text.opacity(0.08), in: Circle())
                VStack(alignment: .leading, spacing: 3) {
                    Text(title).font(.body.weight(.semibold))
                    Text(description).font(.subheadline).foregroundStyle(palette.muted)
                }
                Spacer(minLength: 0)
            }
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, minHeight: 65, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).disabled(working).accessibilityIdentifier(id)
    }
}

private struct BrowseFilterChip: View {
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativePalette) private var palette
    let title: String
    let isSelected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(.subheadline.weight(isSelected ? .semibold : .medium))
                .fixedSize(horizontal: true, vertical: true)
                .foregroundStyle(isSelected ? palette.onAccent : palette.text)
                .padding(.horizontal, 13)
                .padding(.vertical, 7)
                .background(isSelected ? palette.accent :
                            (skin == .glass ? palette.surface : palette.elevatedSurface), in: Capsule())
                .frame(minHeight: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isSelected ? [.isSelected] : [])
    }
}

struct HomeView: View {
    @Environment(\.nativeSkin) private var skin
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.nativeLayoutMetrics) private var metrics
    @State private var expandedQuickAccess = false
    @State private var showSettings = false

    var body: some View {
        GeometryReader { geometry in
        let shelfSize = min(geometry.size.width - 32, min(178, max(120, (geometry.size.width - 44) / 2.4)) * metrics.coverScale)
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 24) {
                if let message = model.homeError {
                    VStack(alignment:.leading,spacing:4) {
                        Text("Home could not refresh").font(.headline)
                        Text(message).font(.subheadline).foregroundStyle(palette.muted)
                        Button("Retry") { Task { await model.loadHome() } }.frame(minHeight:44)
                    }.frame(maxWidth:.infinity,alignment:.leading).padding(.horizontal,16)
                }
                if let home = model.home {
                    if !home.sections.contains(where: { !$0.cards.isEmpty }) {
                        if home.greeting == "Offline" {
                            ContentUnavailableView("Offline", systemImage: "wifi.slash",
                                                   description: Text("Your downloads are in Library."))
                        } else {
                            ContentUnavailableView("Nothing here yet", systemImage: "music.note.list",
                                                   description: Text("Try another filter or pull to refresh."))
                        }
                    }

                    ForEach(Array(home.sections.filter { !$0.cards.isEmpty }.enumerated()), id: \.element.id) { index, section in
                        let quick = index == 0
                        VStack(alignment: .leading, spacing: 12) {
                            if !quick || section.cards.count <= 1 {
                                VStack(alignment: .leading, spacing: 3) {
                                    HStack {
                                        Text(section.title).font(.system(size: 23, weight: .bold)).foregroundStyle(palette.text)
                                            .accessibilityAddTraits(.isHeader)
                                        Spacer(minLength: 8)
                                        if section.hasMore, let uri = section.uri {
                                            NavigationLink(value: Route(kind: uri.hasPrefix("spotify:section:") ? "home_section" : "genre", uri: uri, title: section.title)) {
                                                Text("See all").font(.subheadline.weight(.semibold)).foregroundStyle(palette.muted)
                                                    .frame(minHeight: 44)
                                            }.buttonStyle(.plain).accessibilityIdentifier("home.section.more." + uri)
                                        }
                                    }
                                    if !section.subtitle.isEmpty && section.subtitle != section.title {
                                        Text(section.subtitle).font(.subheadline).foregroundStyle(palette.muted)
                                    }
                                }
                                .padding(.horizontal, 16)
                            }
                            if quick && section.cards.count > 1 {
                                quickAccess(section)
                            } else if typeSize.isAccessibilitySize {
                                ForEach(section.cards) { card in
                                    CardRow(card: card).buttonStyle(.plain)
                                }
                                .padding(.horizontal, 16)
                            } else {
                                ScrollView(.horizontal) {
                                    LazyHStack(alignment: .top, spacing: 12) {
                                        ForEach(section.cards) { card in
                                            HomeShelfTile(card: card, side: shelfSize)
                                        }
                                    }
                                    .padding(.horizontal, 16)
                                }
                                .scrollIndicators(.hidden)
                            }
                        }
                    }
                } else if model.homeError == nil {
                    ProgressView("Loading Home").frame(maxWidth: .infinity, minHeight: 160)
                }
            }
            .padding(.top, 4)
            .padding(.bottom, 24)
        }
        }
        .safeAreaInset(edge: .top, spacing: 0) { homeHeader }
        .navigationTitle("")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .navigationBar)
        .nativeLibraryScreen()
        .fullScreenCover(isPresented: $showSettings) { SettingsPresentation() }
        .onChange(of: model.homeFacet) { _, _ in expandedQuickAccess = false }
        .refreshable { await model.loadHome() }
    }

    private var homeHeader: some View {
        HStack(spacing: 10) {
            ProfileAvatar { showSettings = true }
            ScrollView(.horizontal) {
                HStack(spacing: 7) {
                    homeChip("All", facet: "")
                    ForEach(model.homeChips.filter { !$0.id.isEmpty }) { chip in
                        homeChip(chip.label, facet: chip.id)
                    }
                }
            }
            .scrollIndicators(.hidden)
        }
        .padding(.horizontal, skin == .glass ? 7 : 14)
        .padding(.vertical, skin == .glass ? 0 : 2)
        .background {
            if skin == .glass { Color.clear.nativeGlassPlate(Capsule()) }
            else { palette.chromeBackground.ignoresSafeArea(edges: .top) }
        }
        .padding(.horizontal, skin == .glass ? 14 : 0)
        .padding(.vertical, skin == .glass ? 5 : 0)
    }

    @ViewBuilder private func quickAccess(_ section: HomeData.Section) -> some View {
        if skin == .glass {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    if !section.title.isEmpty {
                        Text(section.title).font(.headline.bold()).foregroundStyle(palette.text)
                            .accessibilityAddTraits(.isHeader)
                    }
                    Spacer(minLength: 0)
                    if section.cards.count > 8 { expandQuick(section.cards.count) }
                    quickSeeAll(section)
                }
                quickGrid(section)
            }
            .padding(12)
            .background(palette.surface, in: RoundedRectangle(cornerRadius: 18))
            .padding(.horizontal, 14)
        } else {
            VStack(alignment: .trailing, spacing: 1) {
                quickGrid(section)
                HStack {
                    quickSeeAll(section)
                    if section.cards.count > 8 { expandQuick(section.cards.count) }
                }
            }
            .padding(.horizontal, 16)
        }
    }

    @ViewBuilder private func quickSeeAll(_ section: HomeData.Section) -> some View {
        if section.hasMore, let uri = section.uri {
            NavigationLink(value:Route(kind:uri.hasPrefix("spotify:section:") ? "home_section" : "genre",uri:uri,title:section.title)) {
                Text("See all").font(.caption.weight(.semibold)).foregroundStyle(palette.muted).frame(minHeight:44)
            }.buttonStyle(.plain).accessibilityIdentifier("home.section.more." + uri)
        }
    }

    private func quickGrid(_ section: HomeData.Section) -> some View {
        LazyVGrid(columns: quickColumns, spacing: skin == .glass ? 5 : 8) {
            ForEach(expandedQuickAccess ? section.cards : Array(section.cards.prefix(8))) { card in
                HomeQuickAccessTile(card: card)
            }
        }
    }

    private func expandQuick(_ count: Int) -> some View {
        Button {
            expandedQuickAccess.toggle()
        } label: {
            HStack(spacing: 4) {
                Text(expandedQuickAccess ? "Show less" : "Show all \(count)")
                Image(systemName: expandedQuickAccess ? "chevron.up" : "chevron.down").font(.caption2)
            }
            .font(.caption.weight(.semibold)).foregroundStyle(palette.muted)
            .frame(minHeight: 32).padding(.horizontal, 3).contentShape(Rectangle())
        }
        .buttonStyle(.plain).accessibilityIdentifier("home.quick.expand")
    }

    private var quickColumns: [GridItem] {
        typeSize.isAccessibilitySize ? [GridItem(.flexible())] :
            [GridItem(.flexible(), spacing: 8), GridItem(.flexible(), spacing: 8)]
    }

    private func homeChip(_ title: String, facet: String) -> some View {
        BrowseFilterChip(title: title, isSelected: model.homeFacet == facet) {
            Task { await model.selectHomeFacet(facet) }
        }
    }
}

private struct HomeQuickAccessTile: View {
    @Environment(\.nativeSkin) private var skin
    @Environment(\.dynamicTypeSize) private var typeSize
    @ScaledMetric(relativeTo: .body) private var artSize: CGFloat = 54
    @ScaledMetric(relativeTo: .subheadline) private var titleSize: CGFloat = 13
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    let card: Card

    var body: some View {
        Group {
            if let track = card.track {
                Button { Task { await model.play(track) } } label: { content }
                    .buttonStyle(.plain)
            } else {
                NavigationLink(value: Route(kind: card.kind,
                                            uri: card.uri)) {
                    content
                }
                .buttonStyle(.plain)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var content: some View {
        HStack(spacing: 0) {
            Artwork(art: card.art, size: min(artSize, skin == .glass ? 48 : 72),
                    cornerRadius: skin.artworkCorner(min(artSize, 48), flat: 0))
            Text(card.title)
                .font(.system(size: titleSize, weight: .semibold))
                .foregroundStyle(palette.text)
                .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                .fixedSize(horizontal: false, vertical: true)
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 8)
        }
        .frame(minHeight: min(artSize, skin == .glass ? 48 : 72))
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(skin == .glass ? Color.clear : palette.elevatedSurface)
        .clipShape(RoundedRectangle(cornerRadius: 4))
        .contentShape(RoundedRectangle(cornerRadius: 6))
    }
}

private struct HomeShelfTile: View {
    @Environment(\.nativeSkin) private var skin
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.nativeLayoutMetrics) private var metrics
    @ScaledMetric(relativeTo: .subheadline) private var titleSize: CGFloat = 14
    @ScaledMetric(relativeTo: .caption) private var subtitleSize: CGFloat = 12
    let card: Card
    let side: CGFloat

    var body: some View {
        Group {
            if let track = card.track {
                Button { Task { await model.play(track) } } label: { tile }
                    .buttonStyle(.plain)
            } else {
                NavigationLink(value: Route(kind: card.kind, uri: card.uri)) { tile }
                    .buttonStyle(.plain)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var tile: some View {
        VStack(alignment: .leading, spacing: 5) {
            Artwork(art: card.art, size: side, cornerRadius: skin == .glass ? 9 : 3)
                .clipShape(card.round ? AnyShape(Circle()) : AnyShape(RoundedRectangle(cornerRadius: metrics.corner(skin == .glass ? 9 : 3, side: side))))
            Text(card.title).font(.system(size: titleSize, weight: .semibold))
                .lineLimit(typeSize.isAccessibilitySize ? nil : 2).fixedSize(horizontal: false, vertical: true).foregroundStyle(palette.text)
            if !card.subtitle.isEmpty && card.subtitle.caseInsensitiveCompare("Spotify") != .orderedSame && card.subtitle != card.title {
                Text(card.subtitle).font(.system(size: subtitleSize)).lineLimit(typeSize.isAccessibilitySize ? nil : 2).fixedSize(horizontal: false, vertical: true).foregroundStyle(palette.muted)
            }
        }
        .frame(width: side, alignment: .leading)
        .contentShape(Rectangle())
    }
}

// Derived only from the current field and matching response: clearing a field or
// editing an old query must never briefly present another query's results.
private enum SearchPhase: Equatable {
    case browse, pending, results, empty, failure

    static func resolve(term: String, response: String?, hasResults: Bool, failed: String?) -> Self {
        if term.isEmpty { return .browse }
        if failed == term { return .failure }
        if response == term { return hasResults ? .results : .empty }
        return .pending
    }
}

private extension SearchData {
    var containsVisibleResults: Bool {
        top != nil || !tracks.isEmpty || !albums.isEmpty || !artists.isEmpty || !playlists.isEmpty ||
        !profiles.isEmpty || !podcasts.isEmpty || !audiobooks.isEmpty || !episodes.isEmpty ||
        !authors.isEmpty || !next.isEmpty
    }
}

private enum SearchLane: String, CaseIterable, Identifiable {
    case all, tracks, artists, albums, playlists, profiles, podcasts, audiobooks, episodes, authors
    var id: Self { self }
    var title: String {
        switch self {
        case .all: "All"
        case .tracks: "Songs"
        case .artists: "Artists"
        case .albums: "Albums"
        case .playlists: "Playlists"
        case .profiles: "Profiles"
        case .podcasts: "Podcasts"
        case .audiobooks: "Audiobooks"
        case .episodes: "Episodes"
        case .authors: "Authors"
        }
    }
    func items(_ d: SearchData) -> [SearchHit] {
        switch self {
        case .all: []
        case .tracks: d.tracks.map(SearchHit.track)
        case .artists: d.artists.map(SearchHit.card)
        case .albums: d.albums.map(SearchHit.card)
        case .playlists: d.playlists.map(SearchHit.card)
        case .profiles: d.profiles.map(SearchHit.card)
        case .podcasts: d.podcasts.map(SearchHit.card)
        case .audiobooks: d.audiobooks.map(SearchHit.card)
        case .episodes: d.episodes.map(SearchHit.card)
        case .authors: d.authors.map(SearchHit.card)
        }
    }
}

private enum SearchHit: Identifiable {
    case track(Track), card(Card)
    var id: String {
        switch self { case .track(let t): t.uri; case .card(let c): c.uri }
    }
    var title: String {
        switch self { case .track(let t): t.title; case .card(let c): c.title }
    }
}

struct SearchView: View {
    @Environment(\.nativeSkin) private var skin
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var failedTerm: String?
    @State private var query = ""
    private let rootPresentation: Bool
    @State private var response: SearchData?
    @State private var loadingGroups: Set<String> = []
    @State private var selectedLane: SearchLane = .all
    @FocusState private var searchFocused: Bool
    @State private var showSettings = false

    init(initialQuery: String = "") {
        _query = State(initialValue: initialQuery)
        rootPresentation = initialQuery.isEmpty
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 24) {
                switch phase {
                case .browse:
                    browseContent
                case .pending:
                    ProgressView("Searching").frame(maxWidth: .infinity, minHeight: 180)
                case .results:
                    if let data = response { searchResults(data) }
                case .empty:
                    ContentUnavailableView.search(text: searchTerm)
                        .accessibilityIdentifier("search.empty")
                case .failure:
                    ContentUnavailableView {
                        Label("Search unavailable", systemImage: "wifi.exclamationmark")
                    } description: {
                        Text("Your search couldn’t load. You can try again.")
                    } actions: {
                        Button("Try again") { Task { await reload(searchTerm, debounce: false) } }
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, 8)
            .padding(.bottom, 28)
        }
        .safeAreaInset(edge: .top, spacing: 0) { searchHeader }
        .navigationTitle("Search")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(rootPresentation ? .hidden : .visible, for: .navigationBar)
        .nativeLibraryScreen()
        .fullScreenCover(isPresented: $showSettings) { SettingsPresentation() }
        .scrollDismissesKeyboard(.interactively)
        .task(id: searchTerm) {
            selectedLane = .all
            await reload(searchTerm, debounce: true)
        }
        .refreshable { await reload(searchTerm, debounce: false) }
    }

    private var searchHeader: some View {
        let editing = searchFocused || !searchTerm.isEmpty
        let bright = !editing && skin == .spotify
        let ink = bright ? palette.searchInk : palette.text
        let hint = bright ? palette.searchHint : palette.muted
        return VStack(alignment: .leading, spacing: 5) {
            if rootPresentation && !editing {
                HStack(spacing: 7) {
                    ProfileAvatar { showSettings = true }
                    Text("Search").font(.title.bold()).foregroundStyle(palette.text)
                    Spacer()
                }
            }
            HStack(spacing: 8) {
                HStack(spacing: 9) {
                    Image(systemName: "magnifyingglass").font(.system(size: 18, weight: .semibold))
                    TextField("", text: $query,
                              prompt: Text("What do you want to listen to?").foregroundStyle(hint))
                        .focused($searchFocused).submitLabel(.search)
                        .onSubmit { searchFocused = false }
                        .autocorrectionDisabled().textInputAutocapitalization(.never)
                        .font(.body.weight(!editing ? .semibold : .regular))
                        .foregroundStyle(ink).tint(ink)
                        .accessibilityLabel("Search").accessibilityIdentifier("search.field")
                    if !query.isEmpty {
                        Button { query = "" } label: {
                            Image(systemName: "xmark.circle.fill").frame(minWidth: 44, minHeight: 44)
                        }.buttonStyle(.plain).accessibilityLabel("Clear search")
                    }
                }
                .foregroundStyle(ink).padding(.leading, 13).padding(.trailing, query.isEmpty ? 13 : 0)
                .frame(minHeight: 46)
                .background {
                    if skin == .glass { Color.clear.nativeGlassPlate(RoundedRectangle(cornerRadius: 16)) }
                    else { RoundedRectangle(cornerRadius: 5).fill(bright ? palette.searchFill : palette.elevatedSurface) }
                }
                if rootPresentation && editing && !typeSize.isAccessibilitySize {
                    Button("Cancel") { query = ""; searchFocused = false }
                        .font(.subheadline.weight(.medium)).foregroundStyle(palette.text)
                        .frame(minHeight: 44).buttonStyle(.plain)
                }
            }
            if phase == .results, let data = response {
                ScrollView(.horizontal) {
                    HStack(spacing: 7) {
                        ForEach(availableLanes(data)) { lane in
                            BrowseFilterChip(title: lane.title, isSelected: selectedLane == lane) {
                                selectedLane = lane; searchFocused = false
                            }
                            .accessibilityIdentifier("search.filter.\(lane.rawValue)")
                        }
                    }
                }.scrollIndicators(.hidden)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 5)
        .background { if skin == .spotify { palette.chromeBackground.ignoresSafeArea(edges: .top) } }
    }

    private var searchTerm: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var phase: SearchPhase {
        SearchPhase.resolve(term: searchTerm, response: response?.query,
                            hasResults: response?.containsVisibleResults ?? false, failed: failedTerm)
    }

    @MainActor
    private func reload(_ term: String, debounce: Bool) async {
        failedTerm = nil
        if term.isEmpty {
            response = nil
            if model.browse == nil || !debounce { await model.loadBrowse() }
            return
        }
        if debounce {
            do { try await Task.sleep(for: .milliseconds(350)) } catch { return }
        }
        guard !Task.isCancelled, term == searchTerm else { return }
        do {
            let result = try await model.fetchSearch(term)
            guard !Task.isCancelled, term == searchTerm else { return }
            response = result
            loadingGroups = []
        } catch {
            guard !Task.isCancelled, term == searchTerm else { return }
            failedTerm = term
        }
    }

    @MainActor
    private func loadMore(_ group: String) async {
        guard let current = response, current.query == searchTerm,
              let offset = current.next[group], !loadingGroups.contains(group) else { return }
        loadingGroups.insert(group)
        defer { loadingGroups.remove(group) }
        do {
            let result = try await model.fetchSearchPage(current.query, group: group, offset: offset)
            guard !Task.isCancelled, var latest = response,
                  latest.query == current.query, latest.next[group] == offset,
                  current.query == searchTerm else { return }
            latest.append(result, group: group)
            response = latest
        } catch {
            guard current.query == searchTerm, !Task.isCancelled else { return }
            model.error = error.localizedDescription
        }
    }

    @ViewBuilder
    private var browseContent: some View {
        if let browse = model.browse {
            if browse.cards.isEmpty {
                ContentUnavailableView {
                    Label("Browse unavailable", systemImage: "square.grid.2x2")
                } description: {
                    Text("Search for music or try again online.")
                } actions: {
                    Button("Try again") { Task { await model.loadBrowse() } }
                }
            } else {
                heading("Browse all")
                LazyVGrid(columns: browseColumns, spacing: 12) {
                    ForEach(browse.cards) { card in BrowseTile(card: card) }
                }
            }
        } else {
            ProgressView("Loading categories").frame(maxWidth: .infinity, minHeight: 180)
        }
    }

    private var browseColumns: [GridItem] {
        typeSize.isAccessibilitySize ? [GridItem(.flexible())] :
            [GridItem(.adaptive(minimum: 138, maximum: 280), spacing: 12)]
    }

    private func availableLanes(_ data: SearchData) -> [SearchLane] {
        [.all] + SearchLane.allCases.filter {
            $0 != .all && (!$0.items(data).isEmpty || data.next[$0.rawValue] != nil)
        }
    }

    private func mixedHits(_ data: SearchData) -> [SearchHit] {
        let groups = availableLanes(data).filter { $0 != .all }
        let query = searchTerm.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current)
        var candidates: [(rank: Int, order: Int, hit: SearchHit)] = []
        for (groupIndex, lane) in groups.enumerated() {
            for (index, hit) in lane.items(data).prefix(8).enumerated() {
                let title = hit.title.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current)
                let rank = title == query ? 0 : title.hasPrefix(query) ? 1 : title.contains(query) ? 2 : 3
                candidates.append((rank, index * groups.count + groupIndex, hit))
            }
        }
        candidates.sort { ($0.rank, $0.order) < ($1.rank, $1.order) }
        // Never mutate 'seen' inside a lazy Collection filter: prefix may first
        // walk its indices, then iterate again and silently discard every hit.
        var seen = Set<String>()
        var hits: [SearchHit] = []
        for candidate in candidates {
            if seen.insert(candidate.hit.id).inserted {
                hits.append(candidate.hit)
                if hits.count == 14 { break }
            }
        }
        return hits
    }

    @ViewBuilder private func searchResults(_ data: SearchData) -> some View {
        let active = availableLanes(data).contains(selectedLane) ? selectedLane : .all
        let items = active == .all ? mixedHits(data).filter { $0.id != data.top?.uri } : active.items(data)
        LazyVStack(alignment: .leading, spacing: 2) {
            if active == .all, let top = data.top {
                heading("Top result")
                CardRow(card: top).buttonStyle(.plain).accessibilityIdentifier("search.top." + top.uri)
                    .padding(.bottom, 10)
            }
            heading(active == .all ? "Results" : active.title).padding(.bottom, 4)
            ForEach(items) { item in
                Group {
                    switch item {
                    case .track(let track): TrackRow(track: track) { Task { await model.play(track) } }
                    case .card(let card): CardRow(card: card).buttonStyle(.plain)
                    }
                }
                .accessibilityIdentifier("search.hit.\(item.id)")
            }
            if active != .all && data.next[active.rawValue] != nil {
                moreResults(active.rawValue)
            } else if active == .all && items.isEmpty {
                ForEach(availableLanes(data).filter { $0 != .all && data.next[$0.rawValue] != nil }) { lane in
                    Button("Load \(lane.title)", systemImage: "arrow.down") {
                        selectedLane = lane; Task { await loadMore(lane.rawValue) }
                    }.buttonStyle(.borderless).frame(minHeight: 44)
                }
            }
        }
    }

    private func heading(_ title: String) -> some View {
        Text(title).font(.title3.bold()).foregroundStyle(palette.text)
            .accessibilityAddTraits(.isHeader)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func moreResults(_ group: String) -> some View {
        Button(loadingGroups.contains(group) ? "Loading…" : "Show more",
               systemImage: "arrow.down") {
            Task { await loadMore(group) }
        }
        .buttonStyle(.borderless)
        .disabled(loadingGroups.contains(group))
        .accessibilityLabel(loadingGroups.contains(group) ? "Loading more \(group)" : "Show more \(group)")
        .padding(.top, 2)
    }
}

private struct BrowseTile: View {
    @Environment(\.nativeSkin) private var skin
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.dynamicTypeSize) private var typeSize
    @ScaledMetric(relativeTo: .headline) private var tileHeight: CGFloat = 98
    let card: Card

    var body: some View {
        Group {
            if let track = card.track {
                Button { Task { await model.play(track) } } label: { content }
                    .buttonStyle(.plain)
            } else {
                NavigationLink(value: Route(kind: card.kind,
                                            uri: card.uri)) {
                    content
                }
                .buttonStyle(.plain)
            }
        }
    }

    private var content: some View {
        Group {
            if typeSize.isAccessibilitySize {
                HStack(spacing: 12) {
                    Artwork(art: card.art, size: 52)
                    Text(card.title).font(.headline)
                        .fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 0)
                }
                .padding(12)
            } else {
                GeometryReader { box in
                    let width = box.size.width
                    let artwork = min(72, width * 0.42)
                    ZStack(alignment: .topLeading) {
                        if card.art.url != nil {
                            Artwork(art: card.art, size: artwork, cornerRadius: 3)
                                .rotationEffect(.degrees(17))
                                .shadow(color: .black.opacity(0.16), radius: 3)
                                .position(x: width - artwork * 0.35, y: box.size.height - artwork * 0.10)
                        }
                        Text(card.title)
                            .font(.headline.bold()).lineLimit(3)
                            .allowsTightening(true).minimumScaleFactor(0.92)
                            .frame(width: max(68, width - 24), alignment: .topLeading)
                            .padding(.leading, 12).padding(.top, 11)
                    }
                }
                .frame(height: skin == .glass ? tileHeight + 10 : tileHeight)
            }
        }
        .multilineTextAlignment(.leading)
        .foregroundStyle(palette.categoryInk(for: card.uri, catalog: card.color))
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(palette.categoryFill(for: card.uri, catalog: card.color))
        .clipShape(RoundedRectangle(cornerRadius: skin == .glass ? 12 : 6))
        .contentShape(RoundedRectangle(cornerRadius: skin == .glass ? 12 : 6))
        .accessibilityElement(children: .combine)
    }
}

struct LibraryView: View {
    @Environment(\.nativeSkin) private var skin
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.nativeLayoutMetrics) private var metrics
    @Environment(\.nativeArtworkQuality) private var artworkQuality
    @Environment(\.displayScale) private var displayScale
    var folderURI: String? = nil
    var folderTitle: String = "Your Library"
    @State private var showImporter = false
    @State private var showCreateFolder = false
    @State private var renameFolderItem: LibraryData.Item?
    @State private var folderName = ""
    @State private var showCreatePlaylist = false
    @State private var playlistName = ""
    @State private var selectedFilter: LibraryFilter = .all
    @State private var libraryQuery = ""
    @State private var searchVisible = false
    @FocusState private var librarySearchFocused: Bool
    @AppStorage("nativeLibraryGrid") private var gridLayout = false
    @AppStorage("nativeLibrarySort") private var sortOrder = "default"
    @State private var showConnect = false
    @State private var showSettings = false

    private enum LibraryFilter: String, CaseIterable {
        case all = "All"
        case playlists = "Playlists"
        case artists = "Artists"
        case albums = "Albums"
        case shows = "Podcasts"
        case downloads = "Downloaded"
        case local = "Local"
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 7) {
                if isCatalogFilter { librarySortRow }
                if skin == .apple && selectedFilter == .all && folderURI == nil && libraryQuery.isEmpty {
                    appleCategories
                }
                if folderURI == nil, let error = model.libraryError {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Library could not refresh").font(.subheadline.weight(.semibold))
                        Text(error).font(.caption).foregroundStyle(palette.muted)
                        Button("Retry") { Task { await model.loadLibrary() } }.frame(minHeight: 44)
                    }.frame(maxWidth: .infinity, alignment: .leading)
                }
                if !libraryQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !hasLibraryMatches {
                    ContentUnavailableView.search(text: libraryQuery)
                } else {
                if isCatalogFilter {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        if gridLayout && !typeSize.isAccessibilitySize {
                            LazyVGrid(columns: [GridItem(.adaptive(minimum: 145 * metrics.coverScale), spacing: 12)], spacing: 16) {
                                if showLegacyLiked { likedSongsTile }
                                ForEach(filteredItems) { item in itemTile(item) }
                            }
                        } else {
                            if showLegacyLiked { likedSongsRow }
                            ForEach(filteredItems) { item in itemRow(item) }
                        }
                        if let data = libraryData, data.nextOffset != nil {
                            Text("Showing loaded items · Load more for all results")
                                .font(.caption).foregroundStyle(palette.muted)
                            Button(model.libraryLoading.contains(folderURI ?? "") ? "Loading…" : "Load more", systemImage: "arrow.down") {
                                Task { await model.loadLibrary(folderURI: folderURI, more: true) }
                            }.frame(minHeight: 44).disabled(model.libraryLoading.contains(folderURI ?? ""))
                                .accessibilityIdentifier("library.loadMore")
                        } else if filteredItems.isEmpty && !showLegacyLiked && libraryData != nil && folderURI != nil {
                            ContentUnavailableView("Empty folder", systemImage: "folder",
                                                   description: Text("Create a playlist or folder here."))
                        } else if libraryData == nil && model.libraryLoading.contains(folderURI ?? "") {
                            ProgressView("Loading Library").frame(maxWidth: .infinity, minHeight:160)
                        } else if libraryData == nil {
                            Button("Retry loading library") { Task { await model.loadLibrary(folderURI:folderURI) } }.frame(minHeight:44)
                        } else if filteredItems.isEmpty && !showLegacyLiked {
                            Text("No matching items").foregroundStyle(palette.muted).padding(.vertical,16)
                        }
                    }
                }

                if folderURI == nil && (selectedFilter == .all || selectedFilter == .downloads) {
                    if selectedFilter == .downloads || hasDownloads {
                        LazyVStack(alignment: .leading, spacing: 8) {
                            heading("Downloaded")
                            if !model.canUseProviderDownloads {
                                ContentUnavailableView("Downloads unavailable",systemImage:"arrow.down.circle",
                                    description: Text(model.offline?.unavailableReason ?? "Provider offline downloads are unavailable. Use Local Files for imported audio."))
                                    .accessibilityIdentifier("library.downloads.unavailable")
                            } else {
                            if let active = model.offline?.active {
                                HStack(spacing: 12) {
                                    VStack(alignment: .leading, spacing: 8) {
                                        Text(active.title).font(.subheadline.bold()).lineLimit(1)
                                        ProgressView(value: Double(active.done),
                                                     total: Double(max(1, active.total)))
                                            .tint(palette.accent)
                                        Text("\(active.done) of \(active.total)")
                                            .font(.caption).foregroundStyle(palette.muted)
                                    }
                                    Button("Cancel", systemImage: "xmark.circle") {
                                        Task { await model.cancelDownload() }
                                    }
                                    .labelStyle(.iconOnly)
                                    .frame(minWidth: 44, minHeight: 44)
                                }
                                .padding(14)
                                .background(palette.surface,
                                            in: RoundedRectangle(cornerRadius: palette.cardRadius))
                            }
                            if let message = model.offline?.lastError {
                                Text(message).font(.caption).foregroundStyle(palette.muted)
                            }
                            ForEach((model.offline?.playlists ?? []).filter { matches($0.title) }) { item in
                                HStack(spacing: 12) {
                                    NavigationLink(value: Route(kind: offlineKind(item.uri), uri: item.uri)) {
                                        Label(item.title, systemImage: "arrow.down.circle.fill")
                                            .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                                            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                                    }
                                    .buttonStyle(.plain)
                                    RustifyActionMenu(header: .init(title: item.title, symbol: "arrow.down.circle"), items: [
                                        .init(title: "Remove download", icon: "trash", destructive: true) { Task { await model.removeDownload(item.uri) } }
                                    ]) {
                                        Image(systemName: "ellipsis")
                                            .frame(minWidth: 44, minHeight: 44)
                                    }
                                    .accessibilityLabel("Actions for \(item.title)")
                                }
                            }
                            ForEach((model.offline?.tracks ?? []).filter { matches($0.title + " " + $0.artistNames) }) { track in
                                TrackRow(track: track) { Task { await model.play(track) } }
                                    .padding(.vertical, 3)
                            }
                            if selectedFilter == .downloads && !hasDownloads {
                                ContentUnavailableView("No downloads yet",systemImage:"arrow.down.circle",
                                    description:Text("Saved music appears here."))
                            }
                            }
                        }
                    }
                }

                if folderURI == nil && (selectedFilter == .all || selectedFilter == .local) {
                    if selectedFilter == .local || !model.localTracks.isEmpty {
                        LazyVStack(alignment: .leading, spacing: 8) {
                            heading("Local Files")
                            ForEach(model.localTracks.filter { matches($0.title + " " + $0.artistNames) }) { track in
                                TrackRow(track: track) { Task { await model.play(track) } }
                                    .padding(.vertical, 3)
                            }
                            if selectedFilter == .local && model.localTracks.isEmpty {
                                ContentUnavailableView {
                                    Label("No local audio", systemImage: "music.note.list")
                                } description: {
                                    Text("Choose audio files from the Files app.")
                                } actions: {
                                    Button("Import Audio", systemImage: "square.and.arrow.down") { showImporter = true }
                                        .accessibilityIdentifier("library.local.import")
                                }
                            }
                        }
                    }
                }
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, 3)
            .padding(.bottom, 28)
        }
        .safeAreaInset(edge: .top, spacing: 0) { libraryHeader }
        .navigationTitle(folderURI == nil ? "" : folderTitle)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(folderURI == nil ? .hidden : .visible, for: .navigationBar)
        .nativeLibraryScreen()
        .fullScreenCover(isPresented: $showSettings) { SettingsPresentation() }
        .scrollDismissesKeyboard(.interactively)
        .sheet(isPresented: $showConnect) { ConnectView() }
        .alert("New Playlist", isPresented: $showCreatePlaylist) {
            TextField("Name", text: $playlistName)
            Button("Create") {
                let name = playlistName.trimmingCharacters(in: .whitespacesAndNewlines)
                playlistName = ""
                if !name.isEmpty { Task {
                    do { try await model.createPlaylistResult(name, folderURI: folderURI) }
                    catch { model.error = error.localizedDescription }
                } }
            }
            .disabled(playlistName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            Button("Cancel", role: .cancel) { playlistName = "" }
        }
        .alert(renameFolderItem == nil ? "New folder" : "Rename folder", isPresented: $showCreateFolder) {
            TextField("Name", text: $folderName)
            Button(renameFolderItem == nil ? "Create" : "Save") {
                let name = folderName.trimmingCharacters(in: .whitespacesAndNewlines)
                let target = renameFolderItem
                renameFolderItem = nil; folderName = ""
                if !name.isEmpty {
                    Task {
                        if let target { await model.renameFolder(target.uri, name: name, in: folderURI) }
                        else { await model.createFolder(name, in: folderURI) }
                    }
                }
            }.disabled(folderName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            Button("Cancel", role: .cancel) { folderName = ""; renameFolderItem = nil }
        }
        .fileImporter(isPresented: $showImporter, allowedContentTypes: [.audio],
                      allowsMultipleSelection: true) { result in
            switch result {
            case .success(let urls): Task { await model.importLocalFiles(urls) }
            case .failure(let error): model.error = error.localizedDescription
            }
        }
        .task(id: folderURI) {
            if folderURI != nil || model.library == nil { await model.loadLibrary(folderURI: folderURI) }
        }
        .refreshable {
            await model.loadLibrary(folderURI: folderURI)
            if folderURI == nil { await model.loadLocalFiles(); await model.loadOffline() }
        }
    }

    private var libraryHeader: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 7) {
                if folderURI == nil {
                    ProfileAvatar { showSettings = true }
                    Text("Your Library").font(.title.bold()).foregroundStyle(palette.text)
                        .lineLimit(typeSize.isAccessibilitySize ? nil : 2).minimumScaleFactor(typeSize.isAccessibilitySize ? 1 : 0.9)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 0)
                Button {
                    searchVisible.toggle()
                    if searchVisible { librarySearchFocused = true }
                    else { libraryQuery = ""; librarySearchFocused = false }
                } label: {
                    Image(systemName: searchVisible ? "xmark" : "magnifyingglass")
                        .font(.title3).frame(width: 44, height: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(searchVisible ? "Close library search" : "Search your library")
                RustifyActionMenu(header: .init(title: folderTitle), items: libraryActions) {
                    Image(systemName: "plus").font(.title3).frame(width: 44, height: 44)
                }
                .accessibilityLabel("Library actions").accessibilityIdentifier("library.actions")
            }
            if searchVisible {
                HStack(spacing: 8) {
                    Image(systemName: "magnifyingglass")
                    TextField("", text: $libraryQuery, prompt: Text("Find in your library").foregroundStyle(palette.muted))
                        .focused($librarySearchFocused)
                        .submitLabel(.search)
                        .onSubmit { librarySearchFocused = false }
                        .accessibilityLabel("Find in your library")
                    if !libraryQuery.isEmpty {
                        Button { libraryQuery = "" } label: { Image(systemName: "xmark.circle.fill").frame(width: 44, height: 44) }
                            .buttonStyle(.plain)
                            .accessibilityLabel("Clear library search")
                    }
                }
                .padding(.horizontal, 12)
                .frame(minHeight: 44)
                .background(palette.elevatedSurface, in: RoundedRectangle(cornerRadius: 8))
            }
            if folderURI == nil { filterChips }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 2)
        .background { if skin == .spotify { palette.chromeBackground.ignoresSafeArea(edges: .top) } }
    }

    private var librarySortRow: some View {
        HStack(spacing: 10) {
                RustifyActionMenu(header: .init(title: "Sort by"), items: [
                    .init(title: "Default order", selected: sortOrder == "default") { sortOrder = "default" },
                    .init(title: "Title", selected: sortOrder == "title") { sortOrder = "title" },
                    .init(title: "Creator", selected: sortOrder == "creator") { sortOrder = "creator" },
                    .init(title: "Recently added", selected: sortOrder == "added") { sortOrder = "added" },
                    .init(title: "Recently played", selected: sortOrder == "played") { sortOrder = "played" }
                ]) {
                    Label(sortTitle, systemImage: "arrow.up.arrow.down")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(palette.text)
                        .frame(minHeight: 44)
                }
                .accessibilityLabel("Sort library").accessibilityIdentifier("library.sort")
                Spacer()
                if isCatalogFilter {
                    Button { gridLayout.toggle() } label: {
                        Image(systemName: gridLayout ? "list.bullet" : "square.grid.2x2")
                            .font(.title3).frame(width: 44, height: 44)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(gridLayout ? "Show list" : "Show grid")
                }
        }
    }

    private var sortTitle: String {
        switch sortOrder { case "title": "Title"; case "creator": "Creator"; case "added": "Recently added"; case "played": "Recently played"; default: "Default order" }
    }

    private func matches(_ value: String) -> Bool {
        let query = libraryQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        return query.isEmpty || value.localizedCaseInsensitiveContains(query)
    }

    private var libraryData: LibraryData? { model.libraryData(folderURI: folderURI) }
    private var isCatalogFilter: Bool { selectedFilter != .downloads && selectedFilter != .local }
    private var showLegacyLiked: Bool {
        folderURI == nil && (selectedFilter == .all || selectedFilter == .playlists) &&
        libraryData?.legacy == true && model.libraryError == nil && matches("Liked Songs")
    }

    private var libraryActions: [RustifyActionItem] {
        var items: [RustifyActionItem] = [
            .init(title:"New playlist", icon:"music.note.list") { showCreatePlaylist = true },
            .init(title:"New folder", icon:"folder.badge.plus") {
                renameFolderItem = nil; folderName = ""; showCreateFolder = true
            }
        ]
        if folderURI == nil {
            items.append(.init(title:"Import audio", icon:"folder") { showImporter = true })
            items.append(.init(title:"Connect to a device", icon:"speaker.wave.2") { showConnect = true })
        }
        return items
    }

    private func accepts(_ item: LibraryData.Item, filter: LibraryFilter) -> Bool {
        switch filter {
        case .all: true
        case .playlists: ["playlist","liked_songs","library_folder"].contains(item.kind)
        case .artists: item.kind == "artist"
        case .albums: item.kind == "album"
        case .shows: ["podcast","audiobook","episode","your_episodes"].contains(item.kind)
        default: false
        }
    }

    private var appleCategories: some View {
        VStack(spacing: 0) {
            ForEach([LibraryFilter.playlists, .artists, .albums, .shows].filter { f in
                (libraryData?.items ?? []).contains { accepts($0, filter: f) }
            }, id: \.self) { filter in
                Button { selectedFilter = filter } label: {
                    HStack {
                        Image(systemName: categoryIcon(filter)).foregroundStyle(palette.accent).frame(width: 28)
                        Text(filter.rawValue).font(.body)
                        Spacer(); Image(systemName: "chevron.forward").font(.caption.weight(.semibold)).foregroundStyle(palette.muted)
                    }.frame(minHeight: metrics.rowHeight ?? 48).contentShape(Rectangle())
                }.buttonStyle(.plain)
                Divider().overlay(palette.elevatedSurface)
            }
        }.padding(.bottom, 9)
    }

    private func categoryIcon(_ filter: LibraryFilter) -> String {
        switch filter { case .playlists: "music.note.list"; case .artists: "person.2"; case .albums: "square.stack"; case .shows: "mic"; default: "music.note" }
    }

    private var hasLibraryMatches: Bool {
        let catalog = isCatalogFilter && (showLegacyLiked || !filteredItems.isEmpty || libraryData?.nextOffset != nil)
        let downloaded = folderURI == nil && (selectedFilter == .all || selectedFilter == .downloads) &&
            ((model.offline?.playlists ?? []).contains { matches($0.title) } ||
             (model.offline?.tracks ?? []).contains { matches($0.title + " " + $0.artistNames) })
        let local = folderURI == nil && (selectedFilter == .all || selectedFilter == .local) &&
            model.localTracks.contains { matches($0.title + " " + $0.artistNames) }
        return catalog || downloaded || local
    }

    private var filteredItems: [LibraryData.Item] {
        let list = (libraryData?.items ?? []).filter { item in
            !(showLegacyLiked && item.kind == "liked_songs") && accepts(item, filter: selectedFilter) &&
            matches(item.title + " " + item.subtitle)
        }
        func compare(_ a: LibraryData.Item, _ b: LibraryData.Item) -> Bool {
            if a.pinned != b.pinned { return a.pinned }
            switch sortOrder {
            case "title": return a.title.localizedStandardCompare(b.title) == .orderedAscending
            case "creator": return a.subtitle.localizedStandardCompare(b.subtitle) == .orderedAscending
            case "added": return (a.addedAt ?? "") > (b.addedAt ?? "")
            case "played": return (a.playedAt ?? "") > (b.playedAt ?? "")
            default: return false
            }
        }
        return list.enumerated().sorted {
            if compare($0.element,$1.element) { return true }
            if compare($1.element,$0.element) { return false }
            return $0.offset < $1.offset
        }.map(\.element)
    }

    private func itemRoute(_ item: LibraryData.Item) -> Route {
        Route(kind: item.kind == "your_episodes" ? "playlist" : item.kind,
              uri: item.routeURI ?? item.uri, title: item.title)
    }

    private func itemArtwork(_ item: LibraryData.Item, side: CGFloat) -> some View {
        Group {
            if item.kind == "liked_songs" && item.art.url == nil { likedArt(side: side) }
            else if item.kind == "library_folder" {
                ZStack {
                    RoundedRectangle(cornerRadius: metrics.corner(skin.artworkCorner(side, flat: 4),side:side)).fill(palette.elevatedSurface)
                    Image(systemName:"folder.fill").font(.system(size:side*0.42)).foregroundStyle(palette.muted)
                }.frame(width:side,height:side).accessibilityHidden(true)
            } else {
                Artwork(art:item.art,size:side).clipShape(item.kind == "artist" ? AnyShape(Circle()) :
                    AnyShape(RoundedRectangle(cornerRadius:metrics.corner(skin.artworkCorner(side,flat:4),side:side))))
            }
        }
    }

    private func itemActions(_ item: LibraryData.Item) -> [RustifyActionItem] {
        guard libraryData?.legacy != true else { return [] }
        var actions: [RustifyActionItem] = [
            .init(title:item.pinned ? "Unpin" : "Pin to library",icon:item.pinned ? "pin.slash" : "pin") {
                Task { await model.setLibraryPin(item.uri, pinned: !item.pinned, folderURI: folderURI) }
            }
        ]
        if item.kind == "library_folder" {
            actions.append(.init(title:"Rename folder",icon:"pencil") {
                renameFolderItem = item; folderName = item.title; showCreateFolder = true
            })
        } else if !["liked_songs","your_episodes"].contains(item.kind) && model.savedURIs.contains(item.uri) {
            actions.append(.init(title:"Remove from library",icon:"minus.circle", destructive:true) {
                Task { await model.setSaved(item.uri,saving:false,folderURI:folderURI) }
            })
        }
        return actions
    }

    private func itemRow(_ item: LibraryData.Item) -> some View {
        HStack(spacing: 5) {
            NavigationLink(value:itemRoute(item)) {
                HStack(spacing:12) {
                    itemArtwork(item,side:56)
                    VStack(alignment:.leading,spacing:3) {
                        Text(item.title).font(.body.weight(.medium)).lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                        HStack(spacing:4) {
                            if item.pinned { Image(systemName:"pin.fill").font(.caption).foregroundStyle(palette.accent).accessibilityLabel("Pinned") }
                            if model.isSavedOffline(item.uri) { Image(systemName:"arrow.down.circle.fill").foregroundStyle(palette.play).accessibilityLabel("Downloaded") }
                            Text(itemByline(item)).font(.subheadline).foregroundStyle(palette.muted).lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                        }
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    Spacer(minLength:0)
                }.frame(minHeight:metrics.rowHeight ?? 60).contentShape(Rectangle())
            }.buttonStyle(.plain).accessibilityIdentifier("library.item." + item.uri)
            if !itemActions(item).isEmpty {
                RustifyActionMenu(header:.init(title:item.title,subtitle:item.subtitle,artwork:item.art.preferredURL(quality: artworkQuality, targetPixels: 52 * displayScale)),items:itemActions(item)) {
                    Image(systemName:"ellipsis").frame(width:44,height:44).foregroundStyle(palette.muted)
                }.accessibilityLabel("Actions for " + item.title).accessibilityIdentifier("library.item.actions." + item.uri)
            }
        }
    }

    private func itemTile(_ item: LibraryData.Item) -> some View {
        VStack(alignment:.leading,spacing:5) {
            NavigationLink(value:itemRoute(item)) {
                VStack(alignment:.leading,spacing:6) {
                    GeometryReader { box in itemArtwork(item,side:max(1,box.size.width)) }.aspectRatio(1,contentMode:.fit)
                    Text(item.title).font(.subheadline.weight(.semibold)).lineLimit(2)
                    Text(itemByline(item)).font(.caption).foregroundStyle(palette.muted).lineLimit(2)
                }.frame(maxWidth:.infinity,alignment:.leading).contentShape(Rectangle())
            }.buttonStyle(.plain)
            if !itemActions(item).isEmpty {
                RustifyActionMenu(header:.init(title:item.title,subtitle:item.subtitle,artwork:item.art.preferredURL(quality: artworkQuality, targetPixels: 52 * displayScale)),items:itemActions(item)) {
                    Label(item.pinned ? "Pinned" : "Actions",systemImage:item.pinned ? "pin.fill" : "ellipsis")
                        .font(.caption).foregroundStyle(palette.muted).frame(minHeight:44)
                }.accessibilityLabel("Actions for " + item.title)
            }
        }
    }

    private func itemByline(_ item: LibraryData.Item) -> String {
        let kind = ["playlist":"Playlist","liked_songs":"Playlist","album":"Album","artist":"Artist",
                    "podcast":"Podcast","episode":"Episode","your_episodes":"Podcast","audiobook":"Audiobook","library_folder":"Folder"][item.kind] ?? ""
        let detail = !item.subtitle.isEmpty && item.subtitle != kind ? item.subtitle :
            (item.count.map { "\($0) " + (item.kind == "library_folder" ? "playlists" : "items") } ?? "")
        return [kind,detail].filter { !$0.isEmpty }.joined(separator:" · ")
    }

    private func likedArt(side: CGFloat) -> some View {
        let cached = model.home?.sections.lazy.flatMap(\.cards).first { $0.uri == "spotify:collection:tracks" }
        return ZStack {
            LinearGradient(colors: [palette.play, palette.elevatedSurface], startPoint: .topLeading, endPoint: .bottomTrailing)
            Image(systemName: "heart.fill").font(.system(size: max(17, side * 0.34), weight: .semibold))
                .foregroundStyle(palette.text)
            if let url = cached?.art.preferredURL(quality: artworkQuality, targetPixels: side * displayScale) {
                AsyncImage(url: url) { image in image.resizable().scaledToFill() } placeholder: { Color.clear }
                    .frame(width: side, height: side)
            }
        }
        .frame(width: side, height: side)
        .clipShape(RoundedRectangle(cornerRadius: metrics.corner(skin == .glass ? 8 : 3,side:side)))
        .accessibilityHidden(true)
    }

    private var likedSongsTile: some View {
        NavigationLink(value: Route(kind: "liked_songs", uri: "spotify:collection:tracks")) {
            VStack(alignment: .leading, spacing: 6) {
                GeometryReader { proxy in likedArt(side: max(1, proxy.size.width)) }
                    .aspectRatio(1, contentMode: .fit)
                Text("Liked Songs").font(.subheadline.weight(.semibold))
                Text("Your saved tracks").font(.caption).foregroundStyle(palette.muted)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private var filterChips: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(LibraryFilter.allCases.filter { filter in
                    filter == .all || filter == selectedFilter || filter == .playlists || filter == .downloads || filter == .local ||
                    (libraryData?.items ?? []).contains { accepts($0, filter: filter) }
                }, id: \.self) { filter in
                    BrowseFilterChip(title: filter.rawValue, isSelected: selectedFilter == filter) {
                        selectedFilter = filter
                    }
                    .accessibilityIdentifier("library.filter.\(filter.rawValue)")
                }
            }
        }
        .scrollIndicators(.hidden)
    }

    private var likedSongsRow: some View {
        NavigationLink(value: Route(kind: "liked_songs", uri: "spotify:collection:tracks")) {
            HStack(spacing: 12) {
                likedArt(side: 56)
                VStack(alignment: .leading, spacing: 3) {
                    Text("Liked Songs").font(.body.weight(.medium))
                    Text("Playlist · Your saved tracks").font(.subheadline).foregroundStyle(palette.muted)
                }
                Spacer(minLength: 0)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private var hasDownloads: Bool {
        model.canUseProviderDownloads && (model.offline?.active != nil ||
            !(model.offline?.playlists ?? []).isEmpty ||
            !(model.offline?.tracks ?? []).isEmpty ||
            model.offline?.lastError != nil)
    }

    private func heading(_ title: String) -> some View {
        Text(title).font(.title3.bold()).foregroundStyle(palette.text)
            .accessibilityAddTraits(.isHeader)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func offlineKind(_ uri: String) -> String {
        if uri.hasPrefix("spotify:album:") { return "album" }
        if uri == "spotify:collection:tracks" { return "liked_songs" }
        return "playlist"
    }
}

struct SettingsView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativeAccountProfile) private var account
    @Environment(\.dynamicTypeSize) private var typeSize
    @AppStorage("audioQuality") private var audioQuality = 0
    @State private var showDevices = false
    @State private var confirmSignOut = false
    @Environment(\.nativeAutomaticColors) private var autoColors
    var onBack: (() -> Void)? = nil

    var body: some View {
        SettingsPage("Settings", onBack: onBack) {
            if let username = model.currentUsername, !username.isEmpty {
                NavigationLink {
                    ProfileView(uri: "spotify:user:\(username)")
                } label: {
                    HStack(spacing: 13) {
                        NativeAccountAvatar(initial: String(displayName(username).prefix(1)), size: 44)
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(displayName(username)).font(.headline)
                                .lineLimit(typeSize.isAccessibilitySize ? nil : 2).fixedSize(horizontal: false, vertical: true)
                            Text("View profile").font(.subheadline).foregroundStyle(palette.muted)
                        }
                        Spacer(minLength: 4)
                        SettingsChevron()
                    }
                    .frame(minHeight: 58)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("settings.profile")
            }
            SettingsRows {
                SettingsLink("Playback", icon: directoryIcon("play.circle"), id: "settings.playback") { PlaybackSettingsView() }
                SettingsLink("Media quality", icon: directoryIcon("waveform"), detail: AudioQualitySettingsView.name(audioQuality),
                             id: "settings.audioQuality") { AudioQualitySettingsView() }
                Button { showDevices = true } label: {
                    SettingsEntry("Devices", icon: directoryIcon("hifispeaker.2"))
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("settings.devices")
                Toggle("Sync with Connect", isOn: Binding(get: { model.connectEnabled ?? false }, set: { enabled in
                    Task { _ = await model.setConnectEnabled(enabled) }
                }))
                .tint(palette.accent).frame(minHeight:56)
                .disabled(model.connectEnabled == nil || model.connectSettingPending)
                .accessibilityIdentifier("connect.sync")
                if model.connectEnabled == nil || model.connectSettingPending {
                    ProgressView().frame(maxWidth:.infinity,alignment:.leading)
                }
                Text("Control playback from other devices. Turn off to use this iPhone independently.")
                    .font(.subheadline).foregroundStyle(palette.muted).padding(.bottom,5)
                SettingsLink("Appearance", icon: directoryIcon("circle.lefthalf.filled"), detail: appearanceSummary,
                             id: "settings.appearance") { AppearanceView() }
                SettingsLink("Privacy and social", icon: directoryIcon("hand.raised"), detail: skin == .glass ? "Blocked artists" : nil,
                             id: "settings.privacy") { BlockedArtistsView() }
                SettingsLink("Network", icon: directoryIcon("network"), detail: skin == .glass ? "Proxy settings" : nil,
                             id: "settings.network") { ProxyView() }
            }
            VStack(alignment: .leading, spacing: 9) {
                Rectangle().fill(palette.muted.opacity(0.22)).frame(height: 1).accessibilityHidden(true)
                Button(role: .destructive) { confirmSignOut = true } label: {
                    SettingsEntry("Sign out", icon: directoryIcon("rectangle.portrait.and.arrow.right"), chevron: false)
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("settings.signOut")
            }
        }
        .toolbarBackground(skin == .spotify ? palette.elevatedSurface : palette.chromeBackground, for: .navigationBar)
        .task { await model.loadConnectEnabled() }
        .sheet(isPresented: $showDevices) { ConnectView() }
        .confirmationDialog("Sign out of Rustify?", isPresented: $confirmSignOut, titleVisibility: .visible) {
            Button("Sign out", role: .destructive) { Task { await model.signOut() } }
            Button("Cancel", role: .cancel) {}
        }
    }

    private func displayName(_ username: String) -> String {
        guard let name = account?.name.trimmingCharacters(in: .whitespacesAndNewlines),
              !name.isEmpty else { return username }
        return name
    }

    private func directoryIcon(_ symbol: String) -> String? { skin == .glass ? symbol : nil }

    private var appearanceSummary: String {
        let label = skin.title
        return autoColors || label == palette.name ? label : "\(label) · \(palette.name)"
    }
}

// These components are shared by the directory, the editors and the audio/network pages.
struct SettingsPage<Content: View>: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativePalette) private var palette
    let title: String
    let onBack: (() -> Void)?
    let showBack: Bool
    let content: Content

    init(_ title: String, onBack: (() -> Void)? = nil, showBack: Bool = true,
         @ViewBuilder content: () -> Content) {
        self.title = title
        self.onBack = onBack
        self.showBack = showBack
        self.content = content()
    }

    @ViewBuilder var body: some View {
        if #available(iOS 27.0, *) {
            // The status bar is a separate toolbar placement. Keep its foreground
            // consistent even when the navigation bar's background is automatic.
            settingsContent.toolbarColorScheme(palette.colorScheme, for: .statusBar)
        } else {
            // On iOS 26, navigation toolbar color is honored only while its
            // background is visible; Apple light needs a stable light backdrop.
            settingsContent.toolbarBackground(
                skin == .spotify || (skin == .apple && palette.colorScheme == .light) ? .visible : .automatic,
                for: .navigationBar)
        }
    }

    private var settingsContent: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: skin == .glass ? 22 : 25) { content }
                .frame(maxWidth: 660, alignment: .leading)
                .padding(.horizontal, 18)
                .padding(.top, 15)
                .padding(.bottom, 32)
                .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .navigationBarBackButtonHidden(!showBack || skin == .spotify || onBack != nil)
        .toolbar {
            if showBack && (skin == .spotify || onBack != nil) {
                ToolbarItem(placement: .topBarLeading) {
                    Button {
                        if let onBack { onBack() } else { dismiss() }
                    } label: {
                        Image(systemName: "chevron.backward")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(palette.text)
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Back")
                    .accessibilityIdentifier(onBack == nil ? "settings.back" : "settings.done")
                }
                .sharedBackgroundVisibility(skin == .spotify ? .hidden : .automatic)
            }
        }
        .nativeThemeScreen()
    }
}

struct SettingsRows<Content: View>: View {
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativePalette) private var palette
    let content: Content
    init(@ViewBuilder content: () -> Content) { self.content = content() }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, skin == .glass ? 14 : 0)
            .padding(.vertical, skin == .glass ? 3 : 0)
            .background {
                if skin == .glass {
                    Color.clear.nativeGlassPlate(RoundedRectangle(cornerRadius: 18))
                }
            }
    }
}

struct SettingsGroup<Content: View>: View {
    let title: String
    let content: Content
    init(_ title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            SettingsHeading(title)
            SettingsRows { content }
        }
    }
}

struct SettingsHeading: View {
    let title: String
    init(_ title: String) { self.title = title }
    var body: some View {
        Text(title).font(.title3.weight(.bold)).accessibilityAddTraits(.isHeader)
    }
}

private struct SettingsChevron: View {
    @Environment(\.nativePalette) private var palette
    var body: some View {
        Image(systemName: "chevron.forward")
            .font(.caption.weight(.semibold)).foregroundStyle(palette.muted)
            .accessibilityHidden(true)
    }
}

private struct SettingsEntry: View {
    @Environment(\.nativePalette) private var palette
    @Environment(\.dynamicTypeSize) private var typeSize
    let title: String
    let icon: String?
    let detail: String?
    let chevron: Bool
    init(_ title: String, icon: String?, detail: String? = nil, chevron: Bool = true) {
        self.title = title; self.icon = icon; self.detail = detail; self.chevron = chevron
    }
    private var stackedLabels: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.body.weight(.medium)).foregroundStyle(palette.text)
            if let detail { Text(detail).font(.subheadline).foregroundStyle(palette.muted) }
        }
        .fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private var labels: some View {
        if icon == nil, !typeSize.isAccessibilitySize, let detail {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) {
                    Text(title).font(.body.weight(.medium)).foregroundStyle(palette.text)
                        .fixedSize(horizontal: true, vertical: false)
                    Spacer(minLength: 8)
                    Text(detail).font(.subheadline).foregroundStyle(palette.muted)
                        .fixedSize(horizontal: true, vertical: false)
                }
                stackedLabels
            }
        } else {
            stackedLabels
        }
    }

    var body: some View {
        HStack(spacing: 15) {
            if let icon {
                Image(systemName: icon).font(.system(size: 21, weight: .regular))
                    .foregroundStyle(palette.muted).frame(width: 24).accessibilityHidden(true)
            }
            labels
                .frame(maxWidth: .infinity, alignment: .leading)
            if chevron { SettingsChevron() }
        }
        .padding(.vertical, 6)
        .frame(minHeight: 56).contentShape(Rectangle())
    }
}

private struct SettingsLink<Destination: View>: View {
    let title: String, id: String
    let icon: String?
    let detail: String?
    let destination: () -> Destination
    init(_ title: String, icon: String?, detail: String? = nil, id: String,
         @ViewBuilder destination: @escaping () -> Destination) {
        self.title = title; self.icon = icon; self.detail = detail; self.id = id; self.destination = destination
    }
    var body: some View {
        NavigationLink(destination: destination) { SettingsEntry(title, icon: icon, detail: detail) }
            .buttonStyle(.plain).accessibilityIdentifier(id)
    }
}

private struct PlaybackSettingsView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @AppStorage("autoAdvance") private var autoAdvance = true
    @AppStorage("autoplay") private var autoplay = true

    var body: some View {
        SettingsPage("Playback") {
            SettingsRows {
                Toggle("Continue playback", isOn: $autoAdvance)
                    .tint(palette.accent)
                    .frame(minHeight: 56)
                    .onChange(of: autoAdvance) { _, enabled in
                        Task { await model.setAutoAdvance(enabled) }
                    }
                    .accessibilityIdentifier("settings.autoAdvance")
                Text("Automatically play the next track when a song ends.")
                    .font(.subheadline).foregroundStyle(palette.muted).padding(.bottom, 9)
                Toggle("Autoplay", isOn: $autoplay)
                    .tint(palette.accent).frame(minHeight: 56)
                    .onChange(of: autoplay) { _, enabled in Task { await model.setAutoplay(enabled) } }
                    .accessibilityIdentifier("settings.autoplay")
                Text("Play similar music when the current queue ends.")
                    .font(.subheadline).foregroundStyle(palette.muted).padding(.bottom, 9)
            }
            SettingsGroup("Sound") {
                SettingsLink("Equalizer", icon: "slider.vertical.3", id: "settings.equalizer") { EqualizerView() }
                SettingsLink("Transpose", icon: "pianokeys", id: "settings.transpose") { TransposeView() }
            }
        }
    }
}

private struct AudioQualitySettingsView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @AppStorage("audioQuality") private var quality = 0
    // Matches AudioQuality::ALL / from_index used by the bridge, not the Rust discriminants.
    private static let options = ["Automatic", "Low", "Normal", "High", "Very High", "Lossless"]
    static func name(_ index: Int) -> String { options.indices.contains(index) ? options[index] : options[0] }

    var body: some View {
        SettingsPage("Media quality") {
            SettingsGroup("Streaming quality") {
                ForEach(Self.options.indices, id: \.self) { index in
                    Button {
                        guard index != quality else { return }
                        quality = index
                        Task { await model.saveAudioQuality(index) }
                    } label: {
                        HStack {
                            Text(Self.name(index))
                                .foregroundStyle(palette.text)
                            Spacer(minLength: 6)
                            if quality == index {
                                Image(systemName: "checkmark").foregroundStyle(palette.accent).accessibilityHidden(true)
                            }
                        }
                        .frame(minHeight: 50).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(index == quality ? [.isSelected] : [])
                    .accessibilityIdentifier("quality.\(index)")
                }
            }
            Text("If a track isn’t available in your preferred quality, Rustify uses an available format.")
                .font(.subheadline).foregroundStyle(palette.muted)
        }
    }
}

struct BlockedArtistsView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.nativePalette) private var palette
    @State private var knownNames: [String: String] = [:]
    private func identifyAvailableArtists() {
        let blocked = model.blockedArtistURIs
        guard !blocked.isEmpty else { knownNames = [:]; return }
        var names = [String: String]()
        let cards = (model.home?.sections.flatMap(\.cards) ?? []) + (model.search?.artists ?? [])
        for card in cards where blocked.contains(card.uri) && !card.title.isEmpty { names[card.uri] = card.title }
        let tracks = (model.offline?.tracks ?? []) + model.localTracks +
            (model.player?.upcoming ?? []) + [model.player?.track].compactMap { $0 }
        for track in tracks {
            for artist in track.artists where blocked.contains(artist.uri) && !artist.name.isEmpty {
                names[artist.uri] = artist.name
            }
        }
        knownNames = names
    }

    var body: some View {
        SettingsPage("Blocked artists") {
            Text("Applies to playback in Rustify on this iPhone, for this account. It does not change your Spotify profile.")
                .font(.subheadline).foregroundStyle(palette.muted)
            if model.blockedArtistURIs.isEmpty {
                VStack(alignment: .leading, spacing: 7) {
                    SettingsHeading("No blocked artists")
                    Text("Artists you block from their profile will appear here.")
                        .font(.body).foregroundStyle(palette.muted)
                }
            } else {
                SettingsRows {
                    ForEach(model.blockedArtistURIs.sorted(), id: \.self) { uri in
                        HStack(spacing: 10) {
                            VStack(alignment: .leading, spacing: 3) {
                                Text(knownNames[uri] ?? "Artist").font(.body.weight(.medium))
                                if knownNames[uri] == nil {
                                    Text(uri.components(separatedBy: ":").last ?? uri)
                                        .lineLimit(1).truncationMode(.middle)
                                        .font(.caption).foregroundStyle(palette.muted)
                                }
                            }
                            Spacer(minLength: 4)
                            Button("Unblock") { Task { await model.toggleBlockedArtist(uri) } }
                                .font(.subheadline.weight(.semibold))
                                .frame(minHeight: 44)
                                .accessibilityLabel("Unblock \(knownNames[uri] ?? uri)")
                        }
                        .frame(minHeight: 56)
                    }
                }
            }
        }
        .onAppear(perform: identifyAvailableArtists)
        .onChange(of: model.blockedArtistURIs) { _, _ in identifyAvailableArtists() }
    }
}

struct NativePalette: Identifiable, Codable, Hashable {
    let id: String
    var name: String
    var topHex: String
    var bottomHex: String
    var accentHex: String

    // These tokens describe the presentation, not the saved theme. Never persist system settings.
    fileprivate var presentation: NativePalettePresentation?
    private enum CodingKeys: String, CodingKey { case id, name, topHex, bottomHex, accentHex }

    var top: Color { presentation?.top.color ?? Color(hex: topHex) }
    var bottom: Color { presentation?.bottom.color ?? Color(hex: bottomHex) }
    var accent: Color { presentation?.accent.color ?? Color(hex: accentHex) }
    var text: Color { presentation?.text.color ?? Color(hex: themeColors.text) }
    var muted: Color { presentation?.muted.color ?? Color(hex: themeColors.muted) }
    var surface: Color {
        if let presentation { return presentation.surface.color.opacity(presentation.opacity) }
        return Color(hex: themeColors.surface).opacity(themeColors.opacity)
    }
    var play: Color { presentation?.play.color ?? Color(hex: themeColors.play) }
    var danger: Color { presentation?.danger.color ?? Color(hex: isLight ? "#A52A37" : "#FF6B73") }
    var prefersOpaqueMaterial: Bool { presentation?.opaqueMaterial ?? false }
    var onAccent: Color { (presentation?.accent ?? ThemeRGB(accentHex)).ink.color }
    var onPlay: Color { (presentation?.play ?? ThemeRGB(themeColors.play)).ink.color }
    var inverseText: Color { (presentation?.text ?? ThemeRGB(themeColors.text)).ink.color }

    // Cover hues still supply the color; every actual foreground used over that
    // color (subtitle, controls and live remote-device status) must remain legible.
    private var mediaInks: [ThemeRGB] {
        if let p = presentation { return [p.text, p.muted, p.accent, p.play] }
        return [ThemeRGB(themeColors.text), ThemeRGB(themeColors.muted), ThemeRGB(accentHex), ThemeRGB(themeColors.play)]
    }

    private func mediaWash(_ art: ThemeRGB?, weight: Double) -> ThemeRGB {
        let wall = presentation?.bottom ?? ThemeRGB(bottomHex)
        let base = presentation?.top ?? ThemeRGB(topHex)
        let hue = art ?? (presentation?.accent ?? ThemeRGB(accentHex))
        let color = base.toward(hue, by: art == nil ? weight * 0.36 : weight)
        return color.legible(on: mediaInks, toward: wall, minimum: presentation?.minimumContrast ?? 4.55)
    }

    fileprivate func artworkStops(_ art: ThemeRGB?, weight: Double, strength: Double = 1) -> (Color, Color) {
        let bounded = min(1, max(0, strength))
        let wall = presentation?.bottom ?? ThemeRGB(bottomHex)
        let start = mediaWash(art, weight: weight * bounded)
        let middle = playingPanelRGB(art, strength: bounded)
        guard isLight else { return (start.color, middle.color) }
        // Bright saturated custom colors can each pass at their endpoints yet
        // lose contrast between them. Validate the dimmest point of both segments.
        let minimum = presentation?.minimumContrast ?? 4.55
        let inks = mediaInks
        func passes(_ amount: Double) -> Bool {
            let first = start.toward(wall, by: amount)
            let second = middle.toward(wall, by: amount)
            return [first.dimmest(to: second), second.dimmest(to: wall)].allSatisfy { sample in
                inks.allSatisfy { sample.contrast(with: $0) >= minimum }
            }
        }
        let shift = passes(0) ? 0 : ThemeRGB.minimumShift(passes)
        return (start.toward(wall, by: shift).color, middle.toward(wall, by: shift).color)
    }

    var background: LinearGradient {
        LinearGradient(stops: [.init(color: top, location: 0), .init(color: bottom, location: 0.22),
                               .init(color: bottom, location: 1)], startPoint: .top, endPoint: .bottom)
    }
    var chromeBackground: Color { bottom }
    var dockBackground: Color { id == "spotify" ? .black : bottom }
    var searchFill: Color {
        let base = presentation?.bottom ?? ThemeRGB(bottomHex)
        let white = ThemeRGB.white
        return base.toward(white, by: isLight ? 0.84 : 0.91).color
    }
    var searchInk: Color { ThemeRGB.black.color }
    var searchHint: Color { ThemeRGB("#414141").color }
    private func categoryRGB(for key: String, catalog: UInt32?) -> ThemeRGB {
        let hash = key.utf8.reduce(UInt64(1469598103934665603)) { ($0 ^ UInt64($1)) &* 1099511628211 }
        let choices = ["#244F83", "#663F91", "#176B53", "#AA4B28", "#943E66", "#46508A", "#7C5C18"]
        let source = catalog.map { value in
            ThemeRGB(r: Double((value >> 16) & 255) / 255,
                     g: Double((value >> 8) & 255) / 255,
                     b: Double(value & 255) / 255)
        } ?? ThemeRGB(choices[Int(hash % UInt64(choices.count))])
        let tint = presentation?.accent ?? ThemeRGB(accentHex)
        let mixed = source.toward(tint, by: 0.12)
        let ink = mixed.ink
        let paper = ink == .white ? ThemeRGB.black : ThemeRGB.white
        return mixed.legible(on: [ink], toward: paper, minimum: presentation?.minimumContrast ?? 4.55)
    }
    func categoryFill(for key: String, catalog: UInt32? = nil) -> Color {
        categoryRGB(for: key, catalog: catalog).color
    }
    func categoryInk(for key: String, catalog: UInt32? = nil) -> Color {
        categoryRGB(for: key, catalog: catalog).ink.color
    }

    var elevatedSurface: Color {
        if let presentation { return presentation.elevated.color }
        let base = ThemeRGB(bottomHex)
        return base.toward(ThemeRGB(themeColors.surface), by: themeColors.opacity).color
    }
    private func playingPanelRGB(_ art: ThemeRGB?, strength: Double = 1) -> ThemeRGB {
        let base = presentation?.elevated ?? ThemeRGB(bottomHex)
        guard let art else { return base }
        let bottom = presentation?.bottom ?? ThemeRGB(bottomHex)
        let panel = base.toward(art, by: 0.42 * min(1, max(0, strength)))
        return panel.legible(on: mediaInks, toward: bottom,
                             minimum: presentation?.minimumContrast ?? 4.55)
    }
    fileprivate func playingPanel(_ art: ThemeRGB?, strength: Double = 1) -> Color {
        playingPanelRGB(art, strength: strength).color
    }

    var playerBackground: LinearGradient {
        LinearGradient(stops: [.init(color: top, location: 0), .init(color: bottom, location: 0.78),
                               .init(color: bottom, location: 1)], startPoint: .top, endPoint: .bottom)
    }
    var cardRadius: CGFloat { 8 }
    var coverRadius: CGFloat { 4 }
    var colorScheme: ColorScheme { isLight ? .light : .dark }

    private var isCustom: Bool { id == "custom" || id.hasPrefix("custom-") }
    private var isLight: Bool {
        id == "apple-light" || (isCustom && ThemeRGB(topHex).toward(ThemeRGB(bottomHex), by: 0.5).ink == .black)
    }

    fileprivate func adapted(reduceTransparency: Bool, increaseContrast: Bool) -> Self {
        // The small headroom avoids rounding an exactly-on-the-line value below WCAG AA.
        let threshold = increaseContrast ? 7.05 : 4.55
        let ink: ThemeRGB = isLight ? .black : .white
        let paper: ThemeRGB = isLight ? .white : .black
        let tokens = themeColors
        // A custom gradient may span pure white to black. Keep both ends legible for one
        // foreground; never rewrite the saved colors or alter the raw swatch in the editor.
        var top = ThemeRGB(topHex).legible(on: [ink], toward: paper, minimum: threshold)
        var bottom = ThemeRGB(bottomHex).legible(on: [ink], toward: paper, minimum: threshold)
        if isLight && top.dimmest(to: bottom).contrast(with: ink) < threshold {
            // Two saturated endpoints can each pass even though their midpoint is much darker.
            let shift = ThemeRGB.minimumShift { t in
                top.toward(paper, by: t).dimmest(to: bottom.toward(paper, by: t))
                    .contrast(with: ink) >= threshold
            }
            top = top.toward(paper, by: shift)
            bottom = bottom.toward(paper, by: shift)
        }
        let source = isCustom ? (isLight ? bottom : top) : ThemeRGB(tokens.surface)
        let alpha = tokens.opacity
        let topPanel = top.toward(source, by: alpha)
        let bottomPanel = bottom.toward(source, by: alpha)
        // Pre-composite the native tint, rather than drawing the bright raw overlay opaque.
        let opaque = reduceTransparency || increaseContrast
        let panel = opaque ? topPanel.toward(bottomPanel, by: 0.5) : source
        let grouped = isLight ? ThemeRGB.white : ThemeRGB("#1C1C1E")
        let elevated = bottomPanel
        var backgrounds = [top, bottom, grouped, elevated] + (opaque ? [panel] : [topPanel, bottomPanel])
        if isLight {
            backgrounds.append(top.dimmest(to: bottom))
            if !opaque { backgrounds.append(topPanel.dimmest(to: bottomPanel)) }
        }
        func foreground(_ hex: String) -> ThemeRGB {
            ThemeRGB(hex).legible(on: backgrounds, toward: ink, minimum: threshold)
        }
        var result = self
        result.presentation = .init(top: top, bottom: bottom, text: foreground(tokens.text),
                                    muted: foreground(tokens.muted), accent: foreground(accentHex),
                                    play: foreground(tokens.play),
                                    danger: foreground(isLight ? "#A52A37" : "#FF6B73"),
                                    surface: panel, elevated: elevated,
                                    opacity: reduceTransparency || increaseContrast ? 1 : alpha,
                                    minimumContrast: threshold,
                                    opaqueMaterial: reduceTransparency || increaseContrast)
        return result
    }

    private var themeColors: NativeThemeColors {
        switch id {
        case "catppuccin-mocha": return .init("#CDD6F4", "#A6ADC8", "#45475A", 0.50, "#CBA6F7")
        case "deep-sea": return .init("#E6FBFF", "#9CC3CD", "#78D7E6", 0.10, "#4FE0D0")
        case "dracula": return .init("#F8F8F2", "#B4B9D2", "#44475A", 0.60, "#50FA7B")
        case "ember": return .init("#FFF1EA", "#D1AEA1", "#FFAA82", 0.10, "#FFB48F")
        case "everforest": return .init("#D3C6AA", "#A9B1A4", "#4F585E", 0.50, "#A7C080")
        case "gruvbox": return .init("#EBDBB2", "#BDAE93", "#504945", 0.50, "#FE8019")
        case "nord": return .init("#ECEFF4", "#B8C2D3", "#4C566A", 0.45, "#88C0D0")
        case "rose-pine": return .init("#E0DEF4", "#A5A1BF", "#403D52", 0.55, "#EB6F92")
        case "sakura": return .init("#FFF0F6", "#D6AEC2", "#FFB4D2", 0.10, "#FFC4DA")
        case "tokyo-night": return .init("#C0CAF5", "#9AA5CE", "#3B4261", 0.50, "#BB9AF7")
        case "true-black": return .init("#F4F4F4", "#A6A6A6", "#FFFFFF", 0.07, "#FFFFFF")
        case "spotify": return .init("#FFFFFF", "#B3B3B3", "#282828", 0.80, "#1ED760")
        case "liquid-glass": return .init("#F7F7FF", "#C3C4D8", "#515377", 0.48, "#7C82FF")
        case "apple-light": return .init("#1D1D1F", "#62626A", "#E9E9EE", 0.60, "#0064E1")
        case "apple-dark": return .init("#F5F5F7", "#B2B2B7", "#37373C", 0.60, "#0091FF")
        default:
            return isLight
                ? .init("#161622", "#525265", bottomHex, 0.15, accentHex)
                : .init("#F7F7FF", "#B8B8CC", topHex, 0.45, accentHex)
        }
    }

    static let all: [NativePalette] = [
        .init(id: "liquid-glass", name: "Liquid Glass", topHex: "#353666", bottomHex: "#0B0B14", accentHex: "#7C82FF"),
        .init(id: "catppuccin-mocha", name: "Catppuccin Mocha", topHex: "#181825", bottomHex: "#11111B", accentHex: "#CBA6F7"),
        .init(id: "deep-sea", name: "Deep Sea", topHex: "#062A3C", bottomHex: "#030F1A", accentHex: "#4FE0D0"),
        .init(id: "dracula", name: "Dracula", topHex: "#282A36", bottomHex: "#1B1C25", accentHex: "#BD93F9"),
        .init(id: "ember", name: "Ember", topHex: "#2B1512", bottomHex: "#120808", accentHex: "#FF9B6A"),
        .init(id: "everforest", name: "Everforest", topHex: "#2D353B", bottomHex: "#232A2E", accentHex: "#A7C080"),
        .init(id: "gruvbox", name: "Gruvbox", topHex: "#282828", bottomHex: "#1D2021", accentHex: "#FABD2F"),
        .init(id: "nord", name: "Nord", topHex: "#2E3440", bottomHex: "#242933", accentHex: "#88C0D0"),
        .init(id: "rose-pine", name: "Rosé Pine", topHex: "#1F1D2E", bottomHex: "#191724", accentHex: "#EBBCBA"),
        .init(id: "sakura", name: "Sakura", topHex: "#3A1D33", bottomHex: "#180C18", accentHex: "#FFA6C9"),
        .init(id: "tokyo-night", name: "Tokyo Night", topHex: "#1A1B26", bottomHex: "#13141C", accentHex: "#7AA2F7"),
        .init(id: "true-black", name: "True Black", topHex: "#000000", bottomHex: "#000000", accentHex: "#FFFFFF"),
        .init(id: "spotify", name: "Spotify", topHex: "#202020", bottomHex: "#121212", accentHex: "#1ED760"),
    ]

    static func custom(from json: String) -> [NativePalette] {
        guard let data = json.data(using: .utf8),
              let palettes = try? JSONDecoder().decode([NativePalette].self, from: data) else {
            return []
        }
        var seen = Set<String>()
        return palettes.filter { palette in
            palette.id.hasPrefix("custom-") && palette.id.count > "custom-".count &&
            !palette.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty &&
            validHex(palette.topHex) && validHex(palette.bottomHex) && validHex(palette.accentHex) &&
            seen.insert(palette.id).inserted
        }
    }

    static func json(for palettes: [NativePalette]) -> String {
        guard let data = try? JSONEncoder().encode(palettes),
              let json = String(data: data, encoding: .utf8) else { return "[]" }
        return json
    }

    static func validHex(_ value: String) -> Bool {
        let digits = value.hasPrefix("#") ? value.dropFirst() : value[...]
        return digits.utf8.count == 6 && digits.utf8.allSatisfy {
            (48...57).contains($0) || (65...70).contains($0) || (97...102).contains($0)
        }
    }

    static let interfaceID = "interface"
    static func interfaceDefault(_ skin: NativeSkin, scheme: ColorScheme) -> NativePalette {
        switch skin {
        case .spotify: return all.first { $0.id == "spotify" }!
        case .glass: return all.first { $0.id == "liquid-glass" }!
        case .apple:
            if scheme == .light {
                return .init(id: "apple-light", name: "Apple Music", topHex: "#F6F6F8",
                             bottomHex: "#FFFFFF", accentHex: "#0064E1")
            }
            return .init(id: "apple-dark", name: "Apple Music", topHex: "#242426",
                         bottomHex: "#1C1C1E", accentHex: "#0091FF")
        }
    }

    static func selected(_ id: String, customAccent: String,
                         customPalettesJSON: String = "[]") -> NativePalette {
        if id == interfaceID {
            return .init(id: interfaceID, name: "Interface colors", topHex: "#202020",
                         bottomHex: "#121212", accentHex: "#1ED760")
        }
        if id == "custom" {
            return .init(id: "custom", name: "Custom", topHex: "#292940",
                         bottomHex: "#0C0C18", accentHex: validHex(customAccent) ? customAccent : "#7C82FF")
        }
        if let custom = custom(from: customPalettesJSON).first(where: { $0.id == id }) {
            return custom
        }
        return all.first(where: { $0.id == id }) ?? all[0]
    }
}

fileprivate struct NativePalettePresentation: Hashable {
    let top, bottom, text, muted, accent, play, danger, surface, elevated: ThemeRGB
    let opacity: Double
    let minimumContrast: Double
    let opaqueMaterial: Bool
}

// Relative luminance uses *linear* sRGB; the commonly used weighted raw RGB sum
// picks white (3.23:1) on the Liquid Glass accent when black is legible (6.50:1).
fileprivate struct ThemeRGB: Hashable, Sendable {
    let r, g, b: Double

    static let black = Self(r: 0, g: 0, b: 0)
    static let white = Self(r: 1, g: 1, b: 1)
    init(r: Double, g: Double, b: Double) { self.r = r; self.g = g; self.b = b }
    init(_ hex: String) {
        let digits = hex.hasPrefix("#") ? hex.dropFirst() : hex[...]
        let value = NativePalette.validHex(hex) ? Int(digits, radix: 16) ?? 0x7C82FF : 0x7C82FF
        self.init(r: Double((value >> 16) & 255) / 255, g: Double((value >> 8) & 255) / 255,
                  b: Double(value & 255) / 255)
    }
    var color: Color { Color(.sRGB, red: r, green: g, blue: b) }
    var ink: Self { contrast(with: .black) >= contrast(with: .white) ? .black : .white }

    private var luminance: Double {
        func linear(_ v: Double) -> Double { v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4) }
        return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }
    func contrast(with other: Self) -> Double {
        let a = luminance, b = other.luminance
        return (max(a, b) + 0.05) / (min(a, b) + 0.05)
    }
    func toward(_ other: Self, by t: Double) -> Self {
        Self(r: r + t * (other.r - r), g: g + t * (other.g - g), b: b + t * (other.b - b))
    }
    // sRGB relative luminance along an interpolated gradient is convex. Its maximum
    // is an endpoint; its minimum can be between endpoints when channels cross.
    func dimmest(to other: Self) -> Self {
        if r <= other.r && g <= other.g && b <= other.b { return self }
        if r >= other.r && g >= other.g && b >= other.b { return other }
        var low = 0.0, high = 1.0
        for _ in 0..<18 {
            let a = (2 * low + high) / 3, b = (low + 2 * high) / 3
            if toward(other, by: a).luminance < toward(other, by: b).luminance { high = b }
            else { low = a }
        }
        return toward(other, by: (low + high) / 2)
    }
    func legible(on backgrounds: [Self], toward target: Self, minimum: Double) -> Self {
        func passes(_ value: Self) -> Bool { backgrounds.allSatisfy { value.contrast(with: $0) >= minimum } }
        if passes(self) { return self }
        return toward(target, by: Self.minimumShift { passes(toward(target, by: $0)) })
    }
    static func minimumShift(_ passes: (Double) -> Bool) -> Double {
        var low = 0.0, high = 1.0
        for _ in 0..<12 {
            let mid = (low + high) / 2
            if passes(mid) { high = mid } else { low = mid }
        }
        return high
    }
}

// An interface governs layout and material, independently of the persisted colors.
enum NativeSkin: String, CaseIterable {
    case spotify = "spotify"
    case glass = "liquid-glass"
    case apple = "apple-music"

    var title: String {
        switch self {
        case .spotify: "Spotify"
        case .glass: "Liquid Glass"
        case .apple: "Apple Music"
        }
    }
    var usesMaterial: Bool { self != .spotify }

    // Small thumb and shelf cover corners follow the interface, not the palette.
    func artworkCorner(_ side: CGFloat, flat: CGFloat = 4) -> CGFloat {
        switch self {
        case .spotify: return flat
        case .glass: return min(10, max(6, side * 0.14))
        case .apple: return min(10, max(5, side * 0.105))
        }
    }

    static func selected(_ stored: String, paletteID: String) -> Self {
        Self(rawValue: stored) ?? (paletteID == "liquid-glass" ? .glass : .spotify)
    }
}

enum NativeAppleAppearance: String, CaseIterable {
    case system, light, dark
    var title: String { rawValue.capitalized }
    func scheme(system: ColorScheme) -> ColorScheme {
        switch self { case .system: system; case .light: .light; case .dark: .dark }
    }
}

// Geometry belongs to the layout, never the color palette. Stored overrides
// are optional so installing an update leaves accepted layouts unchanged.
struct NativeLayoutMetrics: Codable, Equatable {
    var artworkRadius: CGFloat? = nil
    var rowHeight: CGFloat? = nil
    var coverScale: CGFloat = 1
    var glassTint: Double = 0.45
    // Optional additions preserve every previously saved layout dictionary.
    var coverColor: Double? = nil
    var backgroundFromMusic: Bool? = nil
    var blurredArtwork: Bool? = nil
    var backdropBlur: Double? = nil
    var edgeHighlights: Double? = nil

    var coverColorStrength: Double { coverColor ?? 1 }
    var usesMusicBackdrop: Bool { backgroundFromMusic ?? true }
    var usesBlurredArtwork: Bool { blurredArtwork ?? true }
    var artworkBlurRadius: Double { backdropBlur ?? 52 }
    var outlineStrength: Double { edgeHighlights ?? 0 }

    var sanitized: Self {
        var v = self
        v.artworkRadius = artworkRadius.flatMap { $0.isFinite ? min(18, max(0, $0)) : nil }
        v.rowHeight = rowHeight.flatMap { $0.isFinite ? min(78, max(52, $0)) : nil }
        v.coverScale = coverScale.isFinite ? min(1.22, max(0.80, coverScale)) : 1
        v.glassTint = glassTint.isFinite ? min(0.82, max(0.18, glassTint)) : 0.45
        v.coverColor = coverColor.flatMap { $0.isFinite ? min(1, max(0, $0)) : nil }
        v.backdropBlur = backdropBlur.flatMap { $0.isFinite ? min(72, max(24, $0)) : nil }
        v.edgeHighlights = edgeHighlights.flatMap { $0.isFinite ? min(1, max(0, $0)) : nil }
        return v
    }
    static func all(_ json: String) -> [String: Self] {
        guard let data = json.data(using: .utf8),
              let values = try? JSONDecoder().decode([String: Self].self, from: data) else { return [:] }
        return values.filter { NativeSkin(rawValue: $0.key) != nil }.mapValues { $0.sanitized }
    }
    static func read(_ json: String, for skin: NativeSkin) -> Self { all(json)[skin.rawValue] ?? Self() }
    static func saving(_ value: Self, for skin: NativeSkin, in json: String) -> String {
        var values = all(json); values[skin.rawValue] = value.sanitized
        return (try? JSONEncoder().encode(values)).flatMap { String(data: $0, encoding: .utf8) } ?? json
    }
    func corner(_ original: CGFloat, side: CGFloat) -> CGFloat {
        // A flush cover with no radius (e.g. Spotify Quick Access) keeps its joined edge.
        original == 0 ? 0 : min(side / 2, artworkRadius ?? original)
    }
}

private struct NativeLayoutMetricsKey: EnvironmentKey {
    static let defaultValue = NativeLayoutMetrics()
}
private struct NativeAppleSpotifyPlayerKey: EnvironmentKey {
    static let defaultValue = false
}
private struct NativeAutomaticColorsKey: EnvironmentKey {
    static let defaultValue = false
}
private struct NativeArtworkQualityKey: EnvironmentKey {
    static let defaultValue: NativeArtworkQuality = .automatic
}
private struct NativePlaybackLowPowerKey: EnvironmentKey {
    static let defaultValue = false
}
private struct NativeReduceMotionKey: EnvironmentKey {
    static let defaultValue = false
}

private struct NativeSkinKey: EnvironmentKey {
    static let defaultValue: NativeSkin = .spotify
}
private struct BackdropArtworkKey: EnvironmentKey {
    static let defaultValue: URL? = nil
}
private struct NativeAccountProfileKey: EnvironmentKey {
    static let defaultValue: ProfileData? = nil
}
private struct OpenRustifyAccountKey: EnvironmentKey {
    static let defaultValue: (() -> Void)? = nil
}

extension EnvironmentValues {
    var nativeSkin: NativeSkin {
        get { self[NativeSkinKey.self] }
        set { self[NativeSkinKey.self] = newValue }
    }
    var nativeLayoutMetrics: NativeLayoutMetrics {
        get { self[NativeLayoutMetricsKey.self] }
        set { self[NativeLayoutMetricsKey.self] = newValue }
    }
    var nativeAppleSpotifyPlayer: Bool {
        get { self[NativeAppleSpotifyPlayerKey.self] }
        set { self[NativeAppleSpotifyPlayerKey.self] = newValue }
    }
    var nativeAutomaticColors: Bool {
        get { self[NativeAutomaticColorsKey.self] }
        set { self[NativeAutomaticColorsKey.self] = newValue }
    }
    var nativeArtworkQuality: NativeArtworkQuality {
        get { self[NativeArtworkQualityKey.self] }
        set { self[NativeArtworkQualityKey.self] = newValue }
    }
    var nativePlaybackLowPower: Bool {
        get { self[NativePlaybackLowPowerKey.self] }
        set { self[NativePlaybackLowPowerKey.self] = newValue }
    }
    var nativeReduceMotion: Bool {
        get { self[NativeReduceMotionKey.self] }
        set { self[NativeReduceMotionKey.self] = newValue }
    }
    fileprivate var nativeBackdropArtwork: URL? {
        get { self[BackdropArtworkKey.self] }
        set { self[BackdropArtworkKey.self] = newValue }
    }
    var nativeAccountProfile: ProfileData? {
        get { self[NativeAccountProfileKey.self] }
        set { self[NativeAccountProfileKey.self] = newValue }
    }
    fileprivate var openRustifyAccount: (() -> Void)? {
        get { self[OpenRustifyAccountKey.self] }
        set { self[OpenRustifyAccountKey.self] = newValue }
    }
}

private struct NativePaletteScope: ViewModifier {
    let source: NativePalette
    @AppStorage("nativeLayout") private var layoutID = ""
    @AppStorage("nativeInterfaceMetrics") private var metricsJSON = "{}"
    @AppStorage("nativeAppleAppearance") private var appleAppearanceID = NativeAppleAppearance.system.rawValue
    @AppStorage("nativeAppleSpotifyPlayer") private var appleSpotifyPlayer = false
    @AppStorage("nativeArtworkQuality") private var artworkQualityID = "automatic"
    @AppStorage("nativePlaybackLowPower") private var playbackLowPower = false
    @AppStorage("nativeReduceMotion") private var appReduceMotion = false
    @Environment(\.colorScheme) private var systemScheme
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        let skin = NativeSkin.selected(layoutID, paletteID: source.id)
        let auto = source.id == NativePalette.interfaceID
        let appleAppearance = NativeAppleAppearance(rawValue: appleAppearanceID) ?? .system
        let raw = auto ? NativePalette.interfaceDefault(skin, scheme: appleAppearance.scheme(system: systemScheme)) : source
        let palette = raw.adapted(reduceTransparency: reduceTransparency,
                                  increaseContrast: contrast == .increased)
        content
            .environment(\.nativePalette, palette)
            .environment(\.nativeSkin, skin)
            .environment(\.nativeLayoutMetrics, NativeLayoutMetrics.read(metricsJSON, for: skin))
            .environment(\.nativeAppleSpotifyPlayer, appleSpotifyPlayer)
            .environment(\.nativeAutomaticColors, auto)
            .environment(\.nativeArtworkQuality, NativeArtworkQuality(rawValue: artworkQualityID) ?? .automatic)
            .environment(\.nativePlaybackLowPower, playbackLowPower)
            .environment(\.nativeReduceMotion, appReduceMotion || systemReduceMotion)
            .preferredColorScheme(auto && skin == .apple && appleAppearance == .system ? nil : palette.colorScheme)
            .tint(palette.accent)
    }
}

private struct NativeThemeColors {
    let text: String
    let muted: String
    let surface: String
    let opacity: Double
    let play: String

    init(_ text: String, _ muted: String, _ surface: String, _ opacity: Double, _ play: String) {
        self.text = text
        self.muted = muted
        self.surface = surface
        self.opacity = opacity
        self.play = play
    }
}

private struct NativePaletteKey: EnvironmentKey {
    static let defaultValue = NativePalette.selected("spotify", customAccent: "#7C82FF")
        .adapted(reduceTransparency: false, increaseContrast: false)
}

extension EnvironmentValues {
    var nativePalette: NativePalette {
        get { self[NativePaletteKey.self] }
        set { self[NativePaletteKey.self] = newValue }
    }
}

enum ArtworkSurfaceStyle { case hero, player, backdrop }

struct ArtworkTintSurface: View {
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativeLayoutMetrics) private var metrics
    @State private var color: ThemeRGB?
    let url: URL?
    let style: ArtworkSurfaceStyle

    init(url: URL?, style: ArtworkSurfaceStyle) {
        self.url = url
        self.style = style
    }

    var body: some View {
        let weight: Double = switch style {
        case .hero: 0.80
        case .player: 0.77
        case .backdrop: 0.45
        }
        let strength = skin == .spotify ? metrics.coverColorStrength : 1
        let activeURL = strength > 0 ? url : nil
        let stops = palette.artworkStops(color, weight: weight, strength: strength)
        LinearGradient(stops: [
            .init(color: stops.0, location: 0),
            .init(color: stops.1, location: style == .hero ? 0.52 : 0.46),
            .init(color: palette.chromeBackground, location: style == .backdrop ? 0.82 : 1)
        ], startPoint: .top, endPoint: .bottom)
        .task(id: activeURL) {
            color = nil
            guard let activeURL else { return }
            let sample = await ArtworkColors.shared.color(for: activeURL)
            if !Task.isCancelled { color = sample }
        }
        .accessibilityHidden(true)
        .allowsHitTesting(false)
    }
}

private struct NativeScreenBackdrop: View {
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.nativeBackdropArtwork) private var artwork
    @Environment(\.nativeLayoutMetrics) private var metrics
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    var body: some View {
        ZStack {
            if skin == .glass && !reduceTransparency && !palette.prefersOpaqueMaterial && metrics.usesMusicBackdrop {
                ArtworkTintSurface(url: artwork, style: .backdrop)
                if metrics.usesBlurredArtwork, let artwork {
                    GeometryReader { frame in
                        AsyncImage(url: artwork) { phase in
                            if let image = phase.image {
                                image.resizable().scaledToFill()
                                    .frame(width: frame.size.width, height: frame.size.height)
                                    .clipped().blur(radius: CGFloat(metrics.artworkBlurRadius))
                                    .opacity(0.22)
                                    .blendMode(palette.colorScheme == .dark ? .multiply : .screen)
                            }
                        }
                    }
                    .clipped().accessibilityHidden(true)
                }
            } else { palette.chromeBackground }
        }
        .ignoresSafeArea()
        .allowsHitTesting(false)
    }
}

private struct NativeLibraryScreen: ViewModifier {
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    func body(content: Content) -> some View {
        content
            .scrollContentBackground(.hidden)
            .background { NativeScreenBackdrop() }
            .foregroundStyle(palette.text)
            .tint(palette.accent)
            .toolbarColorScheme(palette.colorScheme, for: .navigationBar)
            .toolbarBackground(palette.chromeBackground, for: .navigationBar)
            .toolbarBackground(skin == .spotify ? .visible : .automatic, for: .navigationBar)
    }
}

private struct NativeThemeRows: ViewModifier {
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    func body(content: Content) -> some View {
        content
            .listRowBackground(skin == .glass ? palette.elevatedSurface : Color.clear)
            .listRowSeparatorTint(palette.muted.opacity(0.18))
    }
}

// Reserve the actual optical material for floating navigation in Liquid Glass.
// Solid fallback is intentional: transparency must never be required to operate it.
struct NativeGlassPlate<S: Shape>: ViewModifier {
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeLayoutMetrics) private var metrics
    @Environment(\.accessibilityReduceTransparency) private var opaque
    let shape: S
    func body(content: Content) -> some View {
        if opaque || palette.prefersOpaqueMaterial {
            content.background(palette.elevatedSurface, in: shape)
                .overlay { shape.stroke(palette.muted.opacity(0.38), lineWidth: 1).allowsHitTesting(false) }
        } else {
            content.glassEffect(.regular.tint(palette.elevatedSurface.opacity(metrics.glassTint)), in: shape)
                .overlay {
                    shape.stroke(palette.text.opacity(0.25 * metrics.outlineStrength), lineWidth: 1)
                        .allowsHitTesting(false).accessibilityHidden(true)
                }
        }
    }
}

extension View {
    func nativeThemeScreen() -> some View { modifier(NativeLibraryScreen()) }
    func nativeLibraryScreen() -> some View { modifier(NativeLibraryScreen()) }
    func nativeThemeRows() -> some View { modifier(NativeThemeRows()) }
    func nativeGlassPlate<S: Shape>(_ shape: S) -> some View { modifier(NativeGlassPlate(shape: shape)) }
}

private extension Color {
    init(hex: String) { self = ThemeRGB(hex).color }

    var hexString: String {
        var red: CGFloat = 0
        var green: CGFloat = 0
        var blue: CGFloat = 0
        var alpha: CGFloat = 0
        guard UIColor(self).getRed(&red, green: &green, blue: &blue, alpha: &alpha) else {
            return "#7C82FF"
        }
        return String(format: "#%02X%02X%02X",
                      Int((red * 255).rounded()), Int((green * 255).rounded()),
                      Int((blue * 255).rounded()))
    }
}

struct AppearanceView: View {
    @Environment(\.nativePalette) private var palette
    @Environment(\.nativeSkin) private var skin
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.colorScheme) private var systemScheme
    @AppStorage("nativeLayout") private var layout = ""
    @AppStorage("nativePalette") private var paletteID = "spotify"
    @AppStorage("nativeAppleAppearance") private var appleAppearanceID = NativeAppleAppearance.system.rawValue
    @AppStorage("nativeAppleSpotifyPlayer") private var appleSpotifyPlayer = false
    @AppStorage("nativeCustomAccent") private var customAccent = "#7C82FF"
    @AppStorage("nativeCustomPalettes") private var customPalettesJSON = "[]"
    @AppStorage("nativeLibraryGrid") private var libraryGrid = false
    @AppStorage("nativeArtworkQuality") private var artworkQualityID = "automatic"
    @AppStorage("nativePlaybackLowPower") private var playbackLowPower = false
    @AppStorage("nativeReduceMotion") private var appReduceMotion = false
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
    @State private var editingPalette: NativePalette?
    @State private var deleting: NativePalette?
    @State private var editAccent = false

    private var artworkQualityNote: String {
        switch NativeArtworkQuality(rawValue: artworkQualityID) ?? .automatic {
        case .low: return "Uses the smallest available cover, saving traffic and memory."
        case .automatic: return "Chooses an available cover size suited to the display."
        case .highest: return "Uses the largest cover image supplied by the catalog."
        }
    }
    private var artworkQualityPicker: some View {
        Picker("Artwork quality", selection: $artworkQualityID) {
            Text("Low").tag("low")
            Text("Automatic").tag("automatic")
            Text("Highest").tag("highest")
        }.accessibilityIdentifier("appearance.artworkQuality")
    }
    private var artworkQualityControl: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Artwork quality").font(.subheadline.weight(.medium))
            if typeSize.isAccessibilitySize { artworkQualityPicker.pickerStyle(.menu) }
            else { artworkQualityPicker.pickerStyle(.segmented) }
        }
    }
    private var playbackAnimationPicker: some View {
        Picker("Playback animation", selection: $playbackLowPower) {
            Text("Smooth").tag(false)
            Text("Energy saver").tag(true)
        }.accessibilityIdentifier("appearance.playbackAnimation")
    }

    private var saved: [NativePalette] { NativePalette.custom(from: customPalettesJSON) }
    private var active: NativePalette {
        NativePalette.selected(paletteID, customAccent: customAccent, customPalettesJSON: customPalettesJSON)
    }
    private var catalog: [NativePalette] {
        NativePalette.all.filter { $0.id == "spotify" } + NativePalette.all.filter { $0.id != "spotify" }
    }
    private var columns: [GridItem] {
        Array(repeating: GridItem(.flexible(minimum: 0), spacing: 14, alignment: .leading),
              count: typeSize.isAccessibilitySize ? 1 : 2)
    }

    var body: some View {
        SettingsPage("Appearance") {
            VStack(alignment: .leading, spacing: 12) {
                SettingsHeading("Interface")
                LazyVGrid(columns: columns, alignment: .leading, spacing: 12) {
                    ForEach(NativeSkin.allCases, id: \.rawValue) { option in
                        Button { layout = option.rawValue } label: {
                            InterfaceSwatch(option: option, selected: skin == option)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(option.title + " interface")
                        .accessibilityAddTraits(skin == option ? [.isSelected] : [])
                        .accessibilityIdentifier("skin." + option.rawValue)
                    }
                }
            }

            if skin == .apple {
                SettingsGroup("Apple Music") {
                    if paletteID != NativePalette.interfaceID {
                        Button { choosePalette(NativePalette.interfaceID) } label: {
                            SettingsEntry("Use interface colors", icon: "sun.max")
                        }.buttonStyle(.plain).accessibilityIdentifier("skin.apple.autoColors")
                        Text("Light and Dark apply when using interface colors; your chosen palette is unchanged.")
                            .font(.caption).foregroundStyle(palette.muted).padding(.bottom, 9)
                    }
                    Picker("Appearance", selection: $appleAppearanceID) {
                        ForEach(NativeAppleAppearance.allCases, id: \.rawValue) { option in
                            Text(option.title).tag(option.rawValue)
                        }
                    }
                    .pickerStyle(.segmented)
                    .disabled(paletteID != NativePalette.interfaceID)
                    .accessibilityIdentifier("skin.apple.appearance")
                    Toggle("Spotify-style player", isOn: $appleSpotifyPlayer)
                        .frame(minHeight: 48)
                        .accessibilityIdentifier("skin.apple.spotifyPlayer")
                }
            }

            SettingsRows {
                SettingsLink("Theme settings", icon: skin.usesMaterial ? "slider.horizontal.3" : nil,
                             detail: skin.title, id: "skin.tuning") { LayoutTuningView(skin: skin) }
                if NativeIconChoice.available && UIApplication.shared.supportsAlternateIcons {
                    SettingsLink("App icon", icon: skin.usesMaterial ? "app" : nil,
                                 id: "appearance.appIcon") { AppIconSettingsView() }
                }
            }

            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    SettingsHeading("Color palette")
                    Spacer(minLength: 6)
                    Button { createTheme() } label: {
                        Label("New", systemImage: "plus").font(.subheadline.weight(.semibold))
                            .padding(.horizontal, 5).frame(minHeight: 44)
                    }
                    .accessibilityLabel("New palette")
                    .accessibilityIdentifier("theme.create")
                }
                Button { choosePalette(NativePalette.interfaceID) } label: {
                    let scheme = (NativeAppleAppearance(rawValue: appleAppearanceID) ?? .system).scheme(system: systemScheme)
                    let colors = NativePalette.interfaceDefault(skin, scheme: scheme)
                    HStack(spacing: 10) {
                        HStack(spacing: 0) {
                            Color(hex: colors.bottomHex); Color(hex: colors.topHex); Color(hex: colors.accentHex)
                        }.frame(width: 34, height: 23).clipShape(RoundedRectangle(cornerRadius: 4))
                            .accessibilityHidden(true)
                        Text("Interface colors").foregroundStyle(palette.text).font(.subheadline)
                        Spacer(minLength: 0)
                        if paletteID == NativePalette.interfaceID {
                            Image(systemName: "checkmark").foregroundStyle(palette.accent).accessibilityHidden(true)
                        }
                    }.frame(minHeight: 48).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(paletteID == NativePalette.interfaceID ? [.isSelected] : [])
                .accessibilityIdentifier("theme.interface")
                if !saved.isEmpty {
                    ForEach(saved) { theme in
                        HStack(spacing: 4) {
                            Button { choosePalette(theme.id) } label: {
                                PaletteRow(palette: theme, isSelected: active.id == theme.id)
                            }
                            .buttonStyle(.plain)
                            .accessibilityAddTraits(active.id == theme.id ? [.isSelected] : [])
                            .accessibilityIdentifier("theme." + theme.id)
                            RustifyActionMenu(header: .init(title: theme.name, symbol: "circle.lefthalf.filled"), items: [
                                .init(title: "Edit palette", icon: "pencil") { editingPalette = theme },
                                .init(title: "Delete palette", icon: "trash", destructive: true) { deleting = theme }
                            ]) {
                                Image(systemName: "ellipsis").frame(width: 44, height: 44)
                                    .foregroundStyle(palette.muted).contentShape(Rectangle())
                            }
                            .accessibilityLabel("Actions for \(theme.name)").accessibilityIdentifier("theme.menu." + theme.id)
                        }
                    }
                }
                Button { editAccent = true } label: {
                    HStack(spacing: 10) {
                        Circle().fill(Color(hex: customAccent))
                            .frame(width: 23, height: 23)
                            .overlay { Circle().strokeBorder(palette.muted.opacity(0.4)) }
                            .frame(width: 34).accessibilityHidden(true)
                        Text("Custom accent").font(.body).foregroundStyle(palette.text)
                        Spacer(minLength: 4)
                        if active.id == "custom" {
                            Image(systemName: "checkmark").foregroundStyle(palette.accent).accessibilityHidden(true)
                        }
                        SettingsChevron()
                    }
                    .frame(minHeight: 46).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(active.id == "custom" ? [.isSelected] : [])
                .accessibilityIdentifier("theme.custom")
                Rectangle().fill(palette.muted.opacity(0.20)).frame(height: 1).accessibilityHidden(true)
                LazyVGrid(columns: columns, alignment: .leading, spacing: 2) {
                    ForEach(catalog) { theme in
                        Button { choosePalette(theme.id) } label: {
                            PaletteRow(palette: theme, isSelected: active.id == theme.id)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(theme.name)
                        .accessibilityAddTraits(active.id == theme.id ? [.isSelected] : [])
                        .accessibilityIdentifier("theme." + theme.id)
                    }
                }
            }

            SettingsGroup("For every theme") {
                Toggle("Library as covers only", isOn: $libraryGrid)
                    .frame(minHeight: 48).accessibilityIdentifier("appearance.libraryGrid")
                Text("The accessible list remains available at large text sizes.")
                    .font(.caption).foregroundStyle(palette.muted).padding(.bottom, 8)
                artworkQualityControl
                Text(artworkQualityNote)
                    .font(.caption).foregroundStyle(palette.muted).padding(.bottom, 6)
            }
            SettingsGroup("Performance") {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Playback animation").font(.subheadline.weight(.medium))
                    if typeSize.isAccessibilitySize {
                        playbackAnimationPicker.pickerStyle(.menu)
                    } else {
                        playbackAnimationPicker.pickerStyle(.segmented)
                    }
                    Text("Energy saver requests up to 30 updates per second for the custom playback displays. Scrolling and system animations follow iOS.")
                        .font(.caption).foregroundStyle(palette.muted)
                }.padding(.vertical, 6)
                Toggle("Reduce motion", isOn: $appReduceMotion)
                    .frame(minHeight: 48).accessibilityIdentifier("appearance.reduceMotion")
                if systemReduceMotion {
                    Text("System Reduce Motion is also enabled.")
                        .font(.caption).foregroundStyle(palette.muted)
                }
            }
        }
        .sheet(item: $editingPalette) { draft in
            PaletteEditorView(palette: draft, isNew: !saved.contains { $0.id == draft.id }, onSave: saveTheme)
        }
        .sheet(isPresented: $editAccent) {
            AccentSettingsView(accent: customAccent) { color in
                customAccent = color
                choosePalette("custom")
            }
        }
        .confirmationDialog("Delete palette?", isPresented: Binding(
            get: { deleting != nil }, set: { if !$0 { deleting = nil } }
        ), titleVisibility: .visible, presenting: deleting) { theme in
            Button("Delete \(theme.name)", role: .destructive) {
                if active.id == theme.id { choosePalette(skin == .apple ? NativePalette.interfaceID : skin.rawValue) }
                customPalettesJSON = NativePalette.json(for: saved.filter { $0.id != theme.id })
            }
            Button("Cancel", role: .cancel) {}
        }
    }

    private func choosePalette(_ id: String) {
        // Older versions inferred the skin from the palette. Freeze the current skin *before*
        // changing the color for the first time; a color change must never rearrange the UI.
        if NativeSkin(rawValue: layout) == nil { layout = skin.rawValue }
        paletteID = id
    }
    private func createTheme() {
        let source = paletteID == NativePalette.interfaceID ? palette : active
        editingPalette = NativePalette(id: "custom-\(UUID().uuidString)", name: "",
                                       topHex: source.topHex, bottomHex: source.bottomHex, accentHex: source.accentHex)
    }
    private func saveTheme(_ theme: NativePalette) {
        var list = saved
        if let i = list.firstIndex(where: { $0.id == theme.id }) { list[i] = theme }
        else { list.append(theme) }
        customPalettesJSON = NativePalette.json(for: list)
        choosePalette(theme.id)
    }
}

// Deliberately compare the arrangements in the *same* colors. Artwork + title,
// playback overlay and dock move with the interface; changing a color never moves them.
private struct InterfaceSwatch: View {
    @Environment(\.nativePalette) private var p
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    let option: NativeSkin
    let selected: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Canvas { g, size in
                let w = size.width, h = size.height
                let glass = option == .glass
                func rect(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ height: CGFloat,
                          _ radius: CGFloat, _ color: Color) {
                    let bounds = CGRect(x: x, y: y, width: max(0, width), height: max(0, height))
                    g.fill(Path(roundedRect: bounds, cornerRadius: radius), with: .color(color))
                }
                rect(0, 0, w, h, 8, p.elevatedSurface)
                if option == .apple {
                    rect(w * 0.06, 4, w * 0.22, 5, 2, p.text)
                    for i in 0..<2 {
                        let x = w * (0.06 + 0.48 * CGFloat(i))
                        rect(x, 13, w * 0.42, h - 39, 5, p.accent.opacity(i == 0 ? 0.75 : 0.42))
                        rect(x, h - 24, w * 0.23, 2.8, 1.4, p.muted)
                    }
                    rect(w * 0.08, h - 18, w * 0.84, 8, 4, p.chromeBackground)
                    rect(w * 0.11, h - 16.5, 5, 5, 2, p.accent)
                    rect(w * 0.18, h - 15, w * 0.33, 2, 1, p.muted)
                    rect(w * 0.20, h - 8, w * 0.60, 7, 3.5, p.chromeBackground)
                    for i in 0..<3 {
                        rect(w * (0.32 + CGFloat(i) * 0.15), h - 6, 3, 3, 1.5, i == 0 ? p.accent : p.muted)
                    }
                } else if glass {
                    rect(0, 0, w, h, 8, p.accent.opacity(reduceTransparency ? 0.09 : 0.14))
                    rect(w * 0.09, 7, w * 0.48, h - 18, 6, p.chromeBackground)
                    rect(w * 0.13, 11, w * 0.40, h - 33, 4, p.accent.opacity(0.65))
                    rect(w * 0.17, h - 18, w * 0.26, 3, 1.5, p.muted)
                    rect(w * 0.62, 15, w * 0.25, 4, 2, p.muted)
                    rect(w * 0.62, 23, w * 0.17, 3, 1.5, p.muted.opacity(0.6))
                    rect(w * 0.56, h - 19, w * 0.29, 13, 6.5, p.chromeBackground)
                    rect(w * 0.88, h - 19, 12, 12, 6, p.chromeBackground)
                    rect(w * 0.88 + 3, h - 14, 6, 2, 1, p.muted)
                    rect(w * 0.88 + 5, h - 16, 2, 6, 1, p.muted)
                    for i in 0..<3 {
                        rect(w * (0.61 + CGFloat(i) * 0.085), h - 14, 3.5, 3.5, 1.75,
                             i == 0 ? p.accent : p.muted)
                    }
                } else {
                    for i in 0..<2 {
                        let x = w * (0.055 + 0.475 * CGFloat(i))
                        rect(x, 7, w * 0.415, 13, 2, p.chromeBackground)
                        rect(x, 7, 13, 13, 1.5, p.accent.opacity(i == 0 ? 0.8 : 0.45))
                        rect(x + 17, 12, w * 0.16, 3, 1.5, p.muted)
                    }
                    rect(w * 0.055, 25, w * 0.89, 13, 3, p.chromeBackground)
                    rect(w * 0.075, 28, 7, 7, 1, p.accent.opacity(0.7))
                    rect(w * 0.075 + 12, 30, w * 0.28, 3, 1.5, p.muted)
                    rect(0, h - 12, w, 12, 0, p.chromeBackground)
                    for i in 0..<4 {
                        rect(w * (0.12 + CGFloat(i) * 0.24), h - 8, 3.5, 3.5, 1.75,
                             i == 0 ? p.accent : p.muted)
                    }
                }
            }
            .frame(height: 54)
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay {
                RoundedRectangle(cornerRadius: 8)
                    .strokeBorder(selected ? p.accent : p.muted.opacity(0.32), lineWidth: selected ? 2 : 1)
            }
            HStack(spacing: 5) {
                Text(option.title)
                    .font(.subheadline.weight(selected ? .semibold : .regular)).foregroundStyle(p.text)
                Spacer(minLength: 0)
                if selected {
                    Image(systemName: "checkmark").font(.caption.weight(.bold)).foregroundStyle(p.accent)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }
}

enum NativeIconChoice: String, CaseIterable {
    case glass = "Glass"
    case dark = "Dark"
    case graphite = "Graphite"
    case silver = "Silver"
    case midnight = "Midnight"
    case classic = "Classic"

    var alternateName: String? { self == .glass ? nil : "AppIcon" + rawValue }
    var previewName: String { "IconPreview" + rawValue }
    static var available: Bool { allCases.allSatisfy { UIImage(named: $0.previewName) != nil } }
}

private struct AppIconSettingsView: View {
    @Environment(\.nativePalette) private var palette
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var selectedAlternate: String?
    @State private var changing = false
    @State private var failure: String?

    var body: some View {
        SettingsPage("App icon") {
            if UIApplication.shared.supportsAlternateIcons && NativeIconChoice.available {
                let columns = Array(repeating: GridItem(.flexible(minimum: 0), spacing: 16),
                                    count: typeSize.isAccessibilitySize ? 1 : 3)
                LazyVGrid(columns: columns, spacing: 17) {
                    ForEach(NativeIconChoice.allCases, id: \.rawValue) { icon in
                        let selected = selectedAlternate == icon.alternateName
                        Button { select(icon) } label: {
                            VStack(spacing: 7) {
                                Image(icon.previewName).resizable().scaledToFit()
                                    .frame(maxWidth: 88)
                                    .clipShape(RoundedRectangle(cornerRadius: 17))
                                    .accessibilityHidden(true)
                                    .padding(3)
                                    .overlay {
                                        RoundedRectangle(cornerRadius: 20)
                                            .strokeBorder(selected ? palette.accent : Color.clear, lineWidth: 2)
                                    }
                                HStack(spacing: 4) {
                                    Text(icon.rawValue).font(.caption.weight(selected ? .semibold : .regular))
                                        .foregroundStyle(palette.text)
                                    if selected {
                                        Image(systemName: "checkmark").font(.caption2.bold())
                                            .foregroundStyle(palette.accent).accessibilityHidden(true)
                                    }
                                }
                            }
                            .frame(maxWidth: .infinity).contentShape(Rectangle())
                        }
                        .buttonStyle(.plain).disabled(changing)
                        .accessibilityLabel(icon.rawValue + " app icon")
                        .accessibilityAddTraits(selected ? [.isSelected] : [])
                        .accessibilityIdentifier("appIcon." + icon.rawValue.lowercased())
                    }
                }
                if changing { ProgressView().frame(maxWidth: .infinity) }
                if let failure {
                    Text(failure).font(.subheadline).foregroundStyle(palette.muted)
                        .accessibilityIdentifier("appIcon.error")
                }
                Text("Your system controls dark, clear and tinted icon appearances. The chosen design is independent of the app's theme.")
                    .font(.footnote).foregroundStyle(palette.muted)
            } else {
                Text("Changing the app icon is unavailable on this device.")
                    .font(.subheadline).foregroundStyle(palette.muted)
            }
        }
        .onAppear { selectedAlternate = UIApplication.shared.alternateIconName }
    }

    private func select(_ choice: NativeIconChoice) {
        guard UIApplication.shared.supportsAlternateIcons, !changing,
              UIApplication.shared.alternateIconName != choice.alternateName else { return }
        changing = true
        failure = nil
        UIApplication.shared.setAlternateIconName(choice.alternateName) { error in
            Task { @MainActor in
                selectedAlternate = UIApplication.shared.alternateIconName
                failure = error?.localizedDescription
                changing = false
            }
        }
    }
}

private struct LayoutTuningView: View {
    @Environment(\.nativePalette) private var palette
    @Environment(\.dynamicTypeSize) private var typeSize
    @AppStorage("nativeInterfaceMetrics") private var json = "{}"
    @AppStorage("nativeAppleAppearance") private var appleAppearanceID = NativeAppleAppearance.system.rawValue
    @AppStorage("nativeAppleSpotifyPlayer") private var appleSpotifyPlayer = false
    let skin: NativeSkin
    private var current: NativeLayoutMetrics { NativeLayoutMetrics.read(json, for: skin) }

    var body: some View {
        SettingsPage(skin.title) {
            Text("These settings belong to the selected interface. Every interface keeps its own.")
                .font(.subheadline).foregroundStyle(palette.muted)

            if skin == .spotify {
                SettingsGroup("Color") {
                    tuning("Color from the cover", value: Binding(
                        get: { current.coverColorStrength }, set: { value in change { $0.coverColor = value } }),
                        range: 0...1, step: 0.05, format: percentage, id: "layout.coverColor")
                    Text("Controls cover-derived color in detail pages, the player and the mini-player.")
                        .font(.caption).foregroundStyle(palette.muted)
                }
            }

            if skin == .glass {
                SettingsGroup("Background") {
                    Text("Background of the window").font(.subheadline.weight(.medium))
                    backgroundChoice("From the music", music: true)
                    backgroundChoice("From the theme", music: false)
                    Toggle("Blurred artwork", isOn: Binding(
                        get: { current.usesBlurredArtwork }, set: { value in change { $0.blurredArtwork = value } }))
                        .frame(minHeight: 48)
                        .disabled(!current.usesMusicBackdrop || palette.prefersOpaqueMaterial)
                        .accessibilityIdentifier("layout.blurredArtwork")
                    tuning("Backdrop blur", value: Binding(
                        get: { current.artworkBlurRadius }, set: { value in change { $0.backdropBlur = value } }),
                        range: 24...72, step: 4, format: { "\(Int($0)) pt" }, id: "layout.backdropBlur")
                        .disabled(!current.usesMusicBackdrop || !current.usesBlurredArtwork || palette.prefersOpaqueMaterial)
                    Text("The background can follow the current artwork or use the active palette. Cover blur is separate from the native glass material.")
                        .font(.caption).foregroundStyle(palette.muted)
                }
            }

            if skin.usesMaterial {
                SettingsGroup("Glass") {
                    Text("Glass tint presets").font(.subheadline.weight(.medium))
                    Group {
                        if typeSize.isAccessibilitySize {
                            VStack(alignment: .leading, spacing: 6) { tintPresets }
                        } else {
                            ViewThatFits(in: .horizontal) {
                                HStack(spacing: 6) { tintPresets }
                                VStack(alignment: .leading, spacing: 6) { tintPresets }
                            }
                        }
                    }
                    .disabled(palette.prefersOpaqueMaterial)
                    tuning("Tint strength", value: Binding(
                        get: { current.glassTint }, set: { value in change { $0.glassTint = value } }),
                        range: 0.18...0.82, step: 0.02, format: percentage, id: "layout.glassTint")
                        .disabled(palette.prefersOpaqueMaterial)
                    tuning("Outline highlight", value: Binding(
                        get: { current.outlineStrength }, set: { value in change { $0.edgeHighlights = value } }),
                        range: 0...1, step: 0.1, format: percentage, id: "layout.edgeHighlights")
                        .disabled(palette.prefersOpaqueMaterial)
                    Text("iOS handles the glass refraction and optical blur. Tint and the additional edge highlight can be adjusted here.")
                        .font(.caption).foregroundStyle(palette.muted)
                    if palette.prefersOpaqueMaterial {
                        Text("System accessibility settings keep glass surfaces opaque.")
                            .font(.caption).foregroundStyle(palette.muted)
                    }
                }
            }

            SettingsGroup("Artwork and spacing") {
                tuning("Artwork corners", value: Binding(
                    get: { Double(current.artworkRadius ?? skin.artworkCorner(48)) },
                    set: { value in change { $0.artworkRadius = CGFloat(value) } }),
                    range: 0...18, step: 1, format: { "\(Int($0)) pt" }, id: "layout.artworkRadius")
                tuning("Shelf cover size", value: Binding(
                    get: { Double(current.coverScale) }, set: { value in change { $0.coverScale = CGFloat(value) } }),
                    range: 0.80...1.22, step: 0.02, format: percentage, id: "layout.coverScale")
                let automaticRowHeight = current.rowHeight == nil
                tuning("Row height", value: Binding(
                    get: { Double(current.rowHeight ?? 56) }, set: { value in change { $0.rowHeight = CGFloat(value) } }),
                    range: 52...78, step: 1, format: {
                        automaticRowHeight ? String(localized: "Automatic") : "\(Int($0)) pt"
                    }, id: "layout.rowHeight")
            }

            Button("Reset theme settings") {
                json = NativeLayoutMetrics.saving(.init(), for: skin, in: json)
                if skin == .apple {
                    appleAppearanceID = NativeAppleAppearance.system.rawValue
                    appleSpotifyPlayer = false
                }
            }
            .buttonStyle(.plain).foregroundStyle(palette.accent).frame(minHeight: 44)
            .accessibilityIdentifier("layout.reset")
            Text("Resets this interface only. Your palette, other interfaces and general settings stay as they were.")
                .font(.caption).foregroundStyle(palette.muted)
        }
    }

    private var tintPresets: some View {
        ForEach([("Lighter", 0.18), ("Default", 0.45), ("Tinted", 0.82)], id: \.0) { preset in
            let selected = abs(current.glassTint - preset.1) < 0.005
            Button {
                change { $0.glassTint = preset.1 }
            } label: {
                Text(preset.0).font(.subheadline.weight(.medium))
                    .frame(minHeight: 44)
                    .padding(.horizontal, 7)
                    .foregroundStyle(selected ? palette.onAccent : palette.text)
                    .background(selected ? palette.accent : palette.elevatedSurface, in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(selected ? [.isSelected] : [])
            .accessibilityIdentifier("layout.glassPreset." + preset.0.lowercased())
        }
    }

    private func backgroundChoice(_ title: String, music: Bool) -> some View {
        let selected = current.usesMusicBackdrop == music
        return Button {
            change { $0.backgroundFromMusic = music }
        } label: {
            HStack {
                Text(title).foregroundStyle(palette.text)
                Spacer(minLength: 12)
                Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(selected ? palette.accent : palette.muted)
                    .accessibilityHidden(true)
            }
            .frame(minHeight: 44).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? [.isSelected] : [])
        .accessibilityIdentifier(music ? "layout.background.music" : "layout.background.theme")
    }

    private func percentage(_ value: Double) -> String { "\(Int((value * 100).rounded()))%" }

    private func change(_ edit: (inout NativeLayoutMetrics) -> Void) {
        var value = current
        edit(&value)
        json = NativeLayoutMetrics.saving(value, for: skin, in: json)
    }

    private func tuning(_ title: String, value: Binding<Double>, range: ClosedRange<Double>,
                        step: Double, format: (Double) -> String, id: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            ViewThatFits(in: .horizontal) {
                HStack {
                    Text(title).foregroundStyle(palette.text).fixedSize(horizontal: true, vertical: false)
                    Spacer(minLength: 8)
                    Text(format(value.wrappedValue)).monospacedDigit().foregroundStyle(palette.muted)
                }
                VStack(alignment: .leading, spacing: 3) {
                    Text(title).foregroundStyle(palette.text).fixedSize(horizontal: false, vertical: true)
                    Text(format(value.wrappedValue)).monospacedDigit().foregroundStyle(palette.muted)
                }
            }
            Slider(value: value, in: range, step: step)
                .tint(palette.accent).accessibilityLabel(title).accessibilityValue(format(value.wrappedValue))
                .accessibilityIdentifier(id)
        }.padding(.vertical, 7)
    }
}

private struct AccentSettingsView: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.nativeSkin) private var skin
    @State private var accent: String
    let onUse: (String) -> Void
    init(accent: String, onUse: @escaping (String) -> Void) {
        _accent = State(initialValue: accent)
        self.onUse = onUse
    }
    var body: some View {
        NavigationStack {
            SettingsPage("Custom accent", showBack: false) {
                PalettePreview(palette: NativePalette.selected("custom", customAccent: accent))
                SettingsGroup("Accent color") {
                    PaletteInput(title: "Accent", hex: $accent)
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                    .sharedBackgroundVisibility(skin == .spotify ? .hidden : .automatic)
                ToolbarItem(placement: .confirmationAction) {
                    Button("Apply") {
                        onUse(normalizedPaletteHex(accent))
                        dismiss()
                    }
                    .disabled(!NativePalette.validHex(accent))
                    .accessibilityIdentifier("theme.applyAccent")
                }
                .sharedBackgroundVisibility(skin == .spotify ? .hidden : .automatic)
            }
        }
    }
}

private func normalizedPaletteHex(_ raw: String) -> String {
    "#" + (raw.hasPrefix("#") ? String(raw.dropFirst()) : raw).uppercased()
}

private struct PaletteRow: View {
    @Environment(\.nativePalette) private var current
    let palette: NativePalette
    let isSelected: Bool

    var body: some View {
        HStack(spacing: 8) {
            HStack(spacing: 0) {
                Color(hex: palette.bottomHex)
                Color(hex: palette.topHex)
                Color(hex: palette.accentHex)
            }
            .frame(width: 34, height: 23)
            .clipShape(RoundedRectangle(cornerRadius: 4))
            .overlay { RoundedRectangle(cornerRadius: 4).strokeBorder(current.muted.opacity(0.33)) }
            .accessibilityHidden(true)
            Text(palette.name).font(.subheadline.weight(isSelected ? .semibold : .regular))
                .foregroundStyle(current.text).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            if isSelected {
                Image(systemName: "checkmark").font(.caption.weight(.bold)).foregroundStyle(current.accent)
                    .accessibilityHidden(true)
            }
        }
        .padding(.vertical, 5)
        .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading).contentShape(Rectangle())
    }
}

private struct PalettePreview: View {
    let palette: NativePalette
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency
    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let p = palette.adapted(reduceTransparency: reduceTransparency, increaseContrast: contrast == .increased)
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 9))
            : AnyLayout(HStackLayout(spacing: 12))
        layout {
            Text("Aa").font(.largeTitle.weight(.semibold)).foregroundStyle(p.text)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                Text("Primary text").font(.headline).foregroundStyle(p.text)
                Text("Secondary text").font(.subheadline).foregroundStyle(p.muted)
            }
            if !typeSize.isAccessibilitySize { Spacer(minLength: 4) }
            Text("Accent").font(.caption.weight(.semibold)).foregroundStyle(p.onAccent)
                .padding(.horizontal, 10).padding(.vertical, 6).background(p.accent, in: Capsule())
        }
        .padding(.horizontal, 14).padding(.vertical, 15)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(p.playerBackground, in: RoundedRectangle(cornerRadius: 8))
        .overlay { RoundedRectangle(cornerRadius: 8).strokeBorder(p.muted.opacity(0.35)) }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Color sample: primary text, secondary text, and accent")
    }
}

private struct PaletteEditorView: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.nativePalette) private var current
    @Environment(\.nativeSkin) private var skin
    @State private var draft: NativePalette
    let isNew: Bool
    let onSave: (NativePalette) -> Void

    init(palette: NativePalette, isNew: Bool, onSave: @escaping (NativePalette) -> Void) {
        _draft = State(initialValue: palette)
        self.isNew = isNew
        self.onSave = onSave
    }

    var body: some View {
        NavigationStack {
            SettingsPage(isNew ? "New palette" : "Edit palette", showBack: false) {
                PalettePreview(palette: draft)
                SettingsGroup("Name") {
                    TextField("Palette name", text: $draft.name)
                        .submitLabel(.done).frame(minHeight: 48)
                        .accessibilityIdentifier("theme.name")
                }
                SettingsGroup("Colors") {
                    PaletteInput(title: "Background top", hex: $draft.topHex)
                    PaletteInput(title: "Background bottom", hex: $draft.bottomHex)
                    PaletteInput(title: "Accent", hex: $draft.accentHex)
                }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                    .sharedBackgroundVisibility(skin == .spotify ? .hidden : .automatic)
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        var result = draft
                        result.name = draft.name.trimmingCharacters(in: .whitespacesAndNewlines)
                        result.topHex = normalizedPaletteHex(draft.topHex)
                        result.bottomHex = normalizedPaletteHex(draft.bottomHex)
                        result.accentHex = normalizedPaletteHex(draft.accentHex)
                        onSave(result)
                        dismiss()
                    }
                    .disabled(!canSave)
                    .accessibilityIdentifier("theme.save")
                }
                .sharedBackgroundVisibility(skin == .spotify ? .hidden : .automatic)
            }
        }
    }
    private var canSave: Bool {
        !draft.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty &&
        NativePalette.validHex(draft.topHex) && NativePalette.validHex(draft.bottomHex) &&
        NativePalette.validHex(draft.accentHex)
    }
}

private struct PaletteInput: View {
    @Environment(\.nativePalette) private var p
    @Environment(\.dynamicTypeSize) private var typeSize
    let title: String
    @Binding var hex: String

    var body: some View {
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 1))
            : AnyLayout(HStackLayout(spacing: 8))
        layout {
            Text(title).foregroundStyle(p.text)
            if !typeSize.isAccessibilitySize { Spacer(minLength: 4) }
            HStack(spacing: 7) {
                TextField("#RRGGBB", text: $hex).font(.subheadline.monospaced())
                    .multilineTextAlignment(typeSize.isAccessibilitySize ? .leading : .trailing)
                    .textInputAutocapitalization(.characters).autocorrectionDisabled()
                    .submitLabel(.done)
                    .frame(minWidth: 80, idealWidth: typeSize.isAccessibilitySize ? 145 : 90, maxWidth: 185)
                    .accessibilityLabel("\(title) hex code")
                ColorPicker(title, selection: Binding(
                    get: { Color(hex: hex) }, set: { hex = $0.hexString }
                ), supportsOpacity: false)
                .labelsHidden().accessibilityLabel("Choose \(title.lowercased())").frame(minWidth: 44, minHeight: 44)
            }
        }
        .padding(.vertical, 3).frame(minHeight: 52)
    }
}
