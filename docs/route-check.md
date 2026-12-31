# Check a publishing connection before a show

Use this optional check in the independent studio or a local Windows room to confirm that a specific RTMP or RTMPS server responds. It can help distinguish a network problem from a certificate problem before the operator starts a show.

1. Open **录制与推流** in the studio or the destination editor in a Windows room. Enter the server and application path for an authorized destination. A stream key is optional for this check. If you pasted a complete link, split it first or cancel the paste. For a private RTMPS server, select the intended CA under **TLS 信任设置**.
2. Click **测试目标 1 连接…** on the desired row. Review the protocol, host, port and trust selection. No connection starts while you review. Use **取消测试** or Escape to back out. The confirmation expires after 30 seconds.
3. Click **确认仅测试握手** to check the selected server. [Several TCP addresses](dual-stack.md) can be tried, with only one socket entering protocol negotiation. The host can log your connection and network address. Name resolution and TCP establishment run first, followed by certificate validation on RTMPS and the RTMP handshake. The client closes before any RTMP application command. It never sends the application path, stream key, video or audio.
4. Inspect the individual durations and total time. The check allows 12 seconds overall, including up to eight seconds for RTMP. Cancel a running check with **取消测试**. Use **清除结果** to dismiss a result. The desk discards it after 60 seconds or when you change the server or trust settings.
5. Repeat for each destination. Continue to **检查本场设置** or the room preflight. The normal preflight stays offline. Starting a show still needs the regular confirmation. Verify the actual channel player after publishing.

## Interpret the result

| Stage | What to check |
| --- | --- |
| 服务器连接 | Verify the hostname and port, local network and name resolution. The time includes DNS and TCP. |
| TLS 握手 | Check the certificate chain, hostname, selected CA and device clock. A scoped CA applies to one host and port. Keep certificate validation enabled. |
| RTMP 握手 | Verify the scheme and publishing port. A TCP connection alone is insufficient. |
| 握手成功 | The server answered the protocol handshake at that moment. The application path, signed key, account permissions, available bandwidth, media acceptance and viewer playback are still unchecked. |

Each check runs separately from the media worker. A result belongs to the transport endpoint. It cannot authorize a broadcast, change a recording or count as a viewing observation. The desk keeps results in memory and records no check history. A live connection has its own [reconnect controls](manual-reconnect.md).

## Reproduce with local fixtures

- `cargo test --locked -p orange-rtmp` checks authority handling, protocol completion, early close and a stalled peer.
- `cargo test --locked --workspace --bin orange-streaming -- route_test_` exercises review expiry, edits, cancellation and the empty-key case.
- With OpenSSL 3 available through `ORANGE_TEST_OPENSSL` or on PATH, run `cargo test --locked --workspace --bin orange-streaming -- route_test_verifies_private_ca --ignored --test-threads=1 --nocapture`. The test uses a temporary CA, two short-lived server certificates and a loopback listener. It verifies system trust rejection, hostname mismatch, a successful scoped handshake and zero application bytes after that handshake.
