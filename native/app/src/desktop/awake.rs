//! The computer kept from sleeping while a session works (`host` of the server, `desktop/main.ts` of the Electron app).
//! Part "Main: what the app answers the server" fills it.

/// Holds the system awake, or lets it go; nothing where the system has no way to.
#[derive(Debug, Default)]
pub struct Awake;

impl Awake {
    pub fn hold(&mut self, awake: bool) {
        let _ = awake;
    }
}
