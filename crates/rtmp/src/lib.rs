//! RTMP transport shared by the media worker and the pre-show connection check.
pub mod check;
pub mod dial;
pub use rml_rtmp::handshake::PeerType;
use rml_rtmp::handshake::{Handshake, HandshakeProcessResult};
use std::{io, time::Duration};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::timeout;

pub type Result<T> = io::Result<T>;
pub trait Socket: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Socket for T {}

pub async fn handshake(socket: &mut (impl Socket + ?Sized), peer: PeerType) -> Result<Vec<u8>> {
    timeout(Duration::from_secs(8), async {
        let client = peer == PeerType::Client;
        let mut hs = Handshake::new(peer);
        if client {
            let hello = hs.generate_outbound_p0_and_p1().map_err(io::Error::other)?;
            socket.write_all(&hello).await?;
        }
        let mut buf = [0; 8192];
        loop {
            let n = socket.read(&mut buf).await?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            match hs.process_bytes(&buf[..n]).map_err(io::Error::other)? {
                HandshakeProcessResult::InProgress { response_bytes } => {
                    socket.write_all(&response_bytes).await?
                }
                HandshakeProcessResult::Completed {
                    response_bytes,
                    remaining_bytes,
                } => {
                    socket.write_all(&response_bytes).await?;
                    return Ok(remaining_bytes);
                }
            }
        }
    })
    .await?
}
