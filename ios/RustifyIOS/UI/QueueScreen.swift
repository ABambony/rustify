import SwiftUI

@MainActor
struct QueueSheet: View {
    @Environment(\.dismiss) private var dismiss
    let style: RustifyStyle

    var body: some View {
        NavigationStack {
            QueueContent(style: style)
                .toolbar {
                    ToolbarItem(placement: .navigationBarLeading) {
                        Button { dismiss() } label: { Image(systemName: "chevron.down") }
                            .accessibilityLabel(Text(L("Close queue")))
                    }
                }
        }.presentationDragIndicator(.visible)
    }
}

@MainActor
struct QueueContent: View {
    @EnvironmentObject private var model: AppModel
    let style: RustifyStyle

    var body: some View {
        List {
            if let track = model.currentTrack {
                Section(header: Text(L("Now playing"))) {
                    HStack(spacing: 12) {
                        TrackArtwork(track: track, style: style).frame(width: 45, height: 45)
                        rowText(track)
                        Spacer()
                        Image(systemName: model.isPlaying ? "waveform" : "pause.fill")
                            .foregroundStyle(style.accent).accessibilityHidden(true)
                    }
                    .accessibilityElement(children: .combine)
                    .listRowBackground(Color.clear)
                }
            }
            Section(header: Text(L("Up next"))) {
                if model.queue.isEmpty {
                    Text(L("Nothing queued. Use a track’s menu to add it here."))
                        .font(.subheadline).foregroundStyle(.secondary)
                        .listRowBackground(Color.clear)
                        .accessibilityIdentifier("queue.empty")
                } else {
                    // A recording can be queued twice; address occurrences by queue position.
                    ForEach(Array(model.queue.enumerated()), id: \.offset) { index, track in
                        Button {
                            model.playQueued(at: index)
                        } label: {
                            HStack(spacing: 12) {
                                Text(verbatim: String(index + 1)).font(.caption.monospacedDigit())
                                    .foregroundStyle(.secondary).frame(minWidth: 18, alignment: .trailing)
                                TrackArtwork(track: track, style: style).frame(width: 42, height: 42)
                                rowText(track)
                                Spacer(minLength: 0)
                            }
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(Text(verbatim: "\(index + 1). \(track.title), \(track.artist)"))
                        .accessibilityHint(Text(L("Play from this point in the queue")))
                        .accessibilityIdentifier("queue.play.\(index)")
                        .listRowBackground(Color.clear)
                    }
                    .onDelete { model.removeQueued(at: $0) }
                    .onMove { model.moveQueued(from: $0, to: $1) }
                }
            }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .background(style.backdrop.ignoresSafeArea())
        .navigationTitle(L("Queue"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .navigationBarTrailing) {
                if !model.queue.isEmpty { EditButton().accessibilityIdentifier("queue.edit") }
            }
        }
    }

    private func rowText(_ track: LocalTrack) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(verbatim: track.title).font(.body.weight(.semibold)).lineLimit(2)
            Text(verbatim: track.artist).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
        }
    }
}
