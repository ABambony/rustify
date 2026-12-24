import SwiftUI
import MediaPlayer
import AVKit

@MainActor
struct CompactPlayer: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dynamicTypeSize) private var type
    let track: LocalTrack
    let style: RustifyStyle
    let onExpand: () -> Void
    let onQueue: () -> Void

    var body: some View {
        VStack(spacing: 3) {
            if type.isAccessibilitySize {
                VStack(alignment: .leading, spacing: 0) {
                    expandButton
                    HStack { controls; Spacer() }
                }
            } else {
                HStack(spacing: 0) { expandButton; controls }
            }
            ProgressView(value: fraction)
                .progressViewStyle(.linear).tint(style.accent)
                .frame(height: 2).clipped().accessibilityHidden(true)
        }
        .padding(.horizontal, 9).padding(.top, 6).padding(.bottom, 7)
        .rustifyPanel(style)
    }

    private var fraction: Double {
        guard model.duration.isFinite, model.duration > 0 else { return 0 }
        return safeTime(model.position, duration: model.duration) / model.duration
    }

    private var expandButton: some View {
        Button(action: onExpand) {
            HStack(spacing: 10) {
                TrackArtwork(track: track, style: style).frame(width: 43, height: 43)
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: track.title).font(.subheadline.weight(.semibold))
                        .lineLimit(type.isAccessibilitySize ? 2 : 1)
                    Text(verbatim: track.artist).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer(minLength: 2)
            }
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: "\(track.title), \(track.artist)"))
        .accessibilityHint(Text(L("Open full player")))
        .accessibilityIdentifier("player.compact")
    }

    private var controls: some View {
        Group {
            RustifySymbolButton(symbol: model.isPlaying ? "pause.fill" : "play.fill",
                                label: L(model.isPlaying ? "Pause" : "Play"),
                                identifier: "player.playPause", action: model.togglePlayback)
            RustifySymbolButton(symbol: "forward.end.fill", label: L("Next track"),
                                identifier: "player.next", action: model.next)
            RustifySymbolButton(symbol: "list.bullet", label: L("Open queue"),
                                tint: style.accent, identifier: "player.openQueue", action: onQueue)
        }
    }
}

@MainActor
struct PlayerSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var type
    @ObservedObject var lyrics: LocalLyricsSession
    let style: RustifyStyle

    var body: some View {
        NavigationStack {
            GeometryReader { geo in
                ScrollView {
                    if let track = model.currentTrack {
                        if geo.size.width > geo.size.height && geo.size.width >= 600 && !type.isAccessibilitySize {
                            HStack(alignment: .center, spacing: 24) {
                                cover(track).frame(maxWidth: min(geo.size.width * 0.36, 310))
                                controls(track).frame(maxWidth: 500)
                            }
                            .padding(.horizontal, 24).padding(.vertical, 10)
                            .frame(maxWidth: .infinity)
                        } else {
                            VStack(alignment: .leading, spacing: 22) {
                                cover(track)
                                controls(track)
                            }
                            .padding(.horizontal, 24).padding(.vertical, 12)
                            .frame(maxWidth: 500)
                            .frame(maxWidth: .infinity)
                        }
                    } else {
                        Text(L("Nothing is playing")).foregroundStyle(.secondary).padding(.top, 64)
                            .frame(maxWidth: .infinity)
                    }
                }
                .background(style.backdrop.ignoresSafeArea())
            }
            .navigationTitle(L("Now playing"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .navigationBarLeading) {
                    Button { dismiss() } label: { Image(systemName: "chevron.down") }
                        .accessibilityLabel(Text(L("Close player")))
                        .accessibilityIdentifier("player.close")
                }
                ToolbarItem(placement: .navigationBarTrailing) {
                    NavigationLink {
                        QueueContent(style: style)
                    } label: {
                        Image(systemName: "list.bullet")
                    }
                    .accessibilityLabel(Text(L("Open queue")))
                    .accessibilityIdentifier("player.fullQueue")
                }
            }
        }
        .onAppear { lyrics.select(trackID: model.currentTrack?.id) }
        .onChange(of: model.currentTrack?.id) { lyrics.select(trackID: $0) }
        .presentationDragIndicator(.visible)
    }

    private func cover(_ track: LocalTrack) -> some View {
        TrackArtwork(track: track, style: style, large: true)
            .aspectRatio(1, contentMode: .fit)
            .shadow(color: .black.opacity(0.22), radius: 16, y: 8)
    }

    private func controls(_ track: LocalTrack) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: track.title)
                    .font(.title.bold()).fixedSize(horizontal: false, vertical: true)
                    .accessibilityAddTraits(.isHeader)
                Text(verbatim: track.artist).font(.title3).foregroundStyle(.secondary)
            }
            TrackScrubber().id(track.id)
            transport
            outputs
            LoopBar(style: style)
            NavigationLink {
                LocalLyricsScreen(session: lyrics, style: style)
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: "text.quote")
                    Text(L("Lyrics")).font(.headline)
                    Spacer()
                    Image(systemName: "chevron.right").font(.caption.bold()).accessibilityHidden(true)
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .tint(style.accent)
            .accessibilityIdentifier("player.lyrics")
        }
    }

    private var transport: some View {
        HStack(spacing: 0) {
            RustifySymbolButton(symbol: "shuffle", label: L("Shuffle upcoming tracks"),
                                tint: .secondary, identifier: "player.shuffle", action: model.shuffleUpcoming)
                .disabled(model.queue.count < 2)
            Spacer(minLength: 0)
            RustifySymbolButton(symbol: "backward.end.fill", label: L("Previous track"),
                                identifier: "player.previous", action: model.previous)
            Spacer(minLength: 0)
            RustifySymbolButton(symbol: model.isPlaying ? "pause.fill" : "play.fill",
                                label: L(model.isPlaying ? "Pause" : "Play"), tint: style.accent,
                                filled: true, identifier: "player.fullPlayPause", action: model.togglePlayback)
            Spacer(minLength: 0)
            RustifySymbolButton(symbol: "forward.end.fill", label: L("Next track"),
                                identifier: "player.fullNext", action: model.next)
            Spacer(minLength: 0)
            RustifySymbolButton(symbol: model.repeatMode == .one ? "repeat.1" : "repeat",
                                label: L("Repeat"), tint: model.repeatMode == .off ? .secondary : style.accent,
                                identifier: "player.repeat", action: model.cycleRepeat)
                .accessibilityValue(Text(repeatDescription))
        }.padding(.vertical, 2)
    }

    private var repeatDescription: String {
        switch model.repeatMode {
        case .off: return L("Off")
        case .one: return L("One track")
        case .all: return L("All tracks")
        }
    }

    private var outputs: some View {
        HStack(spacing: 12) {
            Image(systemName: "speaker.fill").foregroundStyle(.secondary).accessibilityHidden(true)
            SystemVolume(tint: UIColor(style.accent))
                .frame(maxWidth: .infinity).frame(height: 27)
            SystemOutputPicker(tint: UIColor(style.accent))
                .frame(width: 44, height: 44)
        }
    }
}

