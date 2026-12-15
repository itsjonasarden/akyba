import SwiftUI
import WebKit

/// A page a pane's server shows, from the Mac through the tailnet: the agent's dev server,
/// opened from a link in the conversation. Back, reload and the address, in Akyba's header.
struct PageView: View {
    @Environment(\.theme) private var theme
    @State private var page = PageModel()
    let url: URL

    var body: some View {
        VStack(spacing: 0) {
            Header(closes: true, title: page.title.isEmpty ? (url.host ?? "") + (url.port.map { ":\($0)" } ?? "") : page.title, titleMenu: nil) {
                IconButton(icon: "arrow-left", label: String(localized: "Back")) { page.view?.goBack() }
                    .disabled(!page.canGoBack)
                IconButton(icon: "refresh-cw", label: String(localized: "Reload"), action: reload)
            }
            WebPage(url: url, page: page)
                .ignoresSafeArea(edges: .bottom)
                .overlay {
                    switch page.state {
                    case .open:
                        EmptyView()
                    case .opening:
                        Text("Opening the page…")
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .background(theme.palette.ground.color.ignoresSafeArea())
                    case .failed:
                        Message(icon: "monitor", tint: theme.palette.inkFaint.color, title: String(localized: "Can't open this page"), words: String(localized: "Check that its server still runs on your Mac.")) {
                            Button(String(localized: "Try again"), action: reload).buttonStyle(.akyba)
                        }
                        .background(theme.palette.ground.color.ignoresSafeArea())
                    }
                }
        }
        .background(theme.palette.ground.color)
    }

    /// Loads the page again; one that never came has nothing to reload, so it's asked for anew.
    private func reload() {
        guard let view = page.view else { return }
        if page.state == .open {
            view.reload()
        } else {
            page.opening()
            view.load(URLRequest(url: view.url.flatMap { $0.scheme == "about" ? nil : $0 } ?? url))
        }
    }
}

@MainActor @Observable
final class PageModel {
    var title = ""
    var canGoBack = false
    /// Until something of the page came, there's only white to show.
    private(set) var state = State.opening
    @ObservationIgnored weak var view: WKWebView?
    @ObservationIgnored private var patience: Task<Void, Never>?

    enum State {
        case opening, open, failed
    }

    /// Waits for the page, though not for ever: a server can take the connection and never answer.
    /// Long enough for a dev server that builds the page when it's first asked for.
    func opening() {
        state = .opening
        patience?.cancel()
        patience = Task { [weak self] in
            try? await Task.sleep(for: .seconds(45))
            guard !Task.isCancelled, let self, state == .opening else { return }
            view?.stopLoading()
            state = .failed
        }
    }

    func came() {
        patience?.cancel()
        state = .open
    }

    func failed() {
        patience?.cancel()
        state = .failed
    }
}

private struct WebPage: UIViewRepresentable {
    let url: URL
    let page: PageModel

    func makeUIView(context: Context) -> WKWebView {
        let view = WKWebView()
        view.navigationDelegate = context.coordinator
        view.allowsBackForwardNavigationGestures = true
        page.view = view
        context.coordinator.follow(view)
        page.opening()
        view.load(URLRequest(url: url))
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(page: page) }

    final class Coordinator: NSObject, WKNavigationDelegate {
        let page: PageModel
        /// The title can come after the page has, and change while it's open.
        private var title: NSKeyValueObservation?
        init(page: PageModel) { self.page = page }

        func follow(_ view: WKWebView) {
            title = view.observe(\.title) { [page] view, _ in
                MainActor.assumeIsolated { page.title = view.title ?? "" }
            }
        }

        func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
            // An address iOS won't open comes as an empty page, with no error.
            if page.state == .opening, webView.url?.scheme == "about" { page.failed() } else { page.came() }
        }

        /// iOS took the page's process away, which leaves it white.
        func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { page.failed() }

        func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error) {
            // Going elsewhere before it came isn't a failure.
            if (error as NSError).code != NSURLErrorCancelled { page.failed() }
        }

        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            page.title = webView.title ?? ""
            page.canGoBack = webView.canGoBack
        }
    }
}
