# Reuse publishing destinations on macOS

The independent studio starts with no saved destinations selected. A room can retain one group of up to 16 destinations. Saving is optional. The Windows studio keeps its existing per-user DPAPI file.

## Save and reopen a room

1. In **录制与推流**, add the routes and check the platform, host, port, layout and any private CA. Select **保存当前目标** and then **确认加密保存**. Replacing a group requires **确认覆盖已存目标** and replaces every previous route in that room.
2. Respond to macOS if it asks for Keychain access. Wait for the studio to report the result. A confirmed write may finish even if you subsequently close the panel. If the user denies access, verify the vault and permissions before retrying. The studio does not fall back to a plaintext file.
3. Reopen the same room under the same Mac user. Choose **读取已存目标**, uncheck unused routes and click **确认载入所选目标**. Loading replaces the current list. It does not connect to a platform. Replace expired stream keys, check audio and repeat the normal preflight.
4. To remove the stored entry, select **删除已存目标** and confirm. This leaves the current window's routes intact. Remove those separately if needed. Removing a local entry does not revoke the platform credential.

Cancelling a read discards the result even when a system prompt outlives the panel. Changing the draft or switching the programme source invalidates a pending load. Recording-only rehearsal keeps the current routes parked. Reattaching to a running worker uses the worker's routes.

## Storage and recovery

The desktop stores the complete group in one generic password item under **Orange Streaming Studio Publish Targets**. The account name is an opaque digest of a random token, room number and canonical room directory. Neither the service nor the account name includes the endpoint or stream key. The room file `publish-targets.keychain` contains only the 32-byte random token. It can remain after deletion or a failed write. No keychain lookup occurs on startup. The storage calls run off the UI thread.

Studio backup and room or scene transfer exclude the reference. Before moving a profile, restoring a backup or removing the room, delete its stored entry from the original room. A new directory or token will not find the old entry. If the original room is unavailable, inspect the service in Keychain Access before removing any orphaned items. Never remove unrelated entries. Keep separate system users for operators who should not share credential access.

Changes to the saved group between review and confirmation cause the studio to reject the operation. Avoid editing Keychain entries concurrently. System limits may reject large groups or certificate data. A locked or inaccessible keychain can require a retry. Keep the original settings available until you have verified a reload.

## Verification

The ordinary test suite uses an in-memory vault, disposable rooms and synthetic keys. The native Mac test writes a temporary generic password for a randomly identified test room. It reads, replaces and deletes that entry without connecting to a streaming platform.

```sh
cargo test --locked -p orange-streaming --bin orange-streaming -- production::saved_targets::tests::native_synthetic_keychain_round_trip --ignored --exact --test-threads=1
```

Run the native check only in a disposable test account. For release acceptance, check the packaged application with access allowed and denied, after changing rooms, and after a signed upgrade. A successful cross-target build alone cannot verify those behaviours.

The platform interface is documented in [Apple Keychain Services](https://developer.apple.com/documentation/security/keychain-services) and the [security-framework password API](https://docs.rs/security-framework/3.7.0/security_framework/passwords/index.html).