@MainActor
private struct TrackScrubber: View {
    @EnvironmentObject private var model: AppModel
    @State private var draft: Double?

    var body: some View {
        let knownDuration = model.duration.isFinite && model.duration > 0 ? model.duration : 0
        let t = safeTime(draft ?? model.position, duration: knownDuration)
        VStack(spacing: 0) {
            Slider(value: Binding(get: { t }, set: { draft = safeTime($0, duration: knownDuration) }),
                   in: 0...max(knownDuration, 0.001), onEditingChanged: { editing in
                if editing {
                    if draft == nil { draft = t }
                } else if let pending = draft {
                    draft = nil
                    model.seek(to: safeTime(pending, duration: knownDuration))
                }
            })
            .disabled(knownDuration <= 0)
            .accessibilityLabel(Text(L("Playback position")))
            .accessibilityValue(Text(verbatim: "\(listeningTime(t)) / \(listeningTime(knownDuration))"))
            .accessibilityAdjustableAction { direction in
                guard knownDuration > 0 else { return }
                switch direction {
                case .increment: model.seek(to: min(knownDuration, t + 5))
                case .decrement: model.seek(to: max(0, t - 5))
                @unknown default: break
                }
            }
            .accessibilityIdentifier("player.seek")
            HStack {
                Text(verbatim: listeningTime(t))
                Spacer()
                Text(verbatim: knownDuration > 0 ? "−" + listeningTime(knownDuration - t) : "–:––")
            }.font(.caption.monospacedDigit()).foregroundStyle(.secondary).accessibilityHidden(true)
        }
    }
}

@MainActor
private struct LoopBar: View {
    @EnvironmentObject private var model: AppModel
    let style: RustifyStyle

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack {
                Text(L("A/B LOOP")).font(.caption.weight(.semibold)).tracking(1.4).foregroundStyle(.secondary)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                if model.loopA != nil {
                    Button(L("Clear loop")) { model.clearLoop() }
                        .font(.subheadline).frame(minHeight: 44)
                        .accessibilityIdentifier("player.loopClear")
                }
            }
            RustifyGlassGroup(style: style, spacing: 6) {
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 10) { loopButtons }
                    VStack(alignment: .leading, spacing: 10) { loopButtons }
                }
            }
        }
    }

    @ViewBuilder private var loopButtons: some View {
        marker("A", seconds: model.loopA, title: L("Set loop start"), action: model.markA)
            .disabled(model.duration <= 0 || !model.duration.isFinite)
        marker("B", seconds: model.loopB, title: L("Set loop end"), action: model.markB)
            .disabled(model.loopA == nil)
    }

    private func marker(_ point: String, seconds: Double?, title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Text(verbatim: point).font(.callout.bold()).foregroundStyle(style.accent)
                Text(verbatim: seconds.map(listeningTime) ?? "–:––").font(.callout.monospacedDigit())
            }
            .padding(.horizontal, 14).frame(minHeight: 44)
            .rustifyPanel(style, interactive: true)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: title))
        .accessibilityValue(Text(verbatim: seconds.map(listeningTime) ?? L("Not set")))
        .accessibilityIdentifier("player.loop\(point)")
    }
}

/// The system owns output volume and route availability, including Bluetooth/AirPlay.
/// Never write the device volume or substitute a UI-only slider.
private struct SystemVolume: UIViewRepresentable {
    let tint: UIColor
    func makeUIView(context: Context) -> MPVolumeView {
        let view = MPVolumeView(frame: .zero)
        view.showsRouteButton = false
        view.tintColor = tint
        return view
    }
    func updateUIView(_ uiView: MPVolumeView, context: Context) { uiView.tintColor = tint }
}

private struct SystemOutputPicker: UIViewRepresentable {
    let tint: UIColor
    func makeUIView(context: Context) -> AVRoutePickerView {
        let picker = AVRoutePickerView(frame: .zero)
        picker.prioritizesVideoDevices = false
        picker.tintColor = .secondaryLabel
        picker.activeTintColor = tint
        return picker
    }
    func updateUIView(_ uiView: AVRoutePickerView, context: Context) { uiView.activeTintColor = tint }
}
