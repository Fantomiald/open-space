use std::fmt;
use std::io::{ErrorKind, Read, Result, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64URL;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use shared::accounts::proof::{LONGEST_PROOF_ANSWER, client_of_answer, proof_message, proof_of_answer, proof_request};
use ureq::config::Config;
use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, ShutdownHandle, Transport};
use ureq::{Agent, Error};

use super::link::{Link, Proof};

fn keyed(secret: &str, nonce: &str, client: SocketAddr, server: SocketAddr) -> Hmac<Sha256> {
    Hmac::new_from_slice(secret.as_bytes()).expect("a key of any size").chain_update(proof_message(nonce, client, server))
}

pub(super) fn proves(stream: &mut TcpStream, secret: &str, proof: Proof, within: Duration) -> Result<bool> {
    if matches!(proof, Proof::None) {
        return Ok(true);
    }
    let until = Instant::now() + within;
    let (client, server) = (stream.local_addr()?, stream.peer_addr()?);
    let mut drawn = [0; 32];
    getrandom::fill(&mut drawn).map_err(std::io::Error::other)?;
    let nonce = BASE64URL.encode(drawn);
    stream.write_all(proof_request(&nonce, server.port()).as_bytes())?;
    let (mut answer, mut chunk) = (Vec::new(), [0; 1024]);
    while !answer.windows(4).any(|end| end == b"\r\n\r\n") && answer.len() < LONGEST_PROOF_ANSWER {
        if Instant::now() > until {
            return Err(ErrorKind::TimedOut.into());
        }
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        answer.extend_from_slice(&chunk[..read]);
    }
    let answer = String::from_utf8_lossy(&answer);
    let seen = match proof {
        // held by nobody here, the connection goes straight to WSL: its port did not change
        Proof::Relayed(holder) => client_of_answer(&answer).filter(|seen| holder(server, client).unwrap_or(*seen == client)),
        _ => Some(client),
    };
    let Some(client) = seen else { return Ok(false) };
    let given = proof_of_answer(&answer).and_then(|proof| BASE64URL.decode(proof).ok());
    Ok(given.is_some_and(|given| keyed(secret, &nonce, client, server).verify_slice(&given).is_ok()))
}

impl Link {
    pub fn agent(&self, config: Config) -> Agent {
        Agent::with_parts(config, Dialer(self.clone()), DefaultResolver::default())
    }
}

struct Dialer(Link);

impl fmt::Debug for Dialer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Dialer")
    }
}

impl Connector for Dialer {
    type Out = Wire;

    fn connect(&self, details: &ConnectionDetails, _: Option<()>) -> std::result::Result<Option<Wire>, Error> {
        let stream = Arc::new(Socket(self.0.dial().map_err(|_| Error::ConnectionFailed)?));
        let handle: Weak<dyn ShutdownHandle> = Arc::downgrade(&stream) as _;
        (details.register_shutdown)(handle)?;
        Ok(Some(Wire { stream, buffers: LazyBuffers::new(details.config.input_buffer_size(), details.config.output_buffer_size()) }))
    }
}

struct Socket(TcpStream);

impl ShutdownHandle for Socket {
    fn shutdown(&self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}

struct Wire {
    stream: Arc<Socket>,
    buffers: LazyBuffers,
}

impl fmt::Debug for Wire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Wire")
    }
}

fn limited(set: Result<()>) -> Result<()> {
    match set {
        Err(error) if cfg!(target_vendor = "apple") && error.kind() == ErrorKind::InvalidInput => Ok(()),
        set => set,
    }
}

fn said(error: std::io::Error, timeout: &NextTimeout) -> Error {
    match error.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => Error::Timeout(timeout.reason),
        _ => Error::Io(error),
    }
}

impl Transport for Wire {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> std::result::Result<(), Error> {
        let timeout = timeout.for_write();
        let mut stream = &self.stream.0;
        limited(stream.set_write_timeout(timeout.not_zero().map(|left| *left)))?;
        stream.write_all(&self.buffers.output()[..amount]).map_err(|error| said(error, &timeout))
    }

    fn await_input(&mut self, timeout: NextTimeout) -> std::result::Result<bool, Error> {
        let timeout = timeout.for_read();
        let mut stream = &self.stream.0;
        limited(stream.set_read_timeout(timeout.not_zero().map(|left| *left)))?;
        let read = loop {
            match stream.read(self.buffers.input_append_buf()) {
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                read => break read.map_err(|error| said(error, &timeout))?,
            }
        };
        self.buffers.input_appended(read);
        Ok(read > 0)
    }

    fn is_open(&mut self) -> bool {
        let stream = &self.stream.0;
        let quiet = stream.set_nonblocking(true).is_ok() && matches!(stream.peek(&mut [0]), Err(error) if error.kind() == ErrorKind::WouldBlock);
        stream.set_nonblocking(false).is_ok() && quiet
    }
}

#[cfg(test)]
mod tests;
