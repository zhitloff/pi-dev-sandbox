// Draws assets/icon.png (1024×1024) for pi-dev-sandbox: gradient rounded square, white π,
// and a dark terminal prompt badge. Usage: swift scripts/make-icon.swift [out.png]
import AppKit
import CoreText

let outPath = CommandLine.arguments.dropFirst().first ?? "assets/icon.png"
let size = 1024
guard let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size, bitsPerSample: 8,
    samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
    bytesPerRow: 0, bitsPerPixel: 0
), let ctx = NSGraphicsContext(bitmapImageRep: rep) else {
    fatalError("cannot create bitmap context")
}
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = ctx
let cg = ctx.cgContext

// Background: inset rounded square with the app's blue→violet accent gradient.
let inset: CGFloat = 64
let rect = CGRect(x: inset, y: inset, width: 1024 - inset * 2, height: 1024 - inset * 2)
cg.addPath(CGPath(roundedRect: rect, cornerWidth: 208, cornerHeight: 208, transform: nil))
cg.clip()
let colors = [
    NSColor(calibratedRed: 0.50, green: 0.61, blue: 1.0, alpha: 1).cgColor,
    NSColor(calibratedRed: 0.60, green: 0.48, blue: 1.0, alpha: 1).cgColor,
] as CFArray
if let gradient = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors, locations: [0, 1]) {
    cg.drawLinearGradient(
        gradient, start: CGPoint(x: inset, y: 1024 - inset), end: CGPoint(x: 1024 - inset, y: inset), options: []
    )
}
// Soft highlight in the top-left corner.
cg.setFillColor(NSColor(calibratedWhite: 1, alpha: 0.10).cgColor)
cg.fillEllipse(in: CGRect(x: -260, y: 560, width: 980, height: 980))
cg.restoreGState()

func drawCentered(_ text: String, font: NSFont, color: NSColor, centerY: CGFloat) {
    // CoreText draws straight into the bitmap's CGContext (NSAttributedString.draw does not
    // scale fonts correctly in a bitmap context created this way).
    let attrs: [NSAttributedString.Key: Any] = [
        NSAttributedString.Key(kCTFontAttributeName as String): font as CTFont,
        NSAttributedString.Key(kCTForegroundColorAttributeName as String): color.cgColor,
    ]
    let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: attrs))
    let bounds = CTLineGetBoundsWithOptions(line, [.useGlyphPathBounds])
    cg.saveGState()
    cg.textPosition = CGPoint(
        x: (CGFloat(size) - bounds.width) / 2 - bounds.minX,
        y: centerY - bounds.midY
    )
    CTLineDraw(line, cg)
    cg.restoreGState()
}

// Big π.
let piFont = NSFont.systemFont(ofSize: 590, weight: .bold)
drawCentered("π", font: piFont, color: .white, centerY: 610)

// Terminal prompt badge.
let badge = CGRect(x: 292, y: 128, width: 440, height: 150)
cg.setFillColor(NSColor(calibratedRed: 0.07, green: 0.09, blue: 0.16, alpha: 0.34).cgColor)
cg.addPath(CGPath(roundedRect: badge, cornerWidth: 52, cornerHeight: 52, transform: nil))
cg.fillPath()
let promptFont = NSFont.monospacedSystemFont(ofSize: 92, weight: .bold)
drawCentered(">_", font: promptFont, color: NSColor(calibratedWhite: 1, alpha: 0.96), centerY: badge.midY + 2)

NSGraphicsContext.restoreGraphicsState()

guard let png = rep.representation(using: .png, properties: [:]) else {
    fatalError("cannot encode PNG")
}
try png.write(to: URL(fileURLWithPath: outPath))
print("wrote \(outPath) (\(png.count) bytes)")
