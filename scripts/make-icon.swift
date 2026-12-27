// Draws assets/icon.png (1024×1024) for pi-dev-sandbox using the official Pi logo
// (earendil-works/pi: 4×4 pixel mark, coral/blue/yellow on a dark tile).
// Usage: swift scripts/make-icon.swift [out.png]
import AppKit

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

func color(_ hex: UInt32) -> CGColor {
    CGColor(
        red: CGFloat((hex >> 16) & 0xff) / 255,
        green: CGFloat((hex >> 8) & 0xff) / 255,
        blue: CGFloat(hex & 0xff) / 255,
        alpha: 1
    )
}

// Dark rounded square tile (same background as Pi's official app icon).
let inset: CGFloat = 64
let rect = CGRect(x: inset, y: inset, width: 1024 - inset * 2, height: 1024 - inset * 2)
cg.addPath(CGPath(roundedRect: rect, cornerWidth: 208, cornerHeight: 208, transform: nil))
cg.clip()
cg.setFillColor(color(0x151413))
cg.fill(rect)

// Official Pi pixel mark from apps/roam-mac/App/AppIcon.icon/Assets/pi-logo.svg
// (and apps/roam/src/web/public/icons/favicon.svg), centered on half the canvas.
let cell: CGFloat = 128
let originX: CGFloat = (CGFloat(size) - cell * 4) / 2
let originY: CGFloat = (CGFloat(size) - cell * 4) / 2

func cellRect(_ col: Int, _ rowFromTop: Int, _ width: Int, _ height: Int) -> CGRect {
    CGRect(
        x: originX + CGFloat(col) * cell,
        y: originY + CGFloat(4 - rowFromTop - height) * cell,
        width: CGFloat(width) * cell,
        height: CGFloat(height) * cell
    )
}

let coral = color(0xE48A7A)
let blue = color(0x4F8EB3)
let yellow = color(0xEAB65D)

// Coral: top bar (3 cells) + cell below its right end.
cg.setFillColor(coral)
cg.fill(cellRect(0, 0, 3, 1))
cg.fill(cellRect(2, 1, 1, 1))
// Blue: left column (3 cells) + bar to the right in the middle row.
cg.setFillColor(blue)
cg.fill(cellRect(0, 1, 1, 3))
cg.fill(cellRect(1, 2, 1, 1))
// Yellow: right column below the coral.
cg.setFillColor(yellow)
cg.fill(cellRect(3, 2, 1, 2))

cg.restoreGState()

guard let png = rep.representation(using: .png, properties: [:]) else {
    fatalError("cannot encode PNG")
}
try png.write(to: URL(fileURLWithPath: outPath))
print("wrote \(outPath) (\(png.count) bytes)")
