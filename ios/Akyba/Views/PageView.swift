import SwiftUI
import WebKit

/// A page a pane's server shows, from the Mac through the tailnet: the agent's dev server,
/// opened from a link in the conversation. Back, reload and the address, in Akyba's header.
struct PageView: View {
    @Environment(\.theme) private var theme
    @Environment(\.dismiss) private var dismiss
    @State private var page = PageModel()
    let url: URL

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: Spacing.chip) {
                IconButton(icon: "x", label: String(localized: "Close")) { dismiss() }
                Text(page.title.isEmpty ? (url.host ?? "") + (url.port.map { ":\($0)" } ?? "") : page.title)
                    .textStyle(.name)
                    .foregroundStyle(theme.palette.ink.color)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                IconButton(icon: "arrow-left", label: String(localized: "Back")) { page.view?.goBack() }
                    .disabled(!page.canGoBack)
                IconButton(icon: "refresh-cw", label: String(localized: "Reload")) { page.view?.reload() }
            }
            .padding(.horizontal, Spacing.header)
            .frame(minHeight: Size.header)
            WebPage(url: url, page: page)
                .ignoresSafeArea(edges: .bottom)
        }
        .background(theme.palette.ground.color)
    }
}

@MainActor @Observable
final class PageModel {
    var title = ""
    var canGoBack = false
    @ObservationIgnored weak var view: WKWebView?
}

private struct WebPage: UIViewRepresentable {
    let url: URL
    let page: PageModel

    func makeUIView(context: Context) -> WKWebView {
        let view = WKWebView()
        view.navigationDelegate = context.coordinator
        view.allowsBackForwardNavigationGestures = true
        page.view = view
        view.load(URLRequest(url: url))
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(page: page) }

    final class Coordinator: NSObject, WKNavigationDelegate {
        let page: PageModel
        init(page: PageModel) { self.page = page }

        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            page.title = webView.title ?? ""
            page.canGoBack = webView.canGoBack
        }
    }
}
