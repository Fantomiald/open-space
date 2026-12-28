//! The libraries of the speech engine are looked for beside the program: sherpa-onnx's own build script asks that for
//! itself alone.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let beside = match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => "@loader_path",
        Ok("linux") => "$ORIGIN",
        // Windows looks beside the program by itself
        _ => return,
    };
    println!("cargo::rustc-link-arg-bins=-Wl,-rpath,{beside}");
}
