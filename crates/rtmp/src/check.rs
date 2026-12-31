//! An explicit, keyless check of an operator-selected RTMP endpoint.
//! No application name enters the task and there is no RTMP client session.
use crate::{PeerType, Socket, handshake};
use orange_credentials::rtmps::{TrustAnchor, connector};
use std::{
    io::ErrorKind,
    time::{Duration, Instant},
};
use tokio::{io::AsyncWriteExt, time::timeout};
use url::Url;

#[cfg(test)]
mod tests;

#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    authority: Url,
    anchor: Option<TrustAnchor>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Connection,
    Tls,
    Rtmp,
}

/// Only bounded durations and categories cross the UI boundary. OS error
/// text, certificate data and bytes from the remote peer stay out of it.
#[derive(Debug, Default, Clone, Copy)]
pub struct Report {
    pub connect_ms: Option<u64>,
    pub network: Option<orange_program::viewing::NetworkPath>,
    pub tls_ms: Option<u64>,
    pub rtmp_ms: Option<u64>,
    pub failed: Option<Step>,
    pub timed_out: bool,
    pub total_ms: u64,
}

fn elapsed(from: Instant) -> u64 {
    from.elapsed().as_millis() as u64
}

impl Endpoint {
    /// The caller supplies the parsed server field, never the stream key.
    pub fn from_server(mut server: Url, trust: Option<&TrustAnchor>) -> Option<Self> {
        if !matches!(server.scheme(), "rtmp" | "rtmps")
            || server.host_str().is_none()
            || server.port() == Some(0)
            || !server.username().is_empty()
            || server.password().is_some()
            || server.query().is_some()
            || server.fragment().is_some()
            || server.path().trim_matches('/').is_empty()
        {
            return None;
        }
        server.set_path("/");
        if let Some(ca) = trust {
            ca.validate_scope(&server).ok()?;
        }
        Some(Self {
            authority: server,
            anchor: trust.cloned(),
        })
    }

    pub fn port(&self) -> u16 {
        self.authority
            .port()
            .unwrap_or(if self.secure() { 443 } else { 1935 })
    }

    pub fn secure(&self) -> bool {
        self.authority.scheme() == "rtmps"
    }

    pub fn label(&self) -> String {
        format!(
            "{} · {}:{}",
            self.authority.scheme().to_ascii_uppercase(),
            self.authority.host_str().unwrap(),
            self.port()
        )
    }

    pub async fn check(&self) -> Report {
        self.with_budget(Duration::from_secs(12)).await
    }

    async fn with_budget(&self, budget: Duration) -> Report {
        let start = Instant::now();
        let mut report = Report::default();
        let mut step = Step::Connection;
        let attempt = async {
            let host = self.authority.host_str().unwrap().trim_matches(['[', ']']);
            let (tcp, network) = crate::dial::connect(host, self.port()).await?;
            report.network = Some(network);
            report.connect_ms = Some(elapsed(start));
            let mut socket: Box<dyn Socket> = if self.secure() {
                step = Step::Tls;
                let at = Instant::now();
                let config = connector(&self.authority, self.anchor.as_ref())
                    .map_err(std::io::Error::other)?;
                let tls = tokio_native_tls::TlsConnector::from(config)
                    .connect(host, tcp)
                    .await
                    .map_err(std::io::Error::other)?;
                report.tls_ms = Some(elapsed(at));
                Box::new(tls)
            } else {
                Box::new(tcp)
            };
            step = Step::Rtmp;
            let at = Instant::now();
            // Same transport exchange as publishing. Stop here, before
            // connect, createStream, publish, or any programme data.
            handshake(socket.as_mut(), PeerType::Client).await?;
            socket.flush().await?;
            report.rtmp_ms = Some(elapsed(at));
            Ok::<(), std::io::Error>(())
        };
        match timeout(budget, attempt).await {
            Ok(Ok(())) => (),
            other => {
                report.failed = Some(step);
                report.timed_out = match other {
                    Err(_) => true,
                    Ok(Err(e)) => e.kind() == ErrorKind::TimedOut,
                    _ => false,
                };
            }
        }
        report.total_ms = elapsed(start);
        report
    }
}
