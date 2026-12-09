import SwiftUI

/// The ldgr glyph: the ember dot and the equals sign, drawn from the brand's
/// 1024-unit geometry (`brand/build.py`) so it stays crisp at any size. The
/// bars take `barColor` (paper on navy); the dot is always the bright Ember,
/// which only ever appears on navy (The Ember Text Rule).
struct BrandGlyph: View {
    var barColor: Color = Color("LedgerPaper")

    // The glyph's bounds on the brand grid: dot centre (312, 512) radius 104;
    // bars from x 468 to 816, y 400–496 and 528–624.
    private static let bounds = CGRect(x: 208, y: 400, width: 608, height: 224)

    var body: some View {
        Canvas { context, size in
            let scale = min(size.width / Self.bounds.width, size.height / Self.bounds.height)
            let origin = CGPoint(
                x: (size.width - Self.bounds.width * scale) / 2 - Self.bounds.minX * scale,
                y: (size.height - Self.bounds.height * scale) / 2 - Self.bounds.minY * scale
            )
            func rect(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> CGRect {
                CGRect(x: origin.x + x * scale, y: origin.y + y * scale, width: w * scale, height: h * scale)
            }
            context.fill(Path(ellipseIn: rect(208, 408, 208, 208)), with: .color(Color("Ember")))
            for y in [400.0, 528.0] {
                context.fill(Path(roundedRect: rect(468, y, 348, 96), cornerRadius: 48 * scale), with: .color(barColor))
            }
        }
        .aspectRatio(Self.bounds.width / Self.bounds.height, contentMode: .fit)
        .accessibilityHidden(true)
    }
}
