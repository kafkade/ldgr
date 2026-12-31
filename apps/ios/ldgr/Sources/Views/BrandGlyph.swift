import SwiftUI

/// The ldgr glyph: the ember dot and the equals, cut from paper (brand files,
/// `brand/assets/app-icon/layers/`). The layers are bundled flat, as vectors
/// (`BrandGlyphDot`, `BrandGlyphEquals`), and lit here the way the brand's
/// light icon lights them: a top-to-bottom gradient with a lighter top edge, a
/// contact shadow and a soft drop shadow. It always shows the light tile's
/// colours, for the navy ground it sits on.
struct BrandGlyph: View {
    /// The union of the two layers on the brand's 1024-unit grid.
    private static let bounds = CGRect(x: 183, y: 390, width: 659, height: 243)

    var body: some View {
        GeometryReader { geometry in
            let unit = geometry.size.width / Self.bounds.width
            ZStack(alignment: .topLeading) {
                PaperSheet(
                    image: "BrandGlyphEquals",
                    shape: CGRect(x: 446.1, y: 390.6, width: 395.2, height: 242.0),
                    top: Self.color(0xFFFDF5), bottom: Self.color(0xEDE7D6),
                    edge: Self.color(0xFFFEFC), drop: 17, blur: 14.8, unit: unit
                )
                PaperSheet(
                    image: "BrandGlyphDot",
                    shape: CGRect(x: 183.4, y: 407.2, width: 211.6, height: 212.3),
                    top: Self.color(0xD65F54), bottom: Self.color(0xB44238),
                    edge: Self.color(0xE69D96), drop: 13, blur: 11.8, unit: unit
                )
            }
            .frame(width: 1024 * unit, height: 1024 * unit, alignment: .topLeading)
            .offset(x: -Self.bounds.minX * unit, y: -Self.bounds.minY * unit)
        }
        .aspectRatio(Self.bounds.width / Self.bounds.height, contentMode: .fit)
        .accessibilityHidden(true)
    }

    // The brand's own values, not interface colours: they follow the icon.
    private static func color(_ hex: UInt32) -> Color {
        Color(.sRGB,
              red: Double((hex >> 16) & 0xFF) / 255,
              green: Double((hex >> 8) & 0xFF) / 255,
              blue: Double(hex & 0xFF) / 255)
    }
}

/// One cut-paper layer on the 1024-unit canvas, lit from above.
private struct PaperSheet: View {
    let image: String
    /// The layer's bounds, which its gradient spans.
    let shape: CGRect
    let top: Color
    let bottom: Color
    /// The lit top edge, left showing above the gradient.
    let edge: Color
    /// The soft shadow's drop and blur, in brand units.
    let drop: CGFloat
    let blur: CGFloat
    let unit: CGFloat

    private static let shadow = Color(.sRGB, red: 5 / 255, green: 13 / 255, blue: 22 / 255)

    private var layer: some View {
        Image(image)
            .renderingMode(.template)
            .resizable()
            .frame(width: 1024 * unit, height: 1024 * unit)
    }

    var body: some View {
        ZStack {
            layer.foregroundStyle(Self.shadow).opacity(0.5)
                .offset(y: drop * unit).blur(radius: blur * unit)
            layer.foregroundStyle(Self.shadow).opacity(0.32)
                .offset(y: 4 * unit).blur(radius: 2 * unit)
            layer.foregroundStyle(edge)
            // The gradient fill sits 4 units lower, clipped to the layer.
            Rectangle()
                .fill(LinearGradient(colors: [top, bottom], startPoint: .top, endPoint: .bottom))
                .frame(width: shape.width * unit, height: shape.height * unit)
                .position(x: shape.midX * unit, y: (shape.midY + 4) * unit)
                .frame(width: 1024 * unit, height: 1024 * unit)
                .mask { layer.offset(y: 4 * unit) }
                .mask { layer }
        }
        .frame(width: 1024 * unit, height: 1024 * unit)
    }
}
