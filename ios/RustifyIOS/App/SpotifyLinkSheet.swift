import Foundation
import SwiftUI

/// Strict, user-initiated handoff only. No fetch, preview, OAuth, embed, shortened URL,
/// undocumented Spotify endpoint or playback decoder. Never forward a supplied host/query.
enum SpotifyHandoff {
    private static let types: Set<String> = ["track", "album", "playlist", "artist", "episode", "show"]

    static func canonicalURL(for input: String) -> URL? {
        let s = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !s.isEmpty, s.utf8.count <= 2048 else { return nil }
        var parts: [String]
        if s.lowercased().hasPrefix("spotify:") {
            let fields = s.split(separator: ":", omittingEmptySubsequences: false).map(String.init)
            guard fields.count == 3 else { return nil }
            parts = Array(fields.suffix(2))
        } else {
            guard let c = URLComponents(string: s), c.scheme?.lowercased() == "https",
                  c.host?.lowercased() == "open.spotify.com", c.user == nil, c.password == nil,
                  c.port == nil || c.port == 443 else { return nil }
            parts = c.percentEncodedPath.split(separator: "/").map(String.init)
            if parts.count == 3, parts[0].hasPrefix("intl-"), parts[0].utf8.count <= 12 {
                parts.removeFirst()
            }
        }
        guard parts.count == 2, types.contains(parts[0]), parts[1].utf8.count == 22,
              parts[1].utf8.allSatisfy({ (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0) })
        else { return nil }
        return URL(string: "https://open.spotify.com/\(parts[0])/\(parts[1])")
    }
}

struct SpotifyLinkSheet: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var input = ""
    @State private var failed = false
    private var destination: URL? { SpotifyHandoff.canonicalURL(for: input) }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(L("Open the official Spotify app or website. Playback stays in Spotify."))
                }
                Section {
                    TextField(L("Link"), text: $input)
                        .textInputAutocapitalization(.never)
                        .disableAutocorrection(true)
                        .keyboardType(.URL)
                        .accessibilityIdentifier("spotify.input")
                } header: {
                    Text(L("Spotify link"))
                } footer: {
                    Text(L("Paste a link to a track, album, playlist, artist or episode."))
                }
                if let destination {
                    Section {
                        Text(verbatim: destination.absoluteString).font(.footnote)
                            .foregroundStyle(.secondary).textSelection(.enabled)
                        Button {
                            openURL(destination) { accepted in
                                if !accepted { failed = true }
                            }
                        } label: {
                            Label(L("Open in Spotify"), systemImage: "arrow.up.right.square")
                        }
                        .accessibilityIdentifier("spotify.open")
                    } header: {
                        Text(L("Destination"))
                    }
                } else if !input.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    Text(L("Invalid Spotify link")).foregroundStyle(.secondary)
                }
            }
            .navigationTitle(L("Open in Spotify")).navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(L("Close")) { dismiss() } }
            }
            .alert(L("Rustify"), isPresented: $failed) {
                Button(L("OK"), role: .cancel) {}
            } message: { Text(L("Could not open Spotify. Try again later.")) }
        }
    }
}
