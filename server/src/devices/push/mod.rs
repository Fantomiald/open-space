//! Notifications sent to the phones.

pub mod apns;
pub mod glance;
pub mod glance_sender;
pub mod http2;
pub mod https;
pub mod notifier;
pub mod sender;
pub mod web;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio_rustls::{
    TlsConnector,
    rustls::{
        ClientConfig, RootCertStore,
        pki_types::{CertificateDer, pem::PemObject},
    },
};

use crate::base::environment::Environment;

/// A connection, TLS or not.
pub trait Stream: AsyncRead + AsyncWrite + Unpin {}
impl<T: AsyncRead + AsyncWrite + Unpin> Stream for T {}
pub type Pipe = Box<dyn Stream>;

/// TLS as Node opens it, speaking `protocols` (to the push services, and to a linked machine): Mozilla's roots, and the
/// extra authorities the environment names to Node.
pub(crate) fn tls(environment: &Environment, protocols: &[&[u8]]) -> TlsConnector {
    let mut roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    if let Some(file) = environment.get("NODE_EXTRA_CA_CERTS").filter(|file| !file.is_empty()) {
        // as Node does: a file that cannot be read is said and left aside
        match CertificateDer::pem_file_iter(file) {
            Ok(certificates) => {
                roots.add_parsable_certificates(certificates.flatten());
            }
            Err(error) => eprintln!("Ignoring the extra certificates of {file}: {error}"),
        }
    }
    // ring, the one provider rustls is built with here, which it calls deprecated for having no post-quantum exchange
    #[allow(deprecated)]
    let mut config = ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
    config.alpn_protocols = protocols.iter().map(|protocol| protocol.to_vec()).collect();
    TlsConnector::from(Arc::new(config))
}
