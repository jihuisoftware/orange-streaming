# Pause and resume team scene transfers

Orange Streaming 0.2.125 adds resumable transfers for `.orange-scene` packages in the team library. The independent studio also retries interrupted downloads when importing a room for rehearsal. Avatar packages, layout files, local scene export and live output use their existing paths.

## At the desk

1. Export a scene in the local studio. A package includes source media, even for hidden or masked layers. For a design without those files, use an [asset-free layout](asset-free-layouts.md).
2. Open **团队工作台 → 团队场景库**. As an operator or administrator, choose **选择场景包…**, check the local copy, then **确认发布到当前团队**. Members with read access can download a listed version to a new filename.
3. Click **暂停传输** and wait for **已暂停**. During upload the current part can finish first. During download the desk releases the response and keeps its partial file. Click **继续传输** in the same task. Watch the byte count and retry count. Final verification and legacy whole-file uploads cannot be paused.
4. **取消场景任务** stops local work and attempts to discard any outstanding upload. If the final request has reached the server, use **读取团队场景** to check for a committed version. Repeating a publish with identical content returns the same version.

Keep the desktop open. Cancelling, closing it or exhausting the retry budget ends the task. Start a new transfer by selecting the package again. No resume identifier is persisted on the desktop.

## Upload protocol

The desk takes a local snapshot, validates the scene and calculates SHA-256 over the entire package. It sends authenticated requests to `POST /v1/team/scenes/{digest}/transfer`. Every request carries a random 32-hex-digit `X-Orange-Upload-ID`, the total byte count in `X-Orange-Upload-Size` and one `X-Orange-Upload-Operation`.

| Operation | Body | Server behavior |
| --- | --- | --- |
| `open` | Empty | Returns the next byte offset, zero for a fresh transfer, or the existing published version. |
| `part` | One 1 MiB part or the remaining tail | Requires `application/vnd.orange-streaming.scene` and `Content-Range: bytes start-end/total` with an inclusive end. Accepts only the next aligned part. |
| `finish` | Empty | Checks the digest, imports and validates the package, and writes the scene metadata, parts and audit entry in a transaction. Rechecks membership and publishing rights before commit. |
| `discard` | Empty | Releases an idle staged file for that transfer. Published data stays intact. |

A successful response contains `id`, `total`, `offset` and an optional `published` scene version. After a lost response, the desk probes before sending more bytes. It accepts the last acknowledged offset, the end of the just-attempted part or a reset to zero. The desk checks committed metadata against its local copy, including the size and digest.

Each request requires current publishing rights. The server scopes staging to the team, member, digest and transfer ID. Anonymous temporary files are local to a service process. The first part allocates a slot. The process allows four staged uploads with at most two per member. A sweep runs every 30 seconds and on opening a transfer to release idle files after ten minutes. A service restart or expiry can reset the next offset to zero. Route all parts of one upload to the same process. Allow disk space for both the staged data and the validation copy. No schema change is required.

## Download and compatibility

An authenticated `GET /v1/team/scenes/{digest}` returns a strong ETag containing the quoted digest. The service checks access again for each underlying database chunk. It supports a single closed, open-ended or suffix byte range. Invalid or unsatisfiable byte ranges return 416 with the total length after authorization. A stale `If-Range` yields the full representation.

The desk uses the next local byte as the start of the range and the selected version's ETag as `If-Range`. It requires the exact remaining interval and validator on a 206. A 200 replaces the partial data and restarts the hash. The completed length and SHA-256 must match before the temporary file can be saved. Existing files are never overwritten.

The desk allows four retries per transfer with delays of 250, 500, 1000 and 2000 ms for interrupted requests or HTTP 408, 429, 500, 502, 503 and 504. Upload offset conflicts also trigger a probe. Authorization failures stop the transfer. Only a 404, 405 or 501 on the initial capability probe enables the old whole-package POST. Old clients can still use their original endpoints. See [proxy configuration](../packaging/windows/team-service.md#团队场景包续传).

## Local regression

From the workspace root on Windows, run the following commands with PostgreSQL tools installed in the indicated directory. Use a new report filename. The integration test creates a disposable cluster on loopback.

```powershell
cargo test --locked -p orange-streaming --bin orange-streaming -- team::scenes::transfer::tests
cargo test --locked -p orange-team-server --bin orange-team-server -- scenes::
cargo xtask package-portable
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.141/orange-team-server.exe).Path
node tools/test-support/team-studio.mjs target/team-transfer-check.json
```

The loopback fixtures drop upload responses, truncate downloads, change offsets and validators, exercise cancellation and simulate a lost staging file. The integration test drives the desktop transfer controller against the packaged service. It pauses each direction while transferring a synthetic scene, checks byte stability and validates the saved copy. It also checks isolation, role changes, revoked access, ranges across database chunks and recovery from backup. Production proxies, wide-area links, maximum-size files and native macOS operation still require separate checks.
