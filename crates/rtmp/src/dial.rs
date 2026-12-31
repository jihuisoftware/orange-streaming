//! A bounded race between TCP connections to addresses of one configured
//! server. The caller retains its existing deadline across lookup, dialing,
//! TLS and RTMP. Only the selected socket leaves this module.
use orange_program::viewing::NetworkPath;
use std::{
    collections::HashSet,
    future::{Future, poll_fn},
    io,
    net::SocketAddr,
    pin::Pin,
    task::Poll,
    time::Duration,
};
use tokio::{
    net::{TcpStream, lookup_host},
    time::{Instant, timeout_at},
};
#[cfg(test)]
mod tests;

const STAGGER: Duration = Duration::from_millis(250);
const ROTATE: Duration = Duration::from_secs(2);

/// Preserve the resolver's first choice and its order within each family.
/// Scope IDs matter for link-local addresses.
fn order(addresses: impl IntoIterator<Item = SocketAddr>) -> Vec<SocketAddr> {
    let mut seen = HashSet::new();
    let mut groups = [Vec::new(), Vec::new()];
    let mut first = None;
    for address in addresses {
        if seen.insert(address) {
            let preferred = *first.get_or_insert(address.is_ipv6());
            groups[usize::from(address.is_ipv6() != preferred)].push(address);
        }
    }
    let [primary, other] = groups;
    let mut out = Vec::with_capacity(seen.len());
    let mut other = other.into_iter();
    for addr in primary {
        out.push(addr);
        if let Some(addr) = other.next() {
            out.push(addr);
        }
    }
    out.extend(other);
    out
}

pub async fn connect(host: &str, port: u16) -> io::Result<(TcpStream, NetworkPath)> {
    let start = Instant::now();
    let addresses = order(lookup_host((host, port)).await?);
    let lookup_ms = start.elapsed().as_millis() as u64;
    let (socket, mut path) = race(addresses, TcpStream::connect).await?;
    path.lookup_ms = lookup_ms;
    socket.set_nodelay(true)?;
    Ok((socket, path))
}

struct Pending<F> {
    number: u32,
    ipv6: bool,
    since: Instant,
    connect: Pin<Box<F>>,
}

async fn race<T, F: Future<Output = io::Result<T>>>(
    addresses: Vec<SocketAddr>,
    mut dial: impl FnMut(SocketAddr) -> F,
) -> io::Result<(T, NetworkPath)> {
    let start = Instant::now();
    let mut attempts = 0;
    let mut candidates = addresses.into_iter().peekable();
    let mut active: Vec<Pending<F>> = Vec::with_capacity(2);
    let mut launch = true;
    loop {
        if launch {
            let address = candidates
                .next()
                .ok_or_else(|| io::Error::from(io::ErrorKind::AddrNotAvailable))?;
            attempts += 1;
            active.push(Pending {
                number: attempts,
                ipv6: address.is_ipv6(),
                since: Instant::now(),
                connect: Box::pin(dial(address)),
            });
        }
        // Keep a slower first socket eligible even after the fallback starts.
        // Only retire it when both slots are stuck AND another address exists.
        let deadline = if active.len() == 2 {
            active[0].since + ROTATE
        } else {
            active[0].since + STAGGER
        };
        let next = poll_fn(|cx| {
            for (index, pending) in active.iter_mut().enumerate() {
                if let Poll::Ready(result) = pending.connect.as_mut().poll(cx) {
                    return Poll::Ready((index, result));
                }
            }
            Poll::Pending
        });
        let (index, result) = if candidates.peek().is_none() {
            next.await
        } else {
            match timeout_at(deadline, next).await {
                Ok(done) => done,
                Err(_) => {
                    if active.len() == 2 {
                        active.remove(0);
                    }
                    launch = true;
                    continue;
                }
            }
        };
        let finished = active.remove(index);
        match result {
            Ok(socket) => {
                // No spawned tasks. Dropping the other future closes even an
                // already connected socket before any protocol bytes are sent.
                drop(active);
                return Ok((
                    socket,
                    NetworkPath {
                        ipv6: finished.ipv6,
                        attempts,
                        selected: finished.number,
                        lookup_ms: 0,
                        tcp_ms: start.elapsed().as_millis() as u64,
                    },
                ));
            }
            Err(error) => {
                launch = candidates.peek().is_some();
                if !launch && active.is_empty() {
                    return Err(error);
                }
            }
        }
    }
}
