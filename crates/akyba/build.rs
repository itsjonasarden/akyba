//! Builds akyba-sim, Akyba's hands on an iOS simulator (`helpers/akyba-sim.m`), with the app: an
//! Objective-C program, since it reaches Xcode's simulator frameworks through the Objective-C
//! runtime. The app finds it in this build's output folder when it runs from source, and beside
//! itself in Akyba.app (`scripts/bundle.sh` puts it there). A Mac without Xcode's command line
//! tools builds Akyba without it; then the simulator tools say they need Xcode.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=helpers/akyba-sim.m");
    println!("cargo:rerun-if-changed=../../scripts/akyba-sim.sh");
    let Some(out) = std::env::var_os("OUT_DIR") else { return };
    let helper = Path::new(&out).join("akyba-sim");
    let built =
        Command::new("sh").arg("../../scripts/akyba-sim.sh").arg(&helper).status().is_ok_and(|status| status.success());
    if built {
        println!("cargo:rustc-env=AKYBA_SIM_BUILT={}", helper.display());
    } else {
        println!("cargo:warning=akyba-sim wasn't built (no Xcode command line tools): simulator tools need it");
    }
}
