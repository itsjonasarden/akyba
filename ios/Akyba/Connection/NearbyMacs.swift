import Foundation
import Network
import Observation

/// A Mac on this network that says where it is on the tailnet.
nonisolated struct NearbyMac: Equatable, Hashable, Identifiable, Sendable {
    let name: String
    /// Its name on the tailnet, which the phone connects to.
    let host: String
    var id: String { host }
}

/// Finds Macs on this Wi-Fi that run Akyba with phones on: each announces itself (Bonjour,
/// `_akyba._tcp`) with its tailnet name, so the phone still connects through Tailscale.
@MainActor @Observable
final class NearbyMacs {
    private(set) var macs: [NearbyMac] = []
    @ObservationIgnored private var browser: NWBrowser?

    func start() {
        guard browser == nil else { return }
        let browser = NWBrowser(for: .bonjourWithTXTRecord(type: "_akyba._tcp", domain: nil), using: .tcp)
        browser.browseResultsChangedHandler = { @Sendable [weak self] results, _ in
            let found = NearbyMacs.read(results)
            Task { @MainActor in self?.macs = found }
        }
        browser.start(queue: .main)
        self.browser = browser
    }

    func stop() {
        browser?.cancel()
        browser = nil
    }

    /// Each result with a tailnet name, by name.
    nonisolated static func read(_ results: Set<NWBrowser.Result>) -> [NearbyMac] {
        results.compactMap { result -> NearbyMac? in
            guard case .service(let name, _, _, _) = result.endpoint,
                  case .bonjour(let record) = result.metadata,
                  let host = record["host"], !host.isEmpty else { return nil }
            return NearbyMac(name: name, host: host)
        }
        .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }
}
