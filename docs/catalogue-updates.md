# Update a room's products and knowledge

Orange Streaming 0.2.131 adds a reviewed CSV update to the shared programme editor. It works in the independent studio presenter notebook and Windows room drafts. Use it to revise prices, replace an obsolete description or import a new group of products before the next show.

Replacing a script through the review keeps its [gesture marks](scripted-gestures.md). Check their timing against the revised speech before booking.

## Operator workflow

1. Open **节目编排 → 商品与知识**. Choose **导出更新表…** and save a new UTF-8 CSV. It includes all current entries, including drafts, scripts and aliases. Share the file only with trusted editors.
2. Edit an existing row without changing its code or the final **原版本** column. Add new rows with a blank final cell. You may omit unchanged rows. Removing a row from the file leaves it in the room.
3. Choose **核对 CSV 更新…**. The comparison uses the file as read at that moment. To apply later edits to the file, cancel and reopen it. Search by old or incoming title or code. **只看变化** hides identical entries.
4. Each row starts at **忽略本条**. Use **采用为待审核** to accept a draft or **本条已核对，审核通过** after reviewing the entire row. Name and facts are required for approval. **全部新增转待审** selects new entries as drafts without changing existing entries or individually approved decisions.
5. Review any matching programme segments. Explicitly check each replacement. When there are no matching copies, you can append the new approved script to the end. New segments follow CSV order. Check closing lines and the resulting running order.
6. Choose **检查全部选择**. This summary includes decisions hidden by the current filter. Use **返回核对** to edit the decisions or **应用到房间草稿** to commit the batch. Check the parent editor's save status. **取消本次更新** leaves the draft unchanged.

**撤销本次更新** restores the previous catalogue and rundown together while the resulting draft is still current in that editor. It is a single in-memory undo. Later edits or reopening the room can make it unavailable. Keep an appropriate backup for long-term recovery.

[Windows instructions](../packaging/windows/studio.md#批量更新商品和知识) · [Answering a viewer with selected facts](answer-sources.md) · [Approved manual inserts](operator-replies.md)

## Comparison rules

| Result | What the operator sees | Effect |
| --- | --- | --- |
| 新增 | New code and no baseline | Append when selected. |
| 更新 | Existing code, changed fields, current or absent baseline | Replace in place only when selected. |
| 版本冲突 | The baseline no longer matches, including a changed approval, removed entry or changed code | Compare both versions and explicitly acknowledge the conflict before selecting the incoming row. |
| 相同 | All six fields match | Keep the local entry and its approval. |

Codes are matched using the same lowercase conversion as catalogue validation. A change to the spelling or case of an existing code appears in the diff. A different code can create a new entry. Conflicts do not trigger a rename or delete operation.

Existing approved entries replaced as drafts leave the next show's answer lookup. The current show and its history keep their original materials. A copied script can still play independently of catalogue approval. The editor offers replacement only when the segment kind, title and line all match a unique original source and the new approved segment differs. It never changes an edited paragraph, an opening line, a graphic or an ambiguous match automatically. If facts change while the script stays the same, verify the wording separately. Review any prices or claims that also appear on screen.

## CSV format

The original **导入 CSV** command remains append-only. All imported entries begin as drafts. It rejects duplicate codes. Both import and review accept the old [six-column template](../assets/templates/room-materials.csv) and the versioned export. Six-column rows have no conflict check against an earlier export.

```csv
编号,类型,名称,别名,事实,话术,原版本
CUP-01,商品,旅行杯,随行杯,容量为三百毫升。,接下来展示这只旅行杯。,
PICKUP,知识,门店自提,取货,本店提供自提。,需要自提请提前联系店员。,
```

- Use UTF-8 with optional BOM. Keep the header order. Quote fields containing commas, quotation marks or line breaks and double embedded quotation marks. Treat codes as text in spreadsheet editors to keep leading zeros.
- The application exports a version marker beginning with `v1-` and a SHA-256 digest of the original entry, including its local approval. This supports conflict detection. The file cannot grant approval. A blank marker carries no baseline. Keep the original marker intact when editing existing rows.
- The versioned export preserves whitespace in the four free-text fields. Leading apostrophes and formula-like prefixes get a protective apostrophe in the file. The reader reverses that convention for the seven-column format. Legacy six-column rows retain their existing whitespace trimming behavior.
- A file is limited to 256 KiB and 64 rows. The catalogue has a 96 KiB text limit and the rundown allows 64 segments and 48 KiB of segment text. The [update planner](../crates/program/src/materials/revision/batch.rs) validates the combined result before changing either list. A stale comparison, invalid script replacement or exceeded limit prevents the batch from applying.

## Local regression

Use the workspace root. The standard suite exercises the shared parser, conflict handling, programme copies, cancellation, editor confirmation, undo and Windows room persistence. The explicit Windows fixture needs an installed Mandarin voice and FFmpeg. Use a fresh temporary output directory.

```powershell
cargo test --locked --workspace --lib -- materials::
cargo test --locked --workspace --bin orange-streaming -- programme::materials::revision:: catalogue_and_matching_script
cargo xtask package-portable
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.166/orange-media-worker.exe).Path
$env:FFMPEG_BIN = Split-Path -Parent (Get-Command ffmpeg.exe).Source
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path "target/catalogue-$([guid]::NewGuid())").FullName
cargo test --workspace --locked --bin orange-streaming -- production::host::tests::catalogue:: --ignored --nocapture --test-threads=1
```

The [desktop fixture](../apps/desktop/src/production/host/tests/catalogue.rs) supplies a filename at the picker boundary, uses the review controls and simulates a second draft save while a programme is running. It opens three separate sessions, checks their frozen material and segment text, and measures the decoded recording audio. This covers local synthetic speech and draft isolation. Live channels, external spreadsheet editors, the native picker and native macOS behavior require separate checks.
