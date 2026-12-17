// Akyba's addition to libtailscale, built into it by scripts/libtailscale.sh. Not part of Tailscale.
package main

import "C"

import (
	"io"
	"log"

	"tailscale.com/envknob"
)

// AkybaKeepLogsHere is called once, before the first node. libtailscale's C interface has no way to
// say either of these, and a variable set in the running app doesn't reach Go, which copied the
// environment as the app was loaded.
//
//   - Nothing sends Tailscale this node's log: the part that would isn't built in (ts_omit_logtail).
//     This tells Tailscale so, and a network that takes only devices that do then turns it away.
//   - What it tells a person goes to Go's own logger, which is the app's error output, the link that
//     signs a device in included. Akyba shows what matters of it on its Devices page.
//
//export AkybaKeepLogsHere
func AkybaKeepLogsHere() {
	envknob.SetNoLogsNoSupport()
	log.SetOutput(io.Discard)
}
