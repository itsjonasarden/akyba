//! Links libtailscale (target/libtailscale/<arch>, from scripts/libtailscale.sh) when the
//! "embedded" feature is on.

fn main() {
    println!("cargo:rerun-if-env-changed=LIBTAILSCALE_DIR");
    if std::env::var_os("CARGO_FEATURE_EMBEDDED").is_none() {
        return;
    }
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").expect("cargo sets the target architecture");
    let arch = if arch == "aarch64" { "arm64" } else { "x86_64" };
    let manifest =
        std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets the manifest folder"));
    let dir = std::env::var_os("LIBTAILSCALE_DIR")
        .map_or_else(|| manifest.join("../../target/libtailscale").join(arch), std::path::PathBuf::from);
    assert!(
        dir.join("libtailscale.a").is_file(),
        "no libtailscale in {}: run sh scripts/libtailscale.sh {arch}",
        dir.display()
    );
    // Akyba's addition keeps the library's log on this Mac; one built before it would send it.
    assert!(
        std::fs::read_to_string(dir.join("libtailscale.h")).is_ok_and(|header| header.contains("AkybaKeepLogsHere")),
        "the libtailscale in {} is an old one: run sh scripts/libtailscale.sh {arch}",
        dir.display()
    );
    println!("cargo:rerun-if-changed={}", dir.join("libtailscale.a").display());
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static=tailscale");
    for framework in ["CoreFoundation", "Security", "IOKit", "SystemConfiguration"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    println!("cargo:rustc-link-lib=resolv");
}
