use super::*;
use tokio::{io::AsyncReadExt, net::TcpListener};

fn endpoint(url: &str) -> Endpoint {
    Endpoint::from_server(Url::parse(url).unwrap(), None).unwrap()
}

#[test]
fn only_the_transport_authority_survives() {
    for (url, label) in [
        (
            "rtmp://example.test/private/path",
            "RTMP · example.test:1935",
        ),
        ("rtmps://[::1]/live", "RTMPS · [::1]:443"),
        ("rtmps://localhost:8443/live", "RTMPS · localhost:8443"),
    ] {
        let e = endpoint(url);
        assert_eq!(e.label(), label);
        assert_eq!(e.authority.path(), "/");
    }
    for url in [
        "rtmp://host/",
        "http://host/live",
        "rtmp://host:0/live",
        "rtmp://user:password@host/live",
        "rtmp://host/live?key=private",
        "rtmp://host/live#part",
    ] {
        assert!(Endpoint::from_server(Url::parse(url).unwrap(), None).is_none());
    }
}

async fn local() -> (TcpListener, Endpoint) {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dest = endpoint(&format!(
        "rtmp://{}/not-an-application",
        server.local_addr().unwrap()
    ));
    (server, dest)
}

#[tokio::test]
async fn handshake_stops_before_any_application_message() {
    let (server, client) = local().await;
    let check = tokio::spawn(async move {
        let (mut socket, _) = server.accept().await.unwrap();
        let extra = handshake(&mut socket, PeerType::Server).await.unwrap();
        assert!(extra.is_empty());
        assert_eq!(socket.read(&mut [0; 1]).await.unwrap(), 0);
    });
    let report = client.check().await;
    assert_eq!(report.failed, None);
    let path = report.network.unwrap();
    assert!(!path.ipv6);
    assert_eq!((path.selected, path.attempts), (1, 1));
    assert!(path.lookup_ms + path.tcp_ms <= report.connect_ms.unwrap());
    assert!(!format!("{report:?}").contains("127.0.0.1"));
    assert!(report.connect_ms.is_some() && report.rtmp_ms.is_some() && report.tls_ms.is_none());
    timeout(Duration::from_secs(2), check)
        .await
        .unwrap()
        .unwrap();

    let failed = client.check().await;
    assert_eq!(failed.failed, Some(Step::Connection));
    assert!(failed.connect_ms.is_none() && failed.network.is_none());
}

#[tokio::test]
async fn a_tcp_accept_is_not_a_success_and_a_hung_peer_is_bounded() {
    let (server, client) = local().await;
    let peer = tokio::spawn(async move {
        for attempt in 0..2 {
            let (mut socket, _) = server.accept().await.unwrap();
            socket.read_exact(&mut [0; 1537]).await.unwrap();
            if attempt == 0 {
                socket.write_all(b"private-peer-data").await.unwrap();
            } else {
                assert_eq!(socket.read(&mut [0; 1]).await.unwrap(), 0);
            }
        }
    });
    let failure = client.check().await;
    assert_eq!(failure.failed, Some(Step::Rtmp));
    assert_eq!(failure.network.unwrap().attempts, 1);
    assert!(!failure.timed_out && failure.rtmp_ms.is_none());
    assert!(!format!("{failure:?}").contains("private"));
    let stalled = client.with_budget(Duration::from_millis(450)).await;
    assert_eq!(stalled.failed, Some(Step::Rtmp));
    assert!(stalled.timed_out && stalled.connect_ms.is_some() && stalled.rtmp_ms.is_none());
    timeout(Duration::from_secs(2), peer)
        .await
        .unwrap()
        .unwrap();
}
