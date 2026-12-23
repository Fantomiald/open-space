//! The mod's page for real, in a window that is never shown (macOS): a web view needs a window, and `headless.sh` has
//! none. It drives itself, writes what it saw and quits:
//!
//!   ATRIUM_PAIR='<the pair link>' ATRIUM_MOD_PROOF=<folder> cargo run --example mod_hidden

fn main() -> Result<(), String> {
    #[cfg(all(target_os = "macos", debug_assertions))]
    {
        use atrium_core::net::link::{self, Link};
        use atrium_rune::{Atrium, app};
        use rune::WindowOptions;

        let folder = std::env::var_os("ATRIUM_MOD_PROOF").ok_or("ATRIUM_MOD_PROOF=<folder> says where to write")?;
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        // nothing may stay running
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(90));
            eprintln!("proof: not done after 90 s");
            std::process::exit(3);
        });
        let link = Link::pair()?;
        let (outbox, news) = link::start(link.clone());
        app(Atrium::new(outbox, news, Some(link), None)).window_options(WindowOptions::default().visible(false)).accessory().args(Vec::<String>::new()).run();
        Ok(())
    }
    #[cfg(not(all(target_os = "macos", debug_assertions)))]
    Err("macOS, debug build".to_owned())
}
