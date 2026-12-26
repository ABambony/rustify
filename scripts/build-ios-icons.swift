import Foundation
import CoreGraphics
import ImageIO
import UniformTypeIdentifiers

// Convert the repository's existing Rustify artwork to opaque sRGB iOS icon
// assets. The system applies the platform corner mask; no logo is redrawn.
// See ios/ICON-ASSETS.md for attribution and reproducibility instructions.
let script = URL(fileURLWithPath: CommandLine.arguments[0]).standardizedFileURL
let root = script.deletingLastPathComponent().deletingLastPathComponent()
let args = Array(CommandLine.arguments.dropFirst())
guard args.isEmpty || (args.count == 2 && args[0] == "--output-catalog") else {
    throw NSError(domain: "Usage: xcrun swift scripts/build-ios-icons.swift [--output-catalog PATH]", code: 1)
}
let catalog = args.isEmpty
    ? root.appendingPathComponent("ios/Rustify/Assets.xcassets")
    : URL(fileURLWithPath: args[1]).standardizedFileURL
guard FileManager.default.fileExists(atPath: root.appendingPathComponent("assets/rustify_logo.png").path) else {
    throw NSError(domain: "Run the checked-in icon generator with xcrun swift (source artwork missing)", code: 2)
}
let choices: [(String, String, String, (CGFloat, CGFloat, CGFloat))] = [
    ("Glass", "AppIcon", "assets/rustify_logo.png", (0.48, 0.30, 0.81)),
    ("Dark", "AppIconDark", "assets/icons/dark.png", (0.14, 0.14, 0.15)),
    ("Graphite", "AppIconGraphite", "assets/icons/graphite.png", (0.30, 0.30, 0.30)),
    ("Silver", "AppIconSilver", "assets/icons/silver.png", (0.64, 0.64, 0.64)),
    ("Midnight", "AppIconMidnight", "assets/icons/midnight.png", (0.13, 0.10, 0.18)),
    ("Classic", "AppIconClassic", "assets/icons/classic.png", (0.36, 0.20, 0.68))
]
func sourceData(_ path: String) throws -> Data {
    try Data(contentsOf: root.appendingPathComponent(path))
}
func write(_ img: CGImage, side: Int, rgb: (CGFloat, CGFloat, CGFloat), url: URL) throws {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    guard let ctx = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8,
                              bytesPerRow: side * 4, space: space,
                              bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { throw NSError(domain: "icon context", code: 1) }
    ctx.setFillColor(red: rgb.0, green: rgb.1, blue: rgb.2, alpha: 1)
    let bounds = CGRect(x: 0, y: 0, width: side, height: side)
    ctx.fill(bounds)
    ctx.interpolationQuality = .high
    ctx.draw(img, in: bounds)
    guard let converted = ctx.makeImage(),
          let out = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
        throw NSError(domain: "icon output", code: 2)
    }
    CGImageDestinationAddImage(out, converted, nil)
    guard CGImageDestinationFinalize(out) else { throw NSError(domain: "icon PNG", code: 3) }
}
func metadata(_ file: URL, images: [[String: String]]) throws {
    let value: [String: Any] = ["images": images, "info": ["author":"xcode", "version":1]]
    try JSONSerialization.data(withJSONObject: value, options: [.prettyPrinted,.sortedKeys]).write(to: file, options: .atomic)
}
for (name, set, source, rgb) in choices {
    let data = try sourceData(source)
    guard let src = CGImageSourceCreateWithData(data as CFData, nil), let image = CGImageSourceCreateImageAtIndex(src, 0, nil) else {
        throw NSError(domain: "invalid upstream icon", code: 4)
    }
    let dir = catalog.appendingPathComponent(set + ".appiconset")
    let preview = catalog.appendingPathComponent("IconPreview" + name + ".imageset")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    try FileManager.default.createDirectory(at: preview, withIntermediateDirectories: true)
    try write(image, side: 1024, rgb: rgb, url: dir.appendingPathComponent("AppIcon.png"))
    try metadata(dir.appendingPathComponent("Contents.json"), images: [["filename":"AppIcon.png","idiom":"universal","platform":"ios","size":"1024x1024"]])
    try write(image, side: 256, rgb: rgb, url: preview.appendingPathComponent("Preview.png"))
    try metadata(preview.appendingPathComponent("Contents.json"), images: [["filename":"Preview.png","idiom":"universal"]])
    print(name, image.width, image.height)
}
