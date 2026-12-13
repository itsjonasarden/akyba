import SwiftUI

/// A picture from the conversation, over the pane as a sheet: a swipe down puts it away. Pinch or
/// double-tap to look closer; share it from the corner.
struct PictureSheet: View {
    @Environment(\.theme) private var theme
    let picture: OpenedPicture
    @State private var zoom: CGFloat = 1
    @GestureState private var pinch: CGFloat = 1

    var body: some View {
        ZStack(alignment: .topTrailing) {
            if let image = UIImage(data: picture.data) {
                ScrollView([.horizontal, .vertical], showsIndicators: false) {
                    Image(uiImage: image)
                        .resizable()
                        .scaledToFit()
                        .frame(width: UIScreen.main.bounds.width * zoom * pinch)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                .defaultScrollAnchor(.center)
                .gesture(MagnifyGesture().updating($pinch) { value, state, _ in state = value.magnification }
                    .onEnded { value in zoom = min(max(zoom * value.magnification, 1), 6) })
                .onTapGesture(count: 2) { withAnimation(.snappy) { zoom = zoom > 1 ? 1 : 2.5 } }
                .accessibilityLabel(Text(picture.name))
            }
            ShareLink(item: picture.file, preview: SharePreview(picture.name)) {
                AkybaIcon(name: "external-link", size: IconSize.control)
                    .foregroundStyle(theme.palette.ink.color)
                    .frame(width: Size.target, height: Size.target)
            }
            .accessibilityLabel(Text("Share"))
            .padding(Spacing.between)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(theme.palette.ground.color)
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(0)
        .presentationBackground(theme.palette.ground.color)
    }
}

/// A picture to show, and the file it was written to, to share.
struct OpenedPicture: Identifiable {
    let data: Data
    let name: String
    let file: URL
    var id: URL { file }
}
