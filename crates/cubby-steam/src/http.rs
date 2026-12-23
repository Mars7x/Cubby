//! HTTPS and TLS, as the rest of Cubby has them: rustls with ring and the
//! Mozilla roots (decision 0002), ureq for requests (decision 0009).

use crate::Error;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Cubby, as it names itself to Steam's web servers.
const USER_AGENT: &str = concat!("Cubby/", env!("CARGO_PKG_VERSION"));

/// The one agent, with a 30-second timeout on each request. It keeps
/// enough connections open for a download's parallel fetches to each reuse
/// one, rather than connecting (and shaking hands) again per chunk.
pub(crate) fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .max_idle_connections(64)
            .max_idle_connections_per_host(16)
            .user_agent(USER_AGENT)
            .build()
            .into()
    })
}

pub(crate) fn error(err: ureq::Error) -> Error {
    match err {
        ureq::Error::StatusCode(code) => Error::Refused {
            result: 0,
            message: format!("Steam's web server answered {code}"),
        },
        err => Error::Network(err.to_string()),
    }
}

/// TLS for the CM's WebSocket.
pub(crate) fn tls() -> Arc<rustls::ClientConfig> {
    static TLS: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    TLS.get_or_init(|| {
        let roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        Arc::new(
            rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .expect("ring supports the default TLS versions")
            .with_root_certificates(roots)
            .with_no_client_auth(),
        )
    })
    .clone()
}
