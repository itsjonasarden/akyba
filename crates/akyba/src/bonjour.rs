//! Bonjour: while phones can reach this Mac on the tailnet, it says so on the local network, so
//! the phone's Add a Mac lists it without typing. It only advertises: the phone still connects
//! through the tailnet, at the tailnet name in the TXT record, and nothing new listens.

use mdns_sd::{IfKind, IfPredicate, ServiceDaemon, ServiceInfo};

/// The service type phones browse for.
const SERVICE: &str = "_akyba._tcp.local.";

/// This Mac, advertised; stops when dropped.
pub struct Advert {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Advert {
    /// Advertises `_akyba._tcp` as `mac` (the Mac's name), on `port`, with `host=` the tailnet
    /// name phones connect to.
    pub fn start(mac: &str, host: &str, port: u16) -> Result<Self, String> {
        let failed = |error: mdns_sd::Error| format!("Bonjour: {error}");
        let daemon = ServiceDaemon::new().map_err(failed)?;
        // The local network only: not loopback, and not a tunnel. The Mac's own Tailscale or VPN may
        // be an employer's, and phones find Akyba's tailnet by its name anyway.
        daemon.disable_interface(vec![IfKind::LoopbackV4, IfKind::LoopbackV6]).map_err(failed)?;
        daemon
            .disable_interface(IfKind::Predicate(IfPredicate::new(|interface| {
                interface.name.starts_with("utun") || akyba_core::phone::is_tailscale(interface.ip())
            })))
            .map_err(failed)?;
        let label = host.split('.').next().unwrap_or("akyba");
        let info = ServiceInfo::new(SERVICE, mac, &format!("{label}.local."), "", port, &[("host", host)][..])
            .map_err(failed)?
            .enable_addr_auto();
        let fullname = info.get_fullname().to_owned();
        daemon.register(info).map_err(failed)?;
        Ok(Self { daemon, fullname })
    }
}

impl Advert {
    /// Says goodbye now, waiting until it's said: for quitting, when a thread would be too late.
    pub fn goodbye(mut self) {
        say_goodbye(&self.daemon, &std::mem::take(&mut self.fullname));
    }
}

impl Drop for Advert {
    fn drop(&mut self) {
        // Stopping without a goodbye would leave the Mac listed on phones for minutes. Saying it
        // waits on the network, so not on the main thread.
        let (daemon, fullname) = (self.daemon.clone(), std::mem::take(&mut self.fullname));
        if !fullname.is_empty() {
            std::thread::spawn(move || say_goodbye(&daemon, &fullname));
        }
    }
}

/// A Mac found on the local network: its name, and where its Akyba is on the tailnet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub host: String,
    pub port: u16,
}

/// Looks for other Macs' Akyba on the local network, as the phone's Add a Mac does, and hands
/// each one found or gone to `seen` (`None` when one leaves, by name). Runs until the daemon
/// returned is dropped.
pub fn browse(seen: impl Fn(String, Option<Found>) + Send + 'static) -> Result<ServiceDaemon, String> {
    let failed = |error: mdns_sd::Error| format!("Bonjour: {error}");
    let daemon = ServiceDaemon::new().map_err(failed)?;
    daemon.disable_interface(vec![IfKind::LoopbackV4, IfKind::LoopbackV6]).map_err(failed)?;
    daemon
        .disable_interface(IfKind::Predicate(IfPredicate::new(|interface| {
            interface.name.starts_with("utun") || akyba_core::phone::is_tailscale(interface.ip())
        })))
        .map_err(failed)?;
    let events = daemon.browse(SERVICE).map_err(failed)?;
    std::thread::Builder::new()
        .name("akyba-bonjour".into())
        .spawn(move || {
            while let Ok(event) = events.recv() {
                match event {
                    mdns_sd::ServiceEvent::ServiceResolved(info) => {
                        let name = instance_name(info.get_fullname());
                        // The tailnet name it gave; the address Bonjour found is never used.
                        let Some(host) = info.get_property_val_str("host").filter(|host| !host.is_empty()) else {
                            continue;
                        };
                        let found = Found { name: name.clone(), host: host.to_owned(), port: info.get_port() };
                        seen(name, Some(found));
                    }
                    mdns_sd::ServiceEvent::ServiceRemoved(_, fullname) => seen(instance_name(&fullname), None),
                    _ => {}
                }
            }
        })
        .map_err(|error| format!("Bonjour: {error}"))?;
    Ok(daemon)
}

/// The instance's own name, from its full one (`Studio._akyba._tcp.local.` → `Studio`).
fn instance_name(fullname: &str) -> String {
    fullname.strip_suffix(&format!(".{SERVICE}")).unwrap_or(fullname).replace("\\ ", " ")
}

/// Unregisters (phones drop the Mac from their list at once), waits a second at most for it to
/// go out, then stops the responder.
fn say_goodbye(daemon: &ServiceDaemon, fullname: &str) {
    if let Ok(said) = daemon.unregister(fullname) {
        let _ = said.recv_timeout(std::time::Duration::from_secs(1));
    }
    let _ = daemon.shutdown();
}
