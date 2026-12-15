import SwiftUI
import UIKit

/// A picture from the conversation, over the whole pane. Pinch, or double-tap, to look closer, and
/// drag it around once it's bigger; at its own size, swipe it down (or up) to put it away. Share it
/// from the corner.
struct PictureSheet: View {
    @Environment(\.theme) private var theme
    @Environment(\.dismiss) private var dismiss
    let picture: OpenedPicture
    /// Whether the picture is bigger than the screen: then a drag moves it instead of closing it.
    @State private var zoomed = false
    /// How far the picture has been dragged towards closing.
    @State private var drag: CGFloat = 0

    /// How far a swipe has to go to close the picture.
    private static let closeDistance: CGFloat = 120

    var body: some View {
        ZStack(alignment: .topTrailing) {
            theme.palette.ground.color
                .opacity(1 - min(abs(drag) / (Self.closeDistance * 3), 0.6))
                .ignoresSafeArea()
            if let image = UIImage(data: picture.data) {
                ZoomableImage(image: image, zoomed: $zoomed)
                    .offset(y: drag)
                    .ignoresSafeArea()
                    .simultaneousGesture(closing)
                    .accessibilityLabel(Text(picture.name))
            }
            HStack(spacing: 0) {
                ShareLink(item: picture.file, preview: SharePreview(picture.name)) {
                    AkybaIcon(name: "external-link", size: IconSize.control)
                        .foregroundStyle(theme.palette.ink.color)
                        .frame(width: Size.target, height: Size.target)
                }
                .accessibilityLabel(Text("Share"))
                Button { dismiss() } label: {
                    AkybaIcon(name: "x", size: IconSize.control)
                        .foregroundStyle(theme.palette.ink.color)
                        .frame(width: Size.target, height: Size.target)
                }
                .accessibilityLabel(Text("Close"))
            }
            // On their own surface: a picture behind them can be any colour.
            .background(theme.palette.surface.color, ignoresSafeAreaEdges: [])
            .overlay(Rectangle().strokeBorder(Color.tone(Line.control), lineWidth: 1).allowsHitTesting(false))
            .padding(.horizontal, Spacing.edge)
            .padding(.top, Spacing.between)
            .opacity(drag == 0 ? 1 : 0)
        }
        .presentationBackground(.clear)
    }

    /// A vertical swipe at the picture's own size: it follows the finger, and goes past
    /// closeDistance (or is flicked) to close.
    private var closing: some Gesture {
        DragGesture(minimumDistance: 12)
            .onChanged { value in
                guard !zoomed, abs(value.translation.height) > abs(value.translation.width) else { return }
                drag = value.translation.height
            }
            .onEnded { value in
                guard !zoomed else { return }
                if abs(value.translation.height) > Self.closeDistance || abs(value.predictedEndTranslation.height) > Self.closeDistance * 2.5 {
                    dismiss()
                } else {
                    withAnimation(.snappy) { drag = 0 }
                }
            }
    }
}

/// UIKit's scroll view does the pinch, the double-tap and the panning a photo needs, as the
/// Photos app does; SwiftUI's gestures fight the scroll view for them.
private struct ZoomableImage: UIViewRepresentable {
    let image: UIImage
    @Binding var zoomed: Bool

    func makeUIView(context: Context) -> UIScrollView {
        let scroll = FittingScrollView()
        scroll.laidOut = { [weak coordinator = context.coordinator] in coordinator?.layout($0) }
        scroll.delegate = context.coordinator
        scroll.minimumZoomScale = 1
        scroll.maximumZoomScale = 6
        scroll.showsVerticalScrollIndicator = false
        scroll.showsHorizontalScrollIndicator = false
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.backgroundColor = .clear
        scroll.bouncesZoom = true
        let view = UIImageView(image: image)
        view.contentMode = .scaleAspectFit
        view.isUserInteractionEnabled = true
        scroll.addSubview(view)
        context.coordinator.imageView = view
        let doubleTap = UITapGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.doubleTapped(_:)))
        doubleTap.numberOfTapsRequired = 2
        scroll.addGestureRecognizer(doubleTap)
        return scroll
    }

    func updateUIView(_ scroll: UIScrollView, context: Context) {
        context.coordinator.zoomed = $zoomed
    }

    func makeCoordinator() -> Coordinator { Coordinator(zoomed: $zoomed) }

    @MainActor final class Coordinator: NSObject, UIScrollViewDelegate {
        var zoomed: Binding<Bool>
        weak var imageView: UIImageView?
        private var laidOutFor: CGSize = .zero

        init(zoomed: Binding<Bool>) { self.zoomed = zoomed }

        /// Fits the picture to the screen at zoom 1, once per screen size.
        func layout(_ scroll: UIScrollView) {
            guard let imageView, let image = imageView.image, scroll.bounds.size != .zero, scroll.bounds.size != laidOutFor else { return }
            laidOutFor = scroll.bounds.size
            scroll.zoomScale = 1
            let scale = min(scroll.bounds.width / image.size.width, scroll.bounds.height / image.size.height)
            imageView.frame = CGRect(origin: .zero, size: CGSize(width: image.size.width * scale, height: image.size.height * scale))
            scroll.contentSize = imageView.frame.size
            center(scroll)
        }

        func viewForZooming(in scrollView: UIScrollView) -> UIView? { imageView }

        func scrollViewDidZoom(_ scrollView: UIScrollView) {
            center(scrollView)
            let now = scrollView.zoomScale > 1.01
            if zoomed.wrappedValue != now { zoomed.wrappedValue = now }
        }

        /// Keeps a picture smaller than the screen in its middle.
        private func center(_ scroll: UIScrollView) {
            guard let imageView else { return }
            let x = max((scroll.bounds.width - imageView.frame.width) / 2, 0)
            let y = max((scroll.bounds.height - imageView.frame.height) / 2, 0)
            scroll.contentInset = UIEdgeInsets(top: y, left: x, bottom: y, right: x)
        }

        @objc func doubleTapped(_ tap: UITapGestureRecognizer) {
            guard let scroll = tap.view as? UIScrollView, let imageView else { return }
            if scroll.zoomScale > 1.01 {
                scroll.setZoomScale(1, animated: true)
            } else {
                let point = tap.location(in: imageView)
                let size = CGSize(width: scroll.bounds.width / 2.5, height: scroll.bounds.height / 2.5)
                scroll.zoom(to: CGRect(x: point.x - size.width / 2, y: point.y - size.height / 2, width: size.width, height: size.height), animated: true)
            }
        }
    }
}

/// Says when it has a size: SwiftUI's own update comes before it has one, and a picture fitted then
/// opened at its full size, cut off.
private final class FittingScrollView: UIScrollView {
    var laidOut: ((UIScrollView) -> Void)?

    override func layoutSubviews() {
        super.layoutSubviews()
        laidOut?(self)
    }
}

/// A picture to show, and the file it was written to, to share.
struct OpenedPicture: Identifiable {
    let data: Data
    let name: String
    let file: URL
    var id: URL { file }
}
