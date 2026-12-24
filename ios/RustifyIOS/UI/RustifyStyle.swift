import SwiftUI
import AVFoundation
import ImageIO
import UIKit

// Drawn from Rustify's ui_kit.rs and skin.rs. Neither theme needs a custom font.
struct RustifyStyle {
    let glass: Bool
    var accent: Color { glass ? Color(red: 0.753, green: 0.678, blue: 1) : Color(red: 0.118, green: 0.843, blue: 0.376) }
    var panel: Color { glass ? Color(red: 0.17, green: 0.15, blue: 0.24) : Color(white: 0.12) }
    var corner: CGFloat { glass ? 20 : 8 }
    var backdrop: LinearGradient {
        LinearGradient(colors: glass
            ? [Color(red: 0.22, green: 0.17, blue: 0.34), Color(red: 0.09, green: 0.08, blue: 0.15), Color(red: 0.035, green: 0.035, blue: 0.067)]
            : [Color(white: 0.08), .black], startPoint: .topLeading, endPoint: .bottomTrailing)
    }
}

extension View {
    func rustifyPanel(_ style: RustifyStyle, interactive: Bool = false) -> some View {
        modifier(RustifyMaterial(style: style, interactive: interactive))
    }
}

private struct RustifyMaterial: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var opaque
    let style: RustifyStyle
    let interactive: Bool

    @ViewBuilder func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: style.corner, style: .continuous)
        if !style.glass || opaque {
            content.background(style.panel, in: shape)
        } else {
            // Native glass on an iOS 26 SDK. An older compiler must not resolve these symbols.
            #if compiler(>=6.2)
            if #available(iOS 26.0, *) {
                content.glassEffect(interactive ? .regular.interactive() : .regular, in: shape)
            } else {
                content.background(.thinMaterial, in: shape)
            }
            #else
            content.background(.thinMaterial, in: shape)
            #endif
        }
    }
}

/// Group neighboring floating controls, not the artwork or scrolling text.
struct RustifyGlassGroup<Content: View>: View {
    @Environment(\.accessibilityReduceTransparency) private var opaque
    let style: RustifyStyle
    let spacing: CGFloat
    @ViewBuilder var content: () -> Content

    @ViewBuilder var body: some View {
        #if compiler(>=6.2)
        if #available(iOS 26.0, *), style.glass && !opaque {
            GlassEffectContainer(spacing: spacing) { content() }
        } else {
            content()
        }
        #else
        content()
        #endif
    }
}

private actor LocalArtwork {
    static let shared = LocalArtwork()
    private let cache = NSCache<NSString, UIImage>()
    init() { cache.totalCostLimit = 24 * 1024 * 1024; cache.countLimit = 90 }

    func read(_ url: URL, pixels: Int) async -> UIImage? {
        guard url.isFileURL, !Task.isCancelled else { return nil }
        let key = "\(url.path)#\(pixels)" as NSString
        if let hit = cache.object(forKey: key) { return hit }
        let asset = AVURLAsset(url: url)
        guard let tags = try? await asset.load(.commonMetadata),
              let cover = AVMetadataItem.metadataItems(from: tags, filteredByIdentifier: .commonIdentifierArtwork).first,
              !Task.isCancelled, let bytes = try? await cover.load(.dataValue),
              bytes.count <= 12 * 1024 * 1024, !Task.isCancelled,
              let source = CGImageSourceCreateWithData(bytes as CFData, nil) else { return nil }
        let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true,
                                       kCGImageSourceThumbnailMaxPixelSize: pixels,
                                       kCGImageSourceCreateThumbnailWithTransform: true,
                                       kCGImageSourceShouldCacheImmediately: true]
        guard let cg = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary), !Task.isCancelled else { return nil }
        let image = UIImage(cgImage: cg)
        cache.setObject(image, forKey: key, cost: cg.bytesPerRow * cg.height)
        return image
    }
}

struct TrackArtwork: View {
    let track: LocalTrack
    let style: RustifyStyle
    var large = false
    @State private var image: UIImage?
    var body: some View {
        GeometryReader { geo in
            ZStack {
                LinearGradient(colors: [style.accent.opacity(0.61), style.panel], startPoint: .topLeading, endPoint: .bottomTrailing)
                if let image {
                    Image(uiImage: image).resizable().scaledToFill()
                } else {
                    Image(systemName: "opticaldisc").font(.system(size: max(16, min(geo.size.width, geo.size.height) * 0.42), weight: .thin))
                        .foregroundColor(.white.opacity(0.75))
                }
            }.frame(width: geo.size.width, height: geo.size.height).clipped()
        }
        .clipShape(RoundedRectangle(cornerRadius: large ? style.corner : 6, style: .continuous))
        .accessibilityHidden(true)
        .task(id: track.fileURL) {
            image = nil
            let result = await LocalArtwork.shared.read(track.fileURL, pixels: large ? 800 : 128)
            if !Task.isCancelled { image = result }
        }
    }
}
