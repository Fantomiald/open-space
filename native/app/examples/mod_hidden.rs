//! The mod's page for real, in a window that is never shown (macOS): a web view needs a window, and `headless.sh` has
//! none. It drives itself, writes what it saw and quits:
//!
//!   SNOWKITE_PAIR='<the pair link>' SNOWKITE_MOD_PROOF=<folder> cargo run --example mod_hidden

fn main() -> Result<(), String> {
    #[cfg(all(target_os = "macos", debug_assertions))]
    {
        use rune::WindowOptions;
        use snowkite_core::net::link::{self, Link};
        use snowkite_rune::{Snowkite, app};

        let folder = std::env::var_os("SNOWKITE_MOD_PROOF").ok_or("SNOWKITE_MOD_PROOF=<folder> says where to write")?;
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        // nothing may stay running
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(90));
            eprintln!("proof: not done after 90 s");
            std::process::exit(3);
        });
        let link = Link::pair()?;
        let (outbox, news) = link::start(link.clone());
        app(Snowkite::new(outbox, news, Some(link), None)).window_options(WindowOptions::default().visible(false)).accessory().args(Vec::<String>::new()).run();
        Ok(())
    }
    #[cfg(not(all(target_os = "macos", debug_assertions)))]
    Err("macOS, debug build".to_owned())
}
