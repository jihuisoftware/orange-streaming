# IPv4 and IPv6 publishing

A server name can have several addresses. If the preferred route stalls, Orange can try a second address without waiting for the entire connection deadline. This works in the [optional server check](route-check.md), locally produced streams, external RTMP relays and team publishers. No separate backup key or second destination is required.

## Read the connection details

- Before a show, choose **测试目标 1 连接…** on the intended destination, review the host and port and confirm. The test stops after the RTMP handshake. It never sends the application path, stream key, audio or video. The server may log multiple TCP connection attempts.
- While sending, look for **IPv4** or **IPv6** next to the destination. **解析** covers address lookup. **TCP** includes overlapping attempts and any delay between starts. The overall connection time also includes protocol setup. Do not add the TCP time to the overall time.
- If several addresses were tried, the desk shows the count and the position of the one that connected. For example, the first attempt can win after the second has started. The order is local to this connection. A retry or another computer can get a different order.
- After a local show, open **场次与录像** or **场次记录**, select the output and expand **逐次连接核对观看结果**. Compare each sending connection with the platform player checks for that same connection. Existing sessions that lack these measurements stay readable. The new details contain no hostnames, resolved addresses, ports or stream keys.
- A connected socket cannot confirm delivery to viewers. Verify the platform player after every reconnect. If the player stops updating, inspect the source, mixer and [reconnect controls](manual-reconnect.md).

## What the sender does

The [connector](../crates/rtmp/src/dial.rs) uses the system resolver once per connection. It preserves the first choice, alternates address families where possible and skips duplicate entries. A numeric address has a single candidate. A pending TCP attempt gets a 250 ms head start. An error allows immediate progress to the next candidate. At most two TCP attempts are in flight for that destination. If both are pending and another address remains, the oldest slot can be reused after two seconds. With no more candidates, a slow but viable connection can still finish within the existing deadline.

Only the selected socket can enter the publisher. TLS still checks the original hostname and uses the destination's trust settings. The application never retries a certificate failure in plaintext. Stopping a destination cancels that connection attempt and any pending alternatives. The existing connection deadline, reconnect backoff, keyframe gate, session checks, team lease checks and per-output queues remain in effect.

## Reproduce locally

Run `cargo test --locked -p orange-rtmp` for deterministic ordering, timeouts and cancellation, plus a local handshake. On a machine with both loopback families, use `cargo test --locked -p orange-rtmp -- both_literal_families --ignored --nocapture`. The test uses loopback listeners only.

Run `cargo test --locked -p orange-sessions -- network_path` for compatibility, isolation and redaction. The [connection check fixtures](route-check.md#reproduce-with-local-fixtures) and [manual reconnect trial](manual-reconnect.md#local-checks) exercise the desk and media worker. The elapsed time for a server to resume sending is measured separately from independent receiver playback.
