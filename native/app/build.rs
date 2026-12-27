//! Windows gives the first thread of a program 1 MiB of stack, macOS and Linux 8: the window is drawn on it.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // the system built for, not the one this runs on
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
        println!("cargo::rustc-link-arg=/STACK:8388608");
    }
}
