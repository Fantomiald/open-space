//! Try claude.ai pages in the system web view, or run the loopback self-test.

fn main() {
    #[cfg(all(target_os = "macos", debug_assertions))]
    if let Err(error) = snowkite_rune::desktop::claude_pages::proof_main() {
        eprintln!("claude pages: {error}");
        std::process::exit(1);
    }
    #[cfg(not(all(target_os = "macos", debug_assertions)))]
    {
        eprintln!("claude pages: this proof needs macOS and a debug build");
        std::process::exit(2);
    }
}
