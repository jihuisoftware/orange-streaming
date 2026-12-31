//! Exercise the TCP race without relying on external DNS or a slow network.
use super::*;
use std::cell::Cell;
use tokio::{
    net::TcpListener,
    time::{sleep, timeout},
};

fn local(v6: bool, port: u16) -> SocketAddr {
    if v6 {
        ([0, 0, 0, 0, 0, 0, 0, 1], port).into()
    } else {
        ([127, 0, 0, 1], port).into()
    }
}

#[test]
fn interleave_in_resolver_order_and_preserve_scoped_ipv6() {
    for v6 in [true, false] {
        let a = local(v6, 1);
        let b = local(v6, 2);
        let c = local(!v6, 3);
        let d = local(!v6, 4);
        let e = local(v6, 5);
        assert_eq!(order([a, b, a, e, c, d, c]), [a, c, b, d, e]);
        assert_eq!(order([c, c, d, a]), [c, a, d]);
        assert_eq!(order([a, a, b]), [a, b]);
    }
    let scoped = |scope| {
        SocketAddr::V6(std::net::SocketAddrV6::new(
            "fe80::1".parse().unwrap(),
            1935,
            0,
            scope,
        ))
    };
    assert_eq!(
        order([scoped(1), scoped(3), scoped(1)]),
        [scoped(1), scoped(3)]
    );
}

struct Active<'a>(&'a Cell<u8>);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}
fn track(active: &Cell<u8>) -> Active<'_> {
    active.set(active.get() + 1);
    assert!(active.get() <= 2);
    Active(active)
}

#[tokio::test(start_paused = true)]
async fn slower_family_cannot_block_a_fast_alternate() {
    for first_v6 in [true, false] {
        let active = Cell::new(0);
        let (address, path) = race(
            order([local(first_v6, 1), local(first_v6, 2), local(!first_v6, 3)]),
            |addr| {
                let count = &active;
                async move {
                    let _guard = track(count);
                    if addr.is_ipv6() == first_v6 {
                        std::future::pending::<()>().await;
                    }
                    sleep(Duration::from_millis(10)).await;
                    Ok(addr)
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(active.get(), 0);
        assert_eq!(address, local(!first_v6, 3));
        assert_eq!((path.attempts, path.selected, path.ipv6), (2, 2, !first_v6));
        assert_eq!(path.tcp_ms, 260);
    }
}

#[tokio::test(start_paused = true)]
async fn first_socket_remains_eligible_after_fallback_starts() {
    let (winner, path) = race(vec![local(true, 1), local(false, 2)], |addr| async move {
        sleep(Duration::from_millis(if addr.is_ipv6() {
            300
        } else {
            200
        }))
        .await;
        Ok(addr)
    })
    .await
    .unwrap();
    assert_eq!(winner, local(true, 1));
    assert_eq!((path.attempts, path.selected, path.tcp_ms), (2, 1, 300));
}

#[tokio::test(start_paused = true)]
async fn last_chance_timeout_and_stop_drop_every_future() {
    let active = Cell::new(0);
    let wait = |_| async {
        let _guard = track(&active);
        std::future::pending::<io::Result<()>>().await
    };
    let start = Instant::now();
    let stopped = timeout(
        Duration::from_millis(333),
        race(vec![local(false, 1), local(true, 2), local(false, 3)], wait),
    )
    .await;
    assert!(stopped.is_err());
    assert_eq!(active.get(), 0);
    assert_eq!(start.elapsed(), Duration::from_millis(333));
}

#[tokio::test(start_paused = true)]
async fn two_stuck_sockets_cannot_starve_the_next_address() {
    let active = Cell::new(0);
    let starts = std::cell::RefCell::new(Vec::new());
    let origin = Instant::now();
    let (_, path) = race((1..=4).map(|p| local(false, p)).collect(), |addr| {
        starts.borrow_mut().push(origin.elapsed().as_millis());
        let count = &active;
        async move {
            let _guard = track(count);
            match addr.port() {
                1 | 2 => std::future::pending().await,
                3 => Err(io::ErrorKind::ConnectionRefused.into()),
                _ => Ok(()),
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(starts.into_inner(), [0, 250, 2000, 2000]);
    assert_eq!((path.selected, path.attempts), (4, 4));
    assert_eq!(active.get(), 0);
}

#[tokio::test(start_paused = true)]
async fn immediate_failures_advance_without_a_delay_and_no_addresses_is_an_error() {
    let fail = |_| async { Err::<(), _>(io::Error::from(io::ErrorKind::ConnectionRefused)) };
    let start = Instant::now();
    assert_eq!(
        race(vec![], fail).await.unwrap_err().kind(),
        io::ErrorKind::AddrNotAvailable
    );
    assert_eq!(
        race(vec![local(false, 1), local(true, 2)], fail)
            .await
            .unwrap_err()
            .kind(),
        io::ErrorKind::ConnectionRefused
    );
    assert_eq!(start.elapsed(), Duration::ZERO);
}

#[tokio::test]
async fn a_real_selected_socket_owns_the_only_handshake() {
    use crate::{PeerType, handshake};
    use tokio::io::AsyncReadExt;
    let listener = TcpListener::bind(local(false, 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut first = None;
    let (mut socket, path) = race(vec![local(true, addr.port()), addr], |candidate| {
        let delayed = candidate.is_ipv6();
        if delayed {
            first = Some(Instant::now());
        }
        async move {
            if delayed {
                std::future::pending::<()>().await;
            }
            TcpStream::connect(candidate).await
        }
    })
    .await
    .unwrap();
    assert!(first.unwrap().elapsed() >= STAGGER);
    assert_eq!(path.selected, 2);
    let peer = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let residual = handshake(&mut socket, PeerType::Server).await.unwrap();
        assert!(residual.is_empty());
        assert_eq!(socket.read(&mut [0; 1]).await.unwrap(), 0);
        assert!(
            timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
    });
    handshake(&mut socket, PeerType::Client).await.unwrap();
    drop(socket);
    timeout(Duration::from_secs(3), peer)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
#[ignore = "requires IPv6 and IPv4 loopback on the host"]
async fn both_literal_families_and_localhost_work_without_external_dns() {
    use crate::{PeerType, check::Endpoint, handshake};
    use url::Url;
    for (host, ipv6) in [("[::1]", true), ("127.0.0.1", false), ("localhost", false)] {
        let listener = TcpListener::bind(local(ipv6, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            assert!(
                handshake(&mut socket, PeerType::Server)
                    .await
                    .unwrap()
                    .is_empty()
            );
        });
        let endpoint = Endpoint::from_server(
            Url::parse(&format!("rtmp://{host}:{port}/live")).unwrap(),
            None,
        )
        .unwrap();
        let result = endpoint.check().await;
        assert_eq!(result.failed, None);
        let network = result.network.unwrap();
        assert_eq!(network.ipv6, ipv6);
        if host != "localhost" {
            assert_eq!((network.selected, network.attempts), (1, 1));
        }
        eprintln!("Loopback path {network:?}");
        server.await.unwrap();
    }
}
