# Orange Streaming 开发进度

历史记录中的 `target/` 路径是当时的本机测试目录。开发期间仅保留当前安装包与必要工具，旧包、测试媒体和临时构建可清理。请根据各节的复验说明重新生成，随仓库保存的核对资料位于 `docs/evidence/`。

## 2027-01-01 · Save Mac studio destinations in Keychain (0.2.193 preview)

[Source 078436f3](https://github.com/jihuisoftware/orange-streaming/commit/078436f306921628b1728e4fa869fddec74f8804) · [Operator guide](mac-targets.md) · [Measurements](evidence/windows-room-targets-0.2.193.json)

Mac studio rooms now support explicit save, selective load, replacement and deletion. System storage runs off the UI thread. A room keeps an opaque reference. Backup and transfer omit it. Both Apple targets passed static checks. The in-memory vault exercised access denial, cancelled prompts, stale changes and copied references. [Native verification](https://github.com/jihuisoftware/orange-streaming/actions/runs/53100602062) was pending. A real Keychain prompt and signed upgrades remain open.

On Windows the existing DPAPI format reopened 16 synthetic routes and all 16 local receivers decoded the requested orientation. A signed RTMPS route with a private CA passed outside the restricted sandbox after Windows could not import the temporary identity in the sandbox. Both workspace runs passed 1,478 tests with 488 skipped. The portable package verified 11 files.

In [run 272](https://github.com/jihuisoftware/orange-streaming/actions/runs/53094814357), Windows passed and both Mac hosts passed shared audio, timed microphone protection and stalled-reader checks. The concurrent wire fixture still assumed a 25 fps preview could start at 5,280 samples on Mac. It now tests both host reserves and simultaneous split deliveries. All 24 local repeats passed. Both Mac playlist receiver failures remain open, with peak encoding times of 286,873 µs on Apple silicon and 63,490 µs on Intel.


## 2027-01-01 · Inspect capture intervals in the original recordings (0.2.193 preview)

[Source 076965a8](https://github.com/jihuisoftware/orange-streaming/commit/076965a840e28e88d3ae59f465e9ee19191a60d5) · [Operator guide](native-capture.md#open-matching-recording-segments) · [Measurements](evidence/windows-recording-clock-0.2.193.json)

Finished sessions now list every verified recording segment that overlaps a capture interval. MP4 opens the first or last matching frame in silent review. FLV shows the file-local time and offers a path copy. The writer records a separate programme clock for each continuous part. A pause leaves a gap. Legacy or incomplete segments get no inferred position.

In Windows trials the dedicated test window went black across a split and a pause at both 25 and 30 fps. The desktop inspector selected all 12 boundary pictures within one sample. Independent decoding of 212 frames in six MP4 files found exactly the 144 expected black centres. The FLV check located frames 6 through 84 of 276. No real devices or platforms were used.

Both workspace runs passed 1,475 tests with 488 skipped. Three optional native checks ran separately. The package verified 11 files. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/53098515450) was pending at publication.


## 2027-01-01 · Find long capture interruptions and picture holds (0.2.193 preview)

[Source 9725b55a](https://github.com/jihuisoftware/orange-streaming/commit/9725b55af2e6e096802af1baae958f7d1d993829) · [Operator guide](native-capture.md#find-the-longest-capture-intervals) · [Measurements](evidence/windows-capture-peaks-0.2.193.json)

Capture history shows the programme positions of the longest interruption, near-black picture and unchanged sample per layer and take. The copyable summary covers the entire recorded session, including takes outside the latest 200. Older journals retain their durations without guessed positions. The same bounded events carry the optional numeric fields. Source alert and standby behaviour is unchanged.

Two local Windows Graphics Capture trials used a dedicated test window. Both decoded recordings located all 78 black centre frames exactly, at frames 6–83 of 241 and 4–81 of 256. The adjacent frames showed colour. The fixture started recording at programme zero with no source delay. Other recordings need their own mapping.

Both workspace runs passed 1,470 tests with 486 skipped. Five focused checks passed, including a reopened session, unavailable legacy positions and programme clock drift. The portable package verified 11 files. [Native checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/53096444620) were pending at publication. Physical cameras and real destinations remain unverified.


## 2027-01-01 · Keep shared audio continuous through bursts (0.2.193 preview)

[Source 5045254e](https://github.com/jihuisoftware/orange-streaming/commit/5045254e608c772f89b886c5b4827a94fe281b0b) · [Operator guide](timed-microphone.md) · [Measurements](evidence/windows-audio-bursts-0.2.193.json)

The subscriber makes the fitting portion of a large continuous packet available before waiting for space. The mixer can start or continue reading within the same 160 ms capacity and 60 ms wait limit. Mac shared inputs at 25 fps keep 20 ms more audio in reserve and may take one extra tick to start. A synthetic 97,055 µs gap previously left half a block missing on the sixth read after overflow. The replay now preserves every sample and still detects a subsequent underflow.

Both Windows workspace runs passed 1,467 tests with 486 skipped. The 11 focused audio tests include 1,200 boundary cases. All 49 Node tests passed. Three packaged microphone rounds at both rates, a stalled reader, timed and manual input protection with recording and two local receivers passed. While preview stalled, the programme delivered 480,000 samples over five trials without gaps or loss. These five runs did not trigger packet splitting.

The [earlier Windows session history failure](https://github.com/jihuisoftware/orange-streaming/actions/runs/53046902345/job/164265882979) did not recur in 60 local repeats. A future failure can report the SQLite code and wait duration. The ordering of events on Apple silicon remains unconfirmed. [Native verification](https://github.com/jihuisoftware/orange-streaming/actions/runs/53094814357) was in progress at publication. Hardware, account and prolonged tests remain open.


## 2027-01-01 · Give live questions priority over preparation (0.2.193 preview)

[Source 6e253668](https://github.com/jihuisoftware/orange-streaming/commit/6e253668dfc3cdada1084dfd94707ca085d0ecad) · [Controls](answer-preparation.md#leave-room-for-a-quick-question) · [Measurements](evidence/windows-followup-delay-0.2.193.json)

Optional follow-up preparation now waits 1.5 seconds by default. The studio and Windows room controls can change the delay or skip just one pending job. A protected input grant yields before the transcription finishes. The worker distinguishes pre-dispatch skips from cancelled attempts.

With six exchanges retained, the Windows mixed trial skipped 18 of 24 eligible preparations before dispatch. Seven quick submissions, six operator skips and five protected input reservations left six preparations to run. The model recorded 37 requests for 31 questions including the review. All replies were audible and all six preparation gaps were silent in the MP4. Direct onset P95 was 5,988 ms over 30 questions, including those that received no preparation.

The workspace passed 1,458 tests with 486 skipped and 48 Node tests. The portable build verified 288,000 shared programme samples without a gap or drop. An [earlier Apple silicon run](https://github.com/jihuisoftware/orange-streaming/actions/runs/53038104153/job/164238540354) failed the continuity check. Its cause is unresolved. The runner now emits bounded failure details. [Current native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/53046902345).


## 2027-01-01 · Optional follow-up preparation (0.2.193 development preview)

[Source cfb74131](https://github.com/jihuisoftware/orange-streaming/commit/cfb74131449ced3e7c1a742b94c54dd44acaff34) · [Operator guide](answer-preparation.md) · [Paired measurements](evidence/windows-answer-preparation-0.2.193.json)

The local studio and Windows rooms can use idle time to prepare a rolling operator conversation. The option starts off. Each eligible completed answer can trigger one extra local inference request. The next live question still uses the full selected context. The desk reports preparation time separately.

At six turns, the same 30 distinct typed prompts measured 6,000 ms P95 normally and 1,568 ms with preparation completed before each eligible submission. For questions 8–30 the backend evaluated 187–199 prompt tokens normally. With preparation it evaluated 163–174 early and 28–30 on the live request. The 23 measured preparation gaps were silent in the MP4. An independent reviewed question cancelled the final preparation.

The median preparation took 4,426 ms. Adding preparation time back to each direct turn before ranking gives 6,351 ms P95. The two full series took 185.4 and 195.6 seconds respectively. The interrupted preparation did not produce speech, but the final reviewed draft took longer with the model already busy. This feature is most useful when the operator has time between questions.

Windows passed 1,454 workspace tests with 485 skipped and 46 Node tests. Separate synthetic voice trials passed for 2D, GLB and VRM. Both Apple targets passed cross-target lint. [Native verification](https://github.com/jihuisoftware/orange-streaming/actions/runs/53043995556) and real viewer and hardware trials remain open.


## 2027-01-01 · Operator context and response latency (0.2.193 development preview)

[Source 671028d0](https://github.com/jihuisoftware/orange-streaming/commit/671028d0e77b7d1b4e6851af5f22062fa1543d58) · [Operator guide](answer-history.md) · [Measurements](evidence/windows-answer-history-0.2.193.json)

The studio and Windows rooms can reference one to six prior exchanges for local text and voice questions. Six remains the default. Changing the setting preserves stored history, resets timing windows and invalidates stale requests. The model and catalogue see the same subset. Independent questions stay isolated.

On the same 30 distinct short text prompts with the local model, P50 fell from 5,705 to 2,975 ms and P95 from 6,003 to 3,351 ms at two turns. The median for turns 8–16 fell from 5,911 to 2,976 ms. Twelve answers in the shorter series still exceeded three seconds. The six-turn run came first. These measurements do not establish the warmed voice target.

The product follow-up, viewer isolation, memory clearing and nine local voice scenarios passed. The workspace passed 1,451 tests with 484 skipped. All 45 Node tests and strict lint on Windows and both Apple targets passed.

The [earlier hosted workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/53029923741) passed all six jobs at 28126a8b, including MSI rollback and reopening both Mac edits on Windows. [Recorded steps](evidence/native-runtime-0.2.192.json) · [New preview workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/53040939026)


## 2027-01-01 · Presenter answer timing (0.2.193 development preview)

[Source 5a4984b2](https://github.com/jihuisoftware/orange-streaming/commit/5a4984b23382dbe17e3e58d1566540a57c8ae306) · [Operator guide](question-timing.md) · [Trial measurements](evidence/windows-question-timing-0.2.193.json) · [Independent checks](../tools/test-support/question-timing.mjs)

The studio and Windows rooms show separate timing windows for text submissions and automatic voice releases. Reviewed answers separate draft generation, approval and synthesis startup. The latest 30 direct audible answers per input and model determine P50 and P95. Clearing memory resets both windows.

Windows recorded 180 direct and six reviewed typed answers in two runs with three built-in presenters. Every reported onset had nearby decoded speech. Repeated IDs did not change the result. Without a concurrent build, direct text P95 was 5,439 ms for orange-duck, 1,183 ms for studio-fox and 1,194 ms for seed-san. The same short questions ran in a fixed order, so later presenters benefited from a different cache state. The first series slowed on turns 8–16 in both runs. The second run spent 5,113 ms generating the first clause of the P95 turn.

Three direct synthetic Mandarin releases reached the programme in 1,511, 1,337 and 1,133 ms. Three additional reviewed responses retained separate approval times. Recordings and local receivers stayed quiet during protected holds and carried the replies. This short sample cannot establish the warmed voice acceptance target.

The workspace passed 1,447 tests with 483 skipped in both runs. All 45 Node tests and strict lint on Windows and both Apple targets passed. Earlier microphone protection checks passed on both Mac architectures at 28126a8b. [Native verification of the new preview](https://github.com/jihuisoftware/orange-streaming/actions/runs/53038104153) is separate.


## 2027-01-01 · Windows 0.2.192 beta and offline node checks

[Source 4066587d](https://github.com/jihuisoftware/orange-streaming/commit/4066587dd627f898ade14c8f2c917896cd6161b7) · [Beta guide](windows-beta.md) · [Deployment check](node-package.md) · [Measurements and hashes](evidence/windows-beta-0.2.192.json)

The unsigned Windows x64 build produced a portable folder, desktop MSI and node ZIP. The verifier checked 11 portable files, nine node files and the final beta receipt. MSI inspection verified 11 payload hashes, the embedded guard and upgrade identity against 0.2.191. No installation was performed.

The new offline command checks an extracted node before database setup. A copied earlier worker with a rewritten manifest passed the internal consistency check but failed `--match-local` against the trusted portable build. The check also refused a same-version schema 27 manifest. Team schema 28 upgrades from 25 and 27 passed on disposable databases. Back up and upgrade off air.

The 720p25 programme ran at 25.05 fps with nine measured picture and sound pairs and no missing pairs. Both local receiver tests passed, including portrait reconnection. Three runs each passed media restart, timed microphone protection and audio continuity. The handoff trial recovered both local receivers in 1,537 ms from the request and within 3,850 ms with a simulated stalled target.

Windows passed 1,442 workspace tests with 482 skipped in both runs, plus 44 Node tests. Both Apple targets passed cross-target lint. [Native verification](https://github.com/jihuisoftware/orange-streaming/actions/runs/53034866272), real installation, device, platform and endurance trials remain open.


## 2027-01-01 · Short recording encoder delays (0.2.192 development preview)

[Source 55e649ba](https://github.com/jihuisoftware/orange-streaming/commit/55e649bad2b40e7a32a7986ce2bc99fa6308738a) · [Operator guide](recording-encoder-recovery.md#a-brief-delay-on-a-private-recording) · [Measurements](evidence/windows-file-encoder-0.2.192.json)

An active local recording with its own encoder can finish one picture within the next tick's remaining budget. The programme delivers network packets first and keeps a single 55 ms wait budget per tick. An expired request cannot feed a replacement recording. The desk reports deferred and recovered pictures separately.

At 540p25 and 540p30 a test-only 70 ms delay produced one sealed MP4 and two continuous portrait receivers. Each file and receiver decoded 109 and 131 pictures respectively, with 205 AAC packets each. Separate 630 ms stalls and codec failures still triggered keyframe recovery. The packaged worker's routing check decoded 104 pictures per layout, with a silent recording and audible stream.

Windows passed 1,437 workspace tests with 482 skipped, plus 44 Node tests. Both Apple targets passed cross-target lint. The [earlier Intel Mac trial](https://github.com/jihuisoftware/orange-streaming/actions/runs/53020529043/job/164176581883) sealed two parts after a late frame. The one-part check remains in place for [native verification](https://github.com/jihuisoftware/orange-streaming/actions/runs/53032969211).


## 2027-01-01 · Timed microphone runtime and protected reads (0.2.192 development preview)

[Source 28126a8b](https://github.com/jihuisoftware/orange-streaming/commit/28126a8bbd69eb8ffd9d5c3174c911cbc9b3a0ff) · [Operator guide](timed-microphone.md#read-the-nine-protected-blocks) · [Measurements](evidence/windows-microphone-runtime-0.2.192.json)

The microphone probe now uses the scene mixer's Tokio runtime configuration. Both have timers and the I/O driver. The Mac test also holds the packaged worker's latency-sensitive activity. The nine cumulative break counts and eight read intervals are retained in the report. The desk identifies the longest interval and the first block with another interruption.

Five Windows package trials passed at both 25 and 30 fps. Each protected block saw exactly one interruption. All 90 blocks retained the background on stream, recording and monitor. The longest interval between protected reads was 48.113 ms. Three separate continuity trials checked 288,000 programme samples without a gap or drop. Both receivers and the MP4 decoded 709 pictures in the timed routing trial.

Windows passed 1,432 workspace tests with 480 skipped and 44 Node tests. Both Apple targets passed cross-target lint. The [earlier Mac runs](https://github.com/jihuisoftware/orange-streaming/actions/runs/53020529043) failed microphone checks on both architectures. Intel also sealed two parts where the routing check requires one. The driver comparison verifies a runtime difference. Its effect on those native failures still needs [native testing](https://github.com/jihuisoftware/orange-streaming/actions/runs/53029923741).


## 2027-01-01 · Capacity during live handoffs (0.2.192 development preview)

[Source 75db4111](https://github.com/jihuisoftware/orange-streaming/commit/75db411166b94025b7cb56e5dfa76c1d57f1a628) · [Operator guide](node-transfers.md#capacity-during-a-handoff) · [Upgrade](team-upgrades.md) · [Measurements](evidence/windows-transfer-capacity-0.2.192.json)

Team schema 28 holds the target slot as the sending supervisor stops. The receiver has up to three seconds after release to claim the show using that slot and the team's existing seat. The first 0.2.192 preview and the 0.2.191 beta used schema 27. Back up and upgrade off air. The local studio requires no database change.

Two teams competed for one slot in a disposable database. One move was accepted. The overlapping request aborted and a retry could not use the committed hold. Separate upgrade trials from schemas 25 and 27 passed, including rollback on a failed final migration from the older baseline.

Two local supervisors and two receivers exercised the packaged service. Both receivers decoded video 1,531 ms after the move request. With a simulated stalled target, fallback took 3,801 and 3,802 ms from the request. These are local observations. Physical node and platform tests remain open.

Windows passed 1,430 tests and skipped 480 in the standard run. The database and handoff tests ran separately. Both Apple targets passed cross-target lint. The [earlier macOS 26 job](https://github.com/jihuisoftware/orange-streaming/actions/runs/53020529043/job/164176581935) failed two timed microphone checks. Native verification remains open.


## 2027-01-01 · Whole-show node planning (0.2.192 development preview)

[Source 991bbe69](https://github.com/jihuisoftware/orange-streaming/commit/991bbe69c18505ef830748ec8fdd7ec8e64e4210) · [Operator guide](node-maintenance.md#keep-one-node-throughout-a-show) · [Measurements](evidence/windows-node-coverage-0.2.192.json)

The read-only maintenance check can now keep each show on one alternate node for its checked span. It separates conflicting groups from unfinished searches and compares new choices with the original live suggestions. The current plan expires after 15 seconds. Team schema 27 is unchanged.

In a disposable PostgreSQL trial, all intervals had enough capacity but three of four bookings could not keep the same node throughout. The fourth retained a suggestion. Rescheduling one start to a shared boundary made all four feasible. A separate live case verified a revised suggestion. The desktop exercised the filters and the service preserved booking and lease state during inspection.

Windows passed 1,430 tests with 479 skipped. The assignment tests compared 4,096 candidate graphs with independent exhaustive search. Two local supervisors and two receivers verified a planned handoff and a fallback. These were logical nodes on one machine. [Native verification](https://github.com/jihuisoftware/orange-streaming/actions/runs/53025866701) was queued. Physical failover and long-running trials are still open.


## 2027-01-01 · Windows 0.2.191 beta and installed media checks

[Source 8662bb24](https://github.com/jihuisoftware/orange-streaming/commit/8662bb243bea5a6b61e10f9f89876c242ca21971) · [Windows packages](windows-beta.md) · [Decoder check](native-media.md#check-the-installed-decoders) · [Measurements](evidence/windows-beta-0.2.191.json)

Quick Start now checks MP4, MP3, M4A and WAV without connecting a room, playing sound or recording. On Windows all four samples decoded and restarted in each of three packaged trials. A missing scratch folder produced a storage failure and an existing report remained unchanged. The offline 720p25 recording averaged 25.03 fps with nine matched audio and video markers. The dual-output trial counted 251 pictures on each local receiver. The portrait reconnection trial retained a single landscape connection.

The unsigned MSI, portable directory and node ZIP passed package verification with team schema 27. Inspection verified 11 MSI payloads, the embedded guard and upgrade identity relative to 0.2.190. Neither MSI was installed. Windows regression passed 1,424 tests with 479 skipped. The 43 diagnostic tests and three opt-in panel trials passed. [Native verification](https://github.com/jihuisoftware/orange-streaming/actions/runs/53023081140) was queued. Physical devices, live platforms, real installation and Mac operation remain open.


## 2027-01-01 · Preserve fresh speech after unlock (0.2.191 development preview)

[Source b64d90a6](https://github.com/jihuisoftware/orange-streaming/commit/b64d90a6acbf22e6150238fc1aa3fcafdb29ca1b) · [Operator guide](timed-microphone.md#how-the-reader-handles-a-burst-after-release) · [Measurements](evidence/windows-microphone-refill-0.2.191.json)

A subscriber can now wait for the first scheduled mix after a healthy microphone flush. A test with 7,200 fresh samples followed by 960 lost the first 480 before the change. Both host reserve policies now preserve all 8,160 in order at both rates. A second flush discards the pending packet. Actual timeout loss still breaks the authorization.

The microphone check now uses the programme clock and records pressure, scheduling and delivery counters on failure. Six Windows package runs covered 25 and 30 fps. Each of the twelve trials had exactly one intentional break, nine protected blocks on all buses and a successful fresh confirmation. Three separate continuity runs verified 288,000 samples without a gap or loss. Both receivers and the local recording decoded 709 frames in the timed routing test.

The earlier Mac checks reported failures at first release and after the intentional stall. The deterministic burst reproduces a local defect, but the Mac packet sequence is unknown. [Native verification](https://github.com/jihuisoftware/orange-streaming/actions/runs/53020529043) was pending. Local regression passed 1,420 tests with 479 skipped. No physical devices or external accounts were used.


## 2027-01-01 · Long Windows media paths (0.2.191 development preview)

[Source fd0bda25](https://github.com/jihuisoftware/orange-streaming/commit/fd0bda25b80e385befe88a3ece43f057637057a0) · [Operator guide](native-media.md#deep-local-folders-on-windows) · [Measurements](evidence/windows-long-paths-0.2.191.json)

The original Windows tests reproduced failures publishing images and clips and opening an existing MP4 under a deep profile. The native reader now handles those files with a byte stream. Temporary and final writes support long local destinations while the session retains the operator's directory.

All eight native media tests passed across 18 temporary directories up to 368 UTF-16 units long. No test media remained after those runs. The packaged worker recorded a single FLV in a 318-unit directory. The preview was muted, the replay retained audio, the silent highlight decoded 75 frames at zero peak and the remux and recovery copies matched in picture count and peak. Both local receivers stayed connected in the separate 25 and 30 fps trials.

The workspace passed 1,417 tests with 479 skipped. [Hosted checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/53017805230) were queued. The earlier Windows runner failure did not identify a media format or underlying cause. Its connection to the local path issue remains unknown.


## 2027-01-01 · Subscriber entry points on a prepared sweep (0.2.191 development preview)

[Source 462f148d](https://github.com/jihuisoftware/orange-streaming/commit/462f148dee70ba6a6a2aa3e05543cfa51ac6297a) · [Encoding guide](static-encoding.md#joining-a-prepared-moving-opening) · [Measurements](evidence/windows-prepared-joins-0.2.191.json)

A concurrent Mac encoder can now prepare two verified keyframes in a moving opening. While every render still matches, a subscriber waits at most 12 programme ticks at 25 fps or 14 at 30 fps. Existing outputs continue along the same prediction chain. The live 55 ms deadline remains unchanged.

The Windows native encoder harness exercised the opening policy at both rates. Four independently decoded joins matched every pixel of the corresponding continuous intervals at 320 × 180. A changed cover took effect immediately. A separate Windows release trial switched and resumed destinations during a single 385-frame recording. FFmpeg decoded five files. The preflight exercise decoded 105 local and 105 remote pictures with the expected audio routing.

[Native verification](https://github.com/jihuisoftware/orange-streaming/actions/runs/53014000212) was queued. The previous Intel Mac timing sample recorded a late submission and a split without identifying the triggering frame. Live movie encoding still needs separate verification. Windows run 257 reported a media preparation failure. Eight parallel local repetitions passed. [Additional diagnostics](https://github.com/jihuisoftware/orange-streaming/commit/64d044f79a81252ed7b8c596a7dc3a54eae8c7f6) identify the format, category and elapsed time if it recurs.


## 2027-01-01 · Packaged microphone protection check (0.2.191 development preview)

[Source db26cea4](https://github.com/jihuisoftware/orange-streaming/commit/db26cea45e9c8f2552dc88e52935ab90394aa472) · [Operator guide](timed-microphone.md#check-the-packaged-microphone-lock) · [Measurements](evidence/windows-microphone-check-0.2.191.json)

The independent studio offers a synthetic check of the timed microphone lock from the toolbar or with `--check-microphone`. It uses a separate media process. A failed check reports the last stage reached. The original audio sharing check remains available separately.

The Windows package passed three rounds at both frame rates. In each case the first nine blocks after a deliberate interruption contained only background sound on all three buses. The old confirmation failed and a new one restored the counter. All six sources released. The CLI refused to overwrite an existing report and failed when its worker was missing. A separate timed-mix trial decoded 710 frames on each local receiver and the recording.

Both Apple targets passed compile checks. [Native execution](https://github.com/jihuisoftware/orange-streaming/actions/runs/53011370163) was queued. In the earlier workflow 252 the timed check passed on Intel Mac and failed on Apple Silicon. The public Apple Silicon annotation gave no assertion. Intel also reported separate single-part recording failures in deferred publishing and audio preflight. Those need native follow-up.


## 2027-01-01 · Silent MP4 highlights during live recording (0.2.191 development preview)

[Source f2bd6361](https://github.com/jihuisoftware/orange-streaming/commit/f2bd63615d7876f6b212fcdb4bea3bb6fe614111) · [Live review](instant-replay.md#review-a-saved-replay-during-the-show) · [Archive](recording-highlights.md#silent-copies) · [Measurements](evidence/windows-silent-highlights-0.2.191.json)

The live preview saves a silent excerpt of the selected replay even if a newer one has arrived. Archived recordings also offer a silent copy. Standard archive exports keep their original audio. A silent clip retains every visible detail of the recording, including any picture behind omitted overlays.

On Windows, both local receivers stayed connected and decoded 195 frames each at 25 fps and 228 each at 30 fps. The recordings retained their private tone. The first replay in each trial produced 91 and 110 silent frames respectively. Across five separate media cases all 940,032 decoded audio samples were zero. Video hashes and timing matched the original excerpts. Reimported clips played silently as scene layers, including two reordered stereo sources with an 80 ms delay before the first picture.

The live check now runs in the Windows workflow. The first workflow definition missed the script key. [The corrected run](https://github.com/jihuisoftware/orange-streaming/actions/runs/53008706756) was queued at verification. The local workspace passed 1,404 tests with 477 skipped. The live, archive and media trials ran separately. Physical devices, real channels and native Mac playback remain open.


## 2027-01-01 · Shared audio recovery after overflow (0.2.191 development preview)

[Source e08560c6](https://github.com/jihuisoftware/orange-streaming/commit/e08560c6ee60b306b9b2a16a989486706cab6100) · [Operator guide](timed-microphone.md#recovering-from-an-audio-interruption) · [Measurements](evidence/windows-audio-recovery-0.2.191.json)

An established shared reader now discards older queued samples once after overflow. On Windows the 25 fps regression previously found 7,680 samples queued before the recovered read. It now finds 3,840, leaving the usual 40 ms after the block. The desk and session report identify the recovery share of total discarded samples.

With a synthetic microphone at both rates, each deliberate stall caused one signal break. All three buses kept only the background for nine blocks. The old authorization failed and a fresh one restored speech. Both local receivers and the recording decoded 709 frames in the timer case and 460 in the input switch case. Three separate continuity runs verified 288,000 programme samples with zero gaps or drops.

Local Windows tests passed with two threads and with the workflow defaults. Earlier hosted failures in Intel Mac microphone recovery and Windows workspace tests lacked a public assertion location. The new workflow reports source locations when available. [Native verification](https://github.com/jihuisoftware/orange-streaming/actions/runs/53005722415) remains pending. No physical devices or external channels were used.


## 2027-01-01 · Moderation after a lost YouTube page (0.2.191 development preview)

[Source b35de25f](https://github.com/jihuisoftware/orange-streaming/commit/b35de25f3ea529d7a1a6bad386ee2bdf0bb9519e) · [Operator guide](comment-recovery.md) · [Measurements](evidence/windows-chat-recovery-0.2.191.json)

An intact retry can retain the draft and queue. When the page cursor is lost, the affected source withdraws its unfinished selections. A pending question must match both message and account on the first replacement page to return. Reconfirmed rows receive new local IDs and keep the original age. An earlier hold remains binding. Team schema 27 is unchanged.

With synthetic comments, the studio rejected the stale review and played the next approved line. Both local receivers and the recording decoded 178 frames with zero audio peak before approval. On disposable PostgreSQL the team trial redacted four pending rows and blocked stale approval, reassigned accounts and late replay. A second exercise retained all 24 withdrawal receipts, including a cursor loss during speech. Each receiver decoded 1,380 pictures and the same connection remained open.

Windows passed 1,399 workspace tests with 477 ignored, five additional desktop cases, two database cases and 29 diagnostic checks. Strict Clippy passed on Windows and both Apple targets. The unsigned preview is at `target/portable-0.2.191-chat-recovery`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/53003056835) was pending. Real channel moderation and Mac execution remain open.


## 2027-01-01 · Local comment withdrawal and desk loss (0.2.191 development preview)

[Source 7780baaa](https://github.com/jihuisoftware/orange-streaming/commit/7780baaa4d29c64975110e1d295988ad198a9a77) · [Operator guide](comment-watch.md) · [Measurements](evidence/windows-comment-watch-0.2.191.json)

Matching studio and room desks renew a local spoken selection while they continue observing the original source. The worker cancels the selection after five seconds without renewal. Explicit withdrawal remains available. The desk shows the stop reason and distinguishes a pending stop from an acknowledged local programme block. Earlier clients retain the original withdrawal behaviour.

A synthetic review stayed active for 5,744 ms. The worker rejected five invalid renewals. When desk polling stopped during speech, the worker cancelled the answer and rejected a late renewal. The recording and loopback receiver both reached a peak of 14,337 and ended with a silent half-second. Publishing stayed connected.

The initial room fixture paused the controller during playback and timed out. It now polls until the operator finishes the answer. The model fixture was rerun with its local test switch enabled. All seven additional cases passed, including manual drafting, model draft takeover, removal, local mute, source loss and recording-only rehearsal. No external channel was used.

Windows passed 1,397 workspace tests with 476 ignored. Strict Clippy passed on Windows and both Apple targets. The unsigned preview is at `target/portable-0.2.191-comment-watch`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/53000425252) was pending. Platform moderation delivery, audience playback and Mac execution remain open.


## 2027-01-01 · Presenter interruption and takeover (0.2.191 development preview)

[Source c81f1ceb](https://github.com/jihuisoftware/orange-streaming/commit/c81f1ceba2430b4368fca8898f20553958a53380) · [Operator guide](interruptions.md) · [Measurements](evidence/windows-interruptions-0.2.191.json)

A stop now survives immediate operator replacement and missed encoder submissions. The next line waits until the old voice has stopped on at least one output. Repeated stops preserve the original clock. A hard takeover suppresses the fade and retains a pending team withdrawal. The desk shows P50 and P95 for up to 30 recent voiced operator interruptions.

Windows speech synthesis initially failed inside the sandbox. With the installed Mandarin voice, 30 interruptions per rate measured local P95 of 48.634 ms at 25 fps and 46.530 ms at 30 fps. The live percentiles matched the stop receipts. The 30 takeover cases measured a worker P95 of 48 ms and controller P95 of 60 ms. Both local receivers and the file decoded 944 frames each. The separate PostgreSQL trial retained all 23 withdrawal receipts, including 20 operator withdrawals with a request-to-encoded P95 of 115 ms.

Windows passed 1,395 workspace tests with 475 ignored, five additional cases and 29 diagnostic tests. Strict Clippy passed on Windows and both Apple targets. The unsigned preview is at `target/portable-0.2.191-interruptions`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52997278948) was pending. Real microphone, platform and Mac measurements remain open.


## 2026-12-31 · Windows 0.2.190 beta and short static visits

[Source bd3a4b5c](https://github.com/jihuisoftware/orange-streaming/commit/bd3a4b5c0b33987812e60ed7502395c5a7ec5672) · [Windows packages](windows-beta.md) · [Encoding policy](static-encoding.md#one-second-slides-between-clock-boundaries) · [Measurements and hashes](evidence/windows-beta-0.2.190.json)

The unsigned portable folder, desktop MSI and node ZIP passed verification. Two checks inspected the installer contents and upgrade identifiers against 0.2.189 without installing. Team schema 27 is unchanged. The desktop recorded 10.069 seconds at 25.03 fps in the synthetic 720p trial. All nine Windows playlist scenarios passed with two local receivers and a recording. The largest scheduled delay was 21 ms.

An [earlier Intel Mac job](https://github.com/jihuisoftware/orange-streaming/actions/runs/52979792687/job/164043236782) skipped one frame during a playlist trial. Peak encoder time was 76,251 µs, including 74,031 µs in submission. The Mac path can now learn a full second of identical pixels across a clock boundary using two independent IDRs. A first visit can still run late. The shared wait limit remains 55 ms.

Six decoder tests passed at 25 and 30 fps. With four off-boundary slide visits, the Windows codec harness reused 80 of 130 pictures and 95 of 155 respectively. This verifies packet order and pixels. Windows production encoding is unchanged. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52994716713) was pending. Both Mac architectures still need native timing checks.

The Windows workspace passed 1,391 tests with 474 ignored. All 29 diagnostic tests passed. Strict Clippy passed on Windows and both Apple targets. Live platform, physical hardware, endurance and signed installation checks remain open.


## 2026-12-31 · Timed microphone recovery (0.2.190 development preview)

[Source edd4ad0b](https://github.com/jihuisoftware/orange-streaming/commit/edd4ad0b5a1f241ab0dcc1083ed7f9d6c3421644) · [Operator guide](timed-microphone.md#recovering-from-an-audio-interruption) · [Measurements](evidence/windows-mic-recovery-0.2.190.json)

The media worker ends a timed microphone release on signal loss even if the shared capture process remains connected. The desk invalidates the old confirmation. Per-input status and session clock summaries distinguish interruptions from reconnects. A normal unlock flush preserves the release. An ordinary untimed release can still resume automatically.

With a generated source, the stalled reader lost samples and resumed on the same connection. The first resumed block and eight more contained only the background on all three buses. The old confirmation was rejected and a new one worked. A separate trial decoded 711 frames each on the two local receivers and in the recording. The first release ran for five seconds. A mix edit ended the second release after one second. Three packaged audio checks verified 96,000 samples each with zero programme gaps or drops.

Windows passed 1,388 workspace tests with 473 ignored, 29 diagnostic tests and four additional worker cases. The first combined invocation hit the recording fixtures' process-wide monitor guard. Both affected cases passed in separate processes. Strict Clippy passed on Windows and both Apple targets. The unsigned preview is at `target/portable-0.2.190-mic-recovery`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52991922442) was pending. Real devices, Mac playback and external channels remain open.


## 2026-12-31 · Hidden audio and monitor verification (0.2.190 development preview)

[Source b3382b28](https://github.com/jihuisoftware/orange-streaming/commit/b3382b28fafcf9cce8b421ac2d6c47cb43f373de) · [Operator guide](sound-desk.md#开播前核对声音去向) · [Measurements](evidence/windows-audio-review-0.2.190.json)

Opening checks identify video audio left in a clean recording and presenter speech on a layout without a visible character. Each warning follows that output's actual send. Tests covered a clean overlay, a disabled recording send, a transparent portrait host, presenter routing and visual-only mode.

The packaged Windows worker passed both native route cases. Preflight opened no publishing connections. The local recording and loopback receiver each decoded 105 pictures. The landscape recording was silent with nine flash changes. The portrait hid the clip and its audio peaked at 4,191. The dedicated monitor delivered 144,000 continuous samples in 75 blocks with a peak of 4,163. No playback device was opened.

The [earlier Mac step](https://github.com/jihuisoftware/orange-streaming/actions/runs/52979792687/job/164043237054) omitted the Cargo test subcommand. The command rejected the target argument before running either case. A regression check now compares both platforms' commands and filters. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52989364309) was pending when checked. Actual Mac routing and device behaviour still require verification.

Windows passed 1,384 workspace tests with 472 ignored. All 29 diagnostic tests passed. Strict Clippy passed on Windows and both Apple targets. The unsigned Windows preview is at `target/portable-0.2.190-audio-review`.


## 2026-12-31 · Window recovery and delayed pictures (0.2.190 development preview)

[Source 6124b80e](https://github.com/jihuisoftware/orange-streaming/commit/6124b80e4ae2130015a1afdbc1b19b71c08e136a) · [Operator guide](native-capture.md#short-interruptions-and-delayed-layers) · [Measurements](evidence/windows-window-recovery-0.2.190.json)

A capture interruption between two pulls now clears old picture history for each scene reader. Raw inspection can check the new dimensions independently. Windows watches the selected window's extent while waiting for the capture API. Mac can retire a hidden window's stream and reopen it after the same window returns, provided its identity remains available throughout the checks.

Five of the first thirteen Windows cases failed. The test window now acknowledges painting, and live control tests confirm actual colour changes before recording or uncovering the source. The prearmed privacy test still starts cold. One early resize trial saw only 12 silent blocks in a 28-block monitor sample. With earlier invalidation, a 400 × 225 window resizing to 450 × 275 yielded 28 silent blocks. The size mismatch was observed after 527 ms, including polling. Both receivers and the recording decoded 135 frames each. Manual return remained necessary.

All 13 dedicated window tests passed together on the final build. A 400 ms delay measured 10 frames at 25 fps and 12 at 30 fps. The workspace passed 1,382 tests with 472 ignored. Strict Clippy passed on Windows and both Apple targets. The unsigned Windows preview is at `target/portable-0.2.190-window-recovery`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52987330281) was pending. Physical devices, real channels and native Mac capture remain open.


## 2026-12-31 · Mac monitor device selection (0.2.190 development preview)

[Source dff4ff05](https://github.com/jihuisoftware/orange-streaming/commit/dff4ff055342d046d116b36fc2a6e69c21119bb5) · [Operator guide and native test](sound-desk.md#select-a-playback-device-on-mac) · [Windows measurements](evidence/windows-mac-monitor-0.2.190.json)

The Mac studio can select an output for its monitor. The setting lasts until the output panel closes. The playback unit is checked before each write. Selection tests covered duplicate labels, a recycled device number, a missing default and failed or empty refreshes. The native device check uses a separate opt-in test with silent samples.

Windows passed 1,380 workspace tests with 472 ignored. Two additional desktop tests used the packaged Windows worker and an in-memory playback clock. The 25 fps recording decoded 283 frames. The 30 fps recording and portrait loopback each decoded 340 frames with matching audio peaks across all five monitoring stages. Switching between stream and clean recording required explicit restart and preserved the mix. The Windows portable preview is at `target/portable-0.2.190-mac-monitor`. The signed release and actual device tests remain open.

Strict Clippy passed on Windows and both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52982066410) was pending when checked. The [earlier run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52969810728) passed Windows, Intel Mac and the return of the Intel edit. The Apple Silicon job was cancelled and the return check failed to download its artifact. Mac playback routing and physical device recovery remain unverified.


## 2026-12-31 · Windows 0.2.189 beta and sound checks after takeover

[Source 911a6e35](https://github.com/jihuisoftware/orange-streaming/commit/911a6e35aa361792f9895b7f39a8df5faf954a06) · [Windows packages](windows-beta.md) · [Operator guide](recovery.md) · [Measurements and hashes](evidence/windows-beta-0.2.189.json)

The unsigned portable folder, desktop MSI and node ZIP passed verification. Both MSI inspection tests passed against the 0.2.188 baseline without installing. The desktop recorded 10.069 seconds at 25.01 fps in the synthetic 720p check. Team services require [schema 27](team-upgrades.md). Back up the database and route files before upgrading. Personal studios need no migration.

For workers reporting both clocks, confirming a recovery with sound now requires a recent audio write on the same connection. The server rechecks the packet ages including report delay. The desk clears a stale selection and lets the operator save what they actually observed. Legacy workers retain the video check with a warning. Ordinary reports never confirm a takeover.

Two local receivers decoded the protective picture 1,118 ms after the planned transfer request and 3,877 ms after the fallback request. The recovered workers reported recent audio packets on both outputs. Decoded PCM was silent and the controlled observations correctly reported no sound. Synthetic cases covered delayed and malformed audio. Three additional PostgreSQL tests passed, including schema 25 and 26 upgrades.

The workspace passed 1,377 tests with 472 ignored. Strict Clippy passed on Windows and both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52979792687) was pending when checked. Clean installation, signing, real platforms, independent physical nodes, endurance and Mac acceptance remain open.


## 2026-12-31 · Independent opening preparation for mixed layouts (0.2.189 development preview)

[Source 493e3d93](https://github.com/jihuisoftware/orange-streaming/commit/493e3d93ce2f41b57f412d7faf7bb47c156722ae) · [Operator guide](static-encoding.md#preparing-an-opening-before-the-programme-clock-starts) · [Measurements](evidence/windows-layout-opening-0.2.189.json)

Concurrent Mac outputs now consider the visible layers of each composition independently. An eligible static view renders once and encodes its full opening group. Live motion on another canvas stays on the programme clock. The [earlier Intel job](https://github.com/jihuisoftware/orange-streaming/actions/runs/52959955820/job/163975487266) passed nine playlist and seven timer cases. It skipped one frame in storage isolation and had an unlocalized audio preflight failure. The new route checks include bounded stage and codec diagnostics.

At 25 and 30 fps, the Windows codec harness decoded all three views, with 30 and 35 pictures per view respectively. Only the portrait and clean lanes used the prepared opening. The packaged Windows worker and local receiver each decoded 104 pictures in the routing check. The silent landscape retained nine flash changes. The portrait hid the movie and retained its audio. Both storage receivers decoded 410 frames without retries.

The workspace passed 1,375 tests with 472 ignored. Eight additional codec and packaged tests and 22 diagnostic parser tests passed. Strict Clippy passed on Windows and both Apple targets. The preview is at `target/portable-0.2.189-layout-opening`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52976653745) was pending when checked. Mac runtime behaviour and resolution of the previous Intel failures remain open.

## 2026-12-31 · Team audio delivery alerts (0.2.189 development preview)

[Source 28865ceb](https://github.com/jihuisoftware/orange-streaming/commit/28865ceb0f8b494122aef515c11adcc083eb3692) · [Operator guide](team-audio-alerts.md) · [Upgrade procedure](team-upgrades.md) · [Measurements](evidence/windows-team-audio-0.2.189.json)

Team playout reports separate packet ages for each destination. The sampler records audio delivery incidents independently of video. The team wall shows unresolved counts for the active generation. The console, inbox and redacted CSV review distinguish audio and video. The local unsigned Windows preview is at `target/portable-0.2.189-team-audio`.

**Team services require schema 27.** Stop older services and nodes and back up the database and route files before upgrading. The personal studio and local rooms do not require a PostgreSQL migration. The previous Windows MSI remains unchanged.

Temporary PostgreSQL upgrades from schemas 25 and 26 passed. Four bookings and a previously acknowledged incident survived the maintenance test. Both real loopback destinations reported their track clocks. Controlled node readings verified that video recovery, an old report and a malformed audio age could not clear an audio incident. Tests also covered stale telemetry, the three-second boundary, a second incident, cross-team access, four receivers and local node handoff.

The workspace passed 1,373 tests with 471 ignored. Three additional database cases passed, including four desktop fixtures. Strict Clippy passed on Windows and both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52973472667) was pending when checked. Platform, physical node, endurance and Mac acceptance remain open.

## 2026-12-31 · Audio and picture warnings across local rooms (0.2.188 development preview)

[Source c51f1144](https://github.com/jihuisoftware/orange-streaming/commit/c51f1144d115993324d57a79e2dccf0f893be04a) · [Operator guide](room-multiview.md#find-a-missing-track-or-an-active-warning) · [Measurements](evidence/windows-room-health-0.2.188.json)

The Windows overview checks audio and video packet ages separately. It also shows current silence, black picture and still picture incidents for the checks enabled in each local console. An operator can acknowledge one incident without changing the programme. The desk verifies the room, session, watch revision and incident before submitting the acknowledgement.

The local RTMP trials identified a video interruption of about 3.68 seconds and an audio interruption of about 3.52 seconds in both the MP4 and FLV cases. Each recovered on its existing connection. In a separate scene test, five content warnings appeared while both destinations kept receiving packets. Two acknowledgements affected only the chosen warnings. Recording pause left three warnings. On resume the old incident could no longer be acknowledged. Standby cleared the display.

The workspace passed 1,373 tests with 471 ignored. Six additional tests passed with the packaged worker. Strict Clippy passed on Windows and both Apple targets. The preview is at `target/portable-0.2.188-room-health`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52969810728) was pending when checked. Physical devices, platform playback and long broadcasts remain open.

## 2026-12-31 · Protect private recording pictures in the Windows overview (0.2.188 development preview)

[Source 644e309c](https://github.com/jihuisoftware/orange-streaming/commit/644e309c0fac16e11314681c0d201038fd0d4c03) · [Operator guide](room-multiview.md#protect-a-clean-only-layout) · [Measurements](evidence/windows-room-privacy-0.2.188.json)

Only the full room desk can inspect a clean-only canvas. The wall hides old thumbnails during mask changes and checks the sample of the last placement, layer, seek, cover or scene update. A legacy worker can provide status without a picture. On a single render tick, preview and listening routes can share one JPEG while keeping their PCM blocks independent.

After the full desk loaded the private portrait image, the wall showed the public landscape only. Of 16 polls after masking, four returned no picture and twelve returned a current masked picture. FFmpeg verified 32 frames before and 26 after the mask in each output. The recording stayed green while the public output changed from red to black. The two-room trial kept all four connections. The studio also passed comparison and playback checks with a simulated audio sink.

The workspace passed 1,369 tests with 470 ignored. Five additional tests passed with the packaged worker. Strict Clippy passed on Windows and both Apple targets. The local preview is at `target/portable-0.2.188-room-privacy`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52967248949) was pending when checked. Physical devices and real platform playback remain open.

## 2026-12-31 · Multiple chat phrases for one reviewed response (0.2.188 development preview)

[Source 077efc90](https://github.com/jihuisoftware/orange-streaming/commit/077efc903338908167f1cd8a3cdb625e5a9c6462) · [Operator guide](keyword-replies.md#add-more-ways-to-request-a-card) · [Sample](../assets/templates/PetStreet.orange-keywords) · [Measurements](evidence/windows-chat-phrases-0.2.188.json)

The studio and Windows rooms now accept up to five extra phrases per saved title. Test a message locally before authorizing responses. Portable lists identify exact cards and carry no audience data or permissions. Import requires confirmation and clears the previous source and gesture choices. Every selected response still needs review.

The example has fourteen triggers for four Pet Street cards. A Windows room used an alternate phrase after reviewing all four pages. In the studio, a scrolling response and a fixed response appeared in both local receivers and the MP4. Each decoded file contained 305 frames. Deletion and source loss withdrew the replies with no retries or skips. A separate alias triggered a 2D greeting. GLB withdrawal and VRM blinking also passed.

The workspace passed 1,363 tests with 469 ignored. Five additional tests passed with the packaged workers. Strict Clippy passed on Windows and both Apple targets. The preview is at `target/portable-0.2.188-chat-phrases`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52964396783) was pending when checked. Live accounts, the native file dialog and Mac runtime checks remain open.

## 2026-12-31 · Prepare concurrent Mac opening pictures (0.2.188 development preview)

[Source 75f852f2](https://github.com/jihuisoftware/orange-streaming/commit/75f852f2e65682d8ac03e38f90cae2b960954d14) · [Operator guide](static-encoding.md#preparing-an-opening-before-the-programme-clock-starts) · [Measurements](evidence/windows-opening-preparation-0.2.188.json)

In the [previous Intel job](https://github.com/jihuisoftware/orange-streaming/actions/runs/52950935197/job/163946705906), the slowest 30 fps playlist frame spent 359,836 µs in VideoToolbox submission. The storage and scheduled recording checks also reported skips. Windows, Apple silicon and both scene returns to Windows passed that revision. The slow frames were not localized to opening time. The new Mac path moves eligible first-second encoding ahead of the clock while retaining the 55 ms live deadline. It still checks every frame before reuse.

In the Windows codec harness, two separate 720p compositions took 168 ms at 25 fps and 229 ms at 30 fps to prepare together. Each returned 30 and 35 frames respectively with zero remaining wait budget. The public overlay, moving clean picture and emergency cover matched on every decoded frame. The regular Windows worker kept its existing encoding path. Six playlist trials, the detached recording start and the storage reserve test passed. The local preview is at `target/portable-0.2.188-opening-preparation`.

The workspace passed 1,358 tests with 469 ignored. Nine additional codec and packaged tests and 20 diagnostic parser tests passed. Strict Clippy passed on Windows and both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52962305315) was pending when checked. Intel recovery and Mac startup cost remain unverified.

## 2026-12-31 · Full-size live programme stills (0.2.188 development preview)

[Source 6b978558](https://github.com/jihuisoftware/orange-streaming/commit/6b97855815d8c5649e6859118317efbc06faa5d0) · [Operator guide](live-stills.md) · [Measurements](evidence/windows-live-stills-0.2.188.json)

Capture the next landscape or portrait frame from the independent studio or a Windows room. Review the full composition before saving a new PNG. A shared canvas retains its public overlays. A clean-only canvas cannot supply a still. New privacy settings invalidate an open review. The Windows preview is at `target/portable-0.2.188-live-stills`.

Both receivers and the clean recording preserved their connections or recording run across captures at 25 and 30 fps. Independent FFmpeg decoding matched all 9,792,000 pixels in nine PNGs, including 240 masked columns in a 960 × 540 image and 270 in a 1080 × 1920 image. The worker rejected outdated session and mask requests, standby and an unavailable portrait output. The archived recording check also matched the selected frames.

The workspace passed 1,354 tests with 468 ignored. Five additional tests passed with the packaged worker. Strict Clippy passed on Windows and both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52959955820) was pending when checked. Physical devices, the native save dialog, platform playback and native Mac execution remain open.

## 2026-12-31 · Independent microphone and presenter EQ (0.2.188 development preview)

[Source 246a573e](https://github.com/jihuisoftware/orange-streaming/commit/246a573e7d2516953c7ba1a447bf4810170b1cc9) · [Operator guide](speech-eq.md) · [Measurements](evidence/windows-speech-eq-0.2.188.json)

Both desks offer independent 160 Hz, 1.6 kHz and 6.4 kHz controls with clear, warm and flat presets. Each channel starts off. The audio mixer blends live edits over 5 ms, processes each send separately and clears filter history on mute. The local Windows preview is at `target/portable-0.2.188-speech-eq`.

In rehearsal a 9 dB cut at 160 Hz on the microphone changed the 440 Hz test amplitude from a nominal 4,096 to 3,349. The system tone stayed at 4,096. The packaged worker delivered 126 frames at 25 fps and 152 frames at 30 fps to each receiver and the recording. Removing presenter speech only from the recording reduced all three measured tones there to zero. Both streams and the monitor kept the high boost without a new voice turn or a reconnect.

The workspace passed 1,350 tests with 465 ignored. Three additional packaged tests passed for EQ, compression and backup voice with takeover. Strict Clippy passed on Windows and both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52956620764) was pending when checked. Physical devices and platform playback remain open.

## 2026-12-31 · Preserve external relay openings (0.2.188 development preview)

[Source f7d7adb6](https://github.com/jihuisoftware/orange-streaming/commit/f7d7adb6c539ad752046edec08fbfe3d84b8fa6f) · [Operator guide](relay-start.md) · [Measurements](evidence/windows-relay-opening-0.2.188.json)

Each enabled destination can hold up to a second of encoded input during its own handshake. The queue begins at a validated keyframe. Disabling a destination or ending an attempt discards its pending pictures. The desk reports the retained picture count and age.

In the short handshake trial both Windows loopback receivers got all 110 video and 207 AAC packets. Each payload matched the local recording. During expiry, reactivation and retry the affected output began at frame 75 while the other kept all 110. Repeating the recording backup test produced 260 network frames from frame zero. The previous run had received 185 starting at frame 75. The local preview is at `target/portable-0.2.188-relay-opening`.

The workspace passed 1,343 tests with 464 ignored. Thirteen additional tests passed with the packaged worker, including a signed RTMPS rerun with native Windows identity access. Strict Clippy passed on Windows and both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52953702627) was pending when checked. The [earlier Intel Mac run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52941575181/job/163914172621) passed all seven receiver timer cases and storage isolation, then reported 13 skipped frames in the 30 fps playlist test. That build predates the returning-scene optimization. The Apple silicon job was cancelled. Native Mac and live platform checks remain open.

## 2026-12-31 · Faster recording recovery and gap reporting (0.2.188 development preview)

[Source 286aa67f](https://github.com/jihuisoftware/orange-streaming/commit/286aa67f37640ecc3e436cf43750927c9d9d9892) · [Recovery measurements](recording-relocation.md#check-a-storage-interruption) · [Windows results](evidence/windows-backup-timing-0.2.188.json)

A generated feed requests one keyframe from its recording encoder after a storage fault. The desk and redacted session history report keyframe and audio wait times, discarded video packets and the interval between video timestamps. A regression reproduced a video-only backup being marked recovered by audio from a later segment. The writer now stops that attempt before opening another file.

A Windows MP4 lock test measured 45 ms to a keyframe and 75 ms to recovery while both local receivers remained connected. Recording with the desk closed took 45 ms and 122 ms respectively. Both had a 40 ms video interval at 25 fps. A separate external relay waited 2,965 ms for the next upstream keyframe. The recorder skipped 74 video packets. The network receiver remained continuous and all 35 backup video packets matched its stream.

The workspace passed 1,338 tests with 463 ignored. Nine additional Rust tests and 24 Node tests passed. Strict Clippy passed on Windows and both Apple targets. The local preview is at `target/portable-0.2.188-backup-timing`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52950935197) was queued when checked. The tests used synthetic inputs and separate directories on one drive. Real storage devices, public platforms and native Mac recovery remain open.

## 2026-12-31 · Backup recording after a storage fault (0.2.188 development preview)

[Source 58faa8a9](https://github.com/jihuisoftware/orange-streaming/commit/58faa8a9de8253da14895b69c3f7bac0ab2527cd) · [Operator guide](recording-relocation.md#arm-a-backup-directory) · [Measurements](evidence/windows-recording-backup-0.2.188.json)

During a healthy recording the operator can approve a backup folder for one storage failure. The worker preserves the remaining original files and waits for a fresh keyframe and audio before reporting recovery. The gap remains visible in the session history. A drive that stops responding can exhaust the writer queue before returning an error.

A Windows test locked the duration field of a temporary MP4. Both RTMP receivers kept their connections and decoded 285 frames each, with ten audio and video pairs per receiver and a P95 offset of 0 ms. The worker kept the recording timer and wrote 60 frames to the backup. All three sealed parts and a recovered copy of the damaged part played locally. A separate recording-only test continued while the desktop was closed. Both directories were on the same volume.

The workspace passed 1,336 tests with 462 ignored. Ten additional Rust tests and 23 Node tests passed. Strict Clippy passed on Windows and both Apple targets. The local preview is at `target/portable-0.2.188-recording-backup`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52948075222) was queued when checked. Physical drive failure, native Mac recovery and live accounts remain open.

## 2026-12-31 · Returning scenes and mid-show subscriptions (0.2.188 development preview)

[Source 89194d8a](https://github.com/jihuisoftware/orange-streaming/commit/89194d8a5e5ecbec3df77a66edb333a707affcd9) · [Playback rules](static-encoding.md#returning-to-a-scene) · [Measurements](evidence/windows-returning-scenes-0.2.188.json)

A concurrent Mac encoder can retain one previous group of pictures and return to its keyframe after an exact match. Still slides can also serve a new subscriber between programme seconds, subject to a payload check. Motion stays on its original phase. An explicit refresh, clock gap, error or timeout discards both histories. The dashboard now distinguishes pixel preparation, submission and waiting on measured VideoToolbox frames.

The Windows codec harness decoded all 225 and 270 frames of two alternating slide sequences at 25 and 30 fps. It also decoded all 94 and 114 frames from a mid-show join. The lane served 138 and 163 frames without submitting a new encode. A separate motion test restored the sweep after a blue cover. Nine Windows playlist trials passed with the production worker, including both RTMP receivers and MP4. The preview is at `target/portable-0.2.188-returning-scenes`.

The workspace passed 1,331 tests with 460 ignored. Seven additional Rust tests and 22 Node tests passed. Strict Clippy passed on Windows and both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52944642860) was queued when checked. VideoToolbox performance, the earlier Intel frame skips and receiver timer failures on both Mac architectures remain open.

## 2026-12-31 · Gradual mixer recall (0.2.188 development preview)

[Source 2d22fb65](https://github.com/jihuisoftware/orange-streaming/commit/2d22fb655a8d510d309dce2db493d4db822ee661) · [Operator guide](mix-memories.md#fade-between-two-mixes) · [Measurements](evidence/windows-mix-fades-0.2.188.json)

Mixer memories can now apply a 100 ms to 10 second fader change in the studio and Windows rooms. The duration belongs to a single review. A manual or scheduled scene take can use the same duration as the visual transition. Muting, closing a send or setting it to zero silences that channel immediately.

Six Windows trials combined direct recall, manual takes and scheduled takes at 25 and 30 fps. At the halfway point of a one-second fade, a newly opened stream and monitor measured 1,449 RMS. Recording rose from half level to 2,171–2,172 RMS, about three quarters of full level. Both receivers kept their connections. Six immediate control runs and three Windows room checks also passed. The local preview is at `target/portable-0.2.188-mix-fades`.

The workspace passed 1,327 tests with 459 ignored. Seven additional packaged tests covered those 15 trials. Strict Clippy passed on Windows and both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52941575181) was queued when checked. On an [earlier Intel Mac build](https://github.com/jihuisoftware/orange-streaming/actions/runs/52930859938/job/163879815973), initial recording and playlist checks reported one and five skipped frames respectively. Both Mac architectures failed the receiver timer step before per-case diagnostics were available. Device and account trials remain open.

## 2026-12-31 · Presenter reactions to approved keywords (0.2.188 development preview)

[Source 80c7ec5d](https://github.com/jihuisoftware/orange-streaming/commit/80c7ec5d770069393f376ba7c698d582f81d5ad2) · [Rehearsal guide](keyword-replies.md#let-the-presenter-react) · [Measurements](evidence/windows-keyword-actions-0.2.188.json)

Operators can assign a greeting or blink to a reviewed keyword in the independent studio and Windows rooms. Replies default to text only. Manual controls and programme cues take priority. Removing a reply cancels its own gesture. A clean recording can still show movement on an included character layer.

With simulated comments on Windows, the first matching pose followed the card trigger by 80 ms for the 2D duck and 40 ms for both the GLB and VRM. The duck's wing returned to neutral while the approved card remained visible in the decoded recording and both RTMP captures. The Windows room stopped the GLB greeting early. The VRM blink finished once during a moving ticker. The local preview is at `target/portable-0.2.188-keyword-actions`.

The workspace passed 1,322 tests with 458 ignored. Six packaged checks passed, including the speech check on rerun with the installed Windows voice. Strict Clippy passed on Windows and both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52939401854) was queued when checked. The [earlier Apple silicon build](https://github.com/jihuisoftware/orange-streaming/actions/runs/52930859938/job/163879816100) failed the same receiver timer step previously seen on Intel Mac. The newer timer diagnostics were absent in that revision. Native Mac and live provider testing remain open.

## 2026-12-31 · Recording deadlines and late encoder errors (0.2.188 development preview)

[Worker 7dc0470a](https://github.com/jihuisoftware/orange-streaming/commit/7dc0470a26ac9de914ea3d970c1ffbf92d64db69) · [Timer checks](native-playlists.md#session-and-recording-deadlines) · [Operator guide](recording-timer.md) · [Measurements](evidence/windows-timer-guards-0.2.188.json)

Three tests reproduced incorrect results before the fix. A manual stop could hide an expired countdown, an expired window could close as an operator stop and a late private AAC error could mark a stopped recording as failed. Controls now check the deadline under the recorder lock. A private encoder failure can only affect its own open run.

The Windows studio triggered a three-second recording start after 3,013 ms and a four-second stop after 4,003 ms. Both publishers kept their connections. During a separate unattended session the six-second timer elapsed after 6,010 ms. Both receivers retained 205 frames and 385 AAC packets. Every landscape video packet and both sets of audio packets matched the recording. The new gate rejected a deliberately shortened portrait capture in a separate trial.

The workspace passed 1,317 tests with 455 ignored. Another 18 packaged tests and 21 Node tests passed. Strict Clippy passed on Windows and both Apple targets. The unsigned preview is at `target/portable-0.2.188-timer-guards`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52935297632) was queued when checked. The previous Intel Mac timer failure still needs a native diagnosis. Real device, account and endurance trials remain open.

## 2026-12-31 · Instant replay with post-roll (0.2.188 development preview)

[Source eaa17eed](https://github.com/jihuisoftware/orange-streaming/commit/eaa17eed2e640825059a79a3511d16582149ada8) · [Operator guide](replay-postroll.md) · [Measurements](evidence/windows-postroll-0.2.188.json)

The studio and Windows room can reserve part of a replay window for the next few seconds. Capture follows recording timestamps, remains cancellable until writer handoff and ends on interruption. F4 still saves immediately. Cancelling a request preserves the previous replay and leaves the next clip number available.

At 25 and 30 fps the Windows studio saved 3.8 seconds before the trigger plus two more seconds across normal file splits. Each MP4 measured 5,851 ms including packet rounding. Both public receivers stayed silent while the replay retained the private tone. External H.264 trials retained contiguous video packets and stereo AAC. The local preview is at `target/portable-0.2.188-postroll`.

The workspace passed 1,313 tests with 455 ignored. Six additional packaged tests passed. Strict Clippy passed on Windows and both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52933163450) was pending when checked. The [earlier Intel Mac run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52921599040/job/163850099000) passed storage isolation and playlist tests but failed the receiver timer step. Both Windows return jobs passed. Native Mac execution of the new feature, live accounts, devices and release qualification remain open.

## 2026-12-31 · First-frame programme masks (0.2.188 development preview)

[Source d8fc92e3](https://github.com/jihuisoftware/orange-streaming/commit/d8fc92e3bcecf6baad686fca796e6169eb7fcac5) · [Setup guide](opening-masks.md) · [Measurements](evidence/windows-opening-masks-0.2.188.json)

Local scene setups can prepare independent rectangles before preflight, merge reusable layouts and save the active layout to a new file. The worker initializes the same mask state used during the show. The launch check rejects an unconfigured masked canvas. A live release leaves the next opening selection intact.

The Windows preview at `target/portable-0.2.188-opening-masks` applied masks at sample zero. Both 25 and 30 fps recordings and receivers had zero unprotected opening frames. In the staged case the receivers joined 1.68 seconds after the recording began and both first pictures were covered. All five packaged tests passed. The workspace passed 1,309 tests with 453 ignored. Strict Clippy passed for Windows and both Apple targets.

The [earlier Apple silicon run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52921599040/job/163850098989) passed the native app job. The storage check sealed all three parts with 36 sync pairs and no retries. That build predates programme masks. [Native CI for this feature](https://github.com/jihuisoftware/orange-streaming/actions/runs/52930859938) was pending when checked. Physical devices, production accounts and release qualification remain open.

## 2026-12-31 · Live programme masks (0.2.188 development preview)

[Source acc18ab4](https://github.com/jihuisoftware/orange-streaming/commit/acc18ab4abac2838e00c4e078a1c62812c69ffca) · [Operator guide](output-masks.md) · [Windows measurements](evidence/windows-output-masks-0.2.188.json)

The independent studio and Windows room share controls for up to eight fixed black rectangles per canvas. Operators can cover both layouts in one operation and confirm each removal separately. The masks survive cuts and controller handoff, cover user graphics and clean recordings, and leave attribution and standby material visible.

At 25 and 30 fps the Windows exercise decoded every frame on both RTMP receivers and the clean MP4. The landscape mask lasted 71 and 86 frames respectively, matching the 48 kHz receipts. The portrait mask remained for 100 and 122 frames. Both routes kept their connections with zero skips or retries. The local preview is at `target/portable-0.2.188-output-masks`.

The workspace passed 1,306 tests with 451 ignored. Four additional packaged regressions passed. Strict Clippy passed on Windows and for both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52928650911) was pending when checked. Hardware, accounts, native Mac operation and release qualification remain open.

## 2026-12-31 · Independent capture holds (0.2.188 development preview)

[Source bd96b5c7](https://github.com/jihuisoftware/orange-streaming/commit/bd96b5c72e52dd4036824eed9d53a748df42dc4f) · [Operator guide](capture-holds.md) · [Windows measurements](evidence/windows-capture-holds-0.2.188.json)

A local scene can freeze one capture layer while other copies and audio continue. A confirmed release starts the layer's delay again from live input. Source loss, resize, replacement, cover or standby drops the stored picture and leaves a placeholder. Each new scene visit starts without held images.

At 25 and 30 fps the packaged Windows worker held one delayed copy of a dedicated colour window for 50 and 58 frames respectively. Both RTMP receivers and a clean MP4 agreed on the release sample. The live copy kept changing and the receivers reported zero skips and retries. The local preview is at `target/portable-0.2.188-capture-holds`.

The workspace passed 1,300 tests with 450 ignored. Five additional packaged regressions passed. Strict Clippy passed on Windows and for both Apple targets. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52926218950) was pending when checked. Physical cameras, displays, native Mac capture, production accounts and release qualification remain open.

## 2026-12-31 · Reviewed keyword replies (0.2.188 development preview)

[Source 8c8bac39](https://github.com/jihuisoftware/orange-streaming/commit/8c8bac39856576e192af6c7b179aece041869c4c) · [Operator guide](keyword-replies.md) · [Windows measurements](evidence/windows-keyword-replies-0.2.188.json)

Operators can approve a set of fixed responses for one scene, choose chat inputs and limit time, interval and submissions. Exact new messages select a reviewed body. The desk skips busy intervals and stops on a connection or scene change. A worker accepts automatic replies only in a free slot with an eligible source and no speech.

The Windows workspace passed 1,295 tests with 449 ignored. Six additional packaged regressions passed. Both loopback receivers and the ordinary MP4 showed the expected cards, with withdrawal on deletion and feed loss. The Windows room exercise verified page review and explicit stop. The local preview is at `target/portable-0.2.188-keyword-replies`.

Strict Clippy passed on Windows and for both Apple targets. The tests used synthetic chat. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52924001446) was pending when checked. Real accounts, physical equipment, native Mac operation and release qualification remain open.

## 2026-12-31 · Reviewed poll announcements (0.2.188 development preview)

[Source 932d4f5f](https://github.com/jihuisoftware/orange-streaming/commit/932d4f5f6b146b1598b22e05a2873361dabc5ba6) · [Pet Street rehearsal](poll-followups.md) · [Windows measurements](evidence/windows-poll-followups-0.2.188.json)

A saved poll choice can reference an information card by content. The desk retains the original link through runoff renumbering and checks the saved card before approval. Operators can separately publish the tally, take a scene or show an announcement. The embedded Pet Street examples include four introductions and two questions. Voice approval clears when the review closes.

The Windows workspace passed 1,290 tests with 447 ignored. Five additional packaged tests passed, including the [studio speech check](https://github.com/jihuisoftware/orange-streaming/commit/9a48dde954bac3477853e4a4908f24f81811a09f). FFmpeg confirmed the approved card on the recording and both local receivers. The room test covered a tie, runoff, confirmation and expiry. The original scene-only collection passed the independent recording check. The local preview is at `target/portable-0.2.188-poll-cards`.

Strict Clippy passed for Windows and both Apple targets. The tests used simulated comments and local outputs. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52920890166) was pending when checked. Real accounts, physical equipment and release qualification remain open.

## 2026-12-31 · Exact loop reuse on concurrent Mac outputs (0.2.188 development preview)

[Source 6be93896](https://github.com/jihuisoftware/orange-streaming/commit/6be93896ba9000954d632430164d258dc36fdd08) · [Encoding guide](static-encoding.md) · [Measurements](evidence/windows-picture-reuse-0.2.188.json)

[An Intel Mac run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52906942232/job/163802713824) reported delayed encoder replies during staged publishing and storage pressure. Concurrent Mac lanes now compare a complete one-second cycle before dispatch, including small moving regions. Each exact match avoids a trip to the native codec. A changed picture after reuse requires an IDR. The 55 ms wait budget and zero-skip checks remain unchanged.

A Windows test harness exercised the shared logic with its native software codec. FFmpeg checked all 220 moving and 275 still frames at 25 and 30 fps. The moving trials reused 57 and 67 frames respectively. The Windows production path remains unchanged. A staged broadcast kept a single recording, and both storage fault cases kept the local receivers connected with zero frame skips. Separate 630 ms stall injections checked recovery.

The Windows workspace passed 1,287 tests with 445 ignored. Seven additional media tests and 14 Node checks passed. Strict Clippy passed on Windows and for both Apple targets. The Windows preview is at `target/portable-0.2.188-picture-reuse`. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52918938312) was pending when checked. Mac throughput, real full-volume recovery, hardware and account acceptance remain open.

## 2026-12-31 · Spoken live announcements (0.2.188 development preview)

[Windows source b3add4e4](https://github.com/jihuisoftware/orange-streaming/commit/b3add4e4f5388f5c26c5bdc1dfb07ed13800e0ed) · [Apple adapter 8691fbd0](https://github.com/jihuisoftware/orange-streaming/commit/8691fbd04993c91e26bc3dea00a33940ccc9c645) · [Operator guide](card-narration.md) · [Measurements](evidence/windows-card-narration-0.2.188.json)

A local scene without a presenter can read an approved timed notice or selected pages of a rotating deck. The review starts silent each time. The worker rejects voice requests for viewer content, polls, indefinite holds and lines that would overrun the card. The presenter channel carries the voice, including to a clean recording when routed there.

The Windows workspace passed 1,283 tests with 444 ignored. Six additional packaged regressions passed. Decoded audio on the MP4 and both local RTMP receivers was quiet during pause and after advance to a silent page. The Windows room test also checked withdrawal and a fresh single-card review. The preview is at `target/portable-0.2.188-card-narration`.

The Windows speech service required access outside the sandbox. Strict Clippy passed on Windows and for both Apple targets after the macOS adapter fix. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52916786155) was pending when checked. Physical devices, accounts, native Mac audio and release qualification remain open.

## 2026-12-31 · Saved scrolling cards (0.2.188 development preview)

[Source 530eb7d0](https://github.com/jihuisoftware/orange-streaming/commit/530eb7d04f214899b949362340250562597a3468) · [Operator guide](card-decks.md) · [Pet Street sample](../assets/templates/PetStreetTicker.orange-cards) · [Windows measurements](evidence/windows-saved-tickers-0.2.188.json)

The studio and Windows scene rooms can save timed announcements alongside still cards, preview the motion in both layouts and confirm a single card, a complete rotation or a delayed scene cue. Changing the direction breaks the old scene link. Existing still cards retain their serialized form. Viewer-linked questions and replies stay in the moderated live editor.

The Windows x64 workspace passed 1,279 tests with 442 ignored. Six additional packaged tests passed. Decoded 25 fps landscape and portrait streams showed both directions with no skipped frames or reconnects. The clean MP4 stayed clear. A separate room run checked two rounds, early advance, stale edits and an ordinary MP4. The portable preview is at `target/portable-0.2.188-ticker-decks`.

Strict Clippy passed on Windows and for the studio, worker, programme and sessions on both Apple targets. Both Windows binaries also passed a check with local changes present. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52914688446) was pending at the time of this check. The tests used synthetic sources and local receivers. Native Mac playback, real devices, accounts, endurance and release acceptance remain open.

## 2026-12-31 · Reviewed live tickers (0.2.188 development preview)

[Source bec1e492](https://github.com/jihuisoftware/orange-streaming/commit/bec1e4923b76c105cdd8c6d1ef86dd7083a2f3ef) · [Operator guide and previews](live-ticker.md) · [Measurements and hashes](evidence/windows-live-ticker-0.2.188.json)

- Independent studio and Windows room operators can preview and approve a scrolling announcement, approved product text, question or visual reply. The fixed title stays in place while the body crosses both layouts once. Existing source and controller checks continue to apply.
- At 25 and 30 fps, FFmpeg decoded 1,734 frames across both loopback receivers and clean recordings. The moving text crossed each layout in both directions. The recordings omitted the messages. Neither route skipped frames or retried in those trials.
- Disabling the origin route in a separate exercise removed its question while the other receiver stayed connected. The Windows room exercised preview pause, resume, a direction change and withdrawal of a simulated question. The export checks passed.
- Verified 11 portable files and the embedded scene in `target/portable-0.2.188-live-ticker/orange-streaming.exe`. A 720p25 trial recorded 10,069 ms at 25 fps. Windows workspace tests passed 1,276 with 441 ignored. Seven selected integration tests passed separately. Formatting and strict Windows Clippy passed, along with strict Clippy for the programme, desktop, session and media worker crates on both Mac targets.
- The trials used simulated comments. Native Mac timing, real chat accounts and viewer checks, equipment, endurance and installation remain open.

## 2026-12-31 · White balance and midtones (0.2.188 development preview)

[Source dcf7c5f3](https://github.com/jihuisoftware/orange-streaming/commit/dcf7c5f3ec094ecc429c89574500dd3652fbd624) · [Operator guide](white-balance.md) · [Practice scene](../assets/templates/GrayCard.orange-scene) · [Measurements and hashes](evidence/windows-white-balance-0.2.188.json)

- Each canvas can correct the selected layer's color cast and midtones. A 5 × 5 reference in the draft produces an undoable edit. Tests covered unavailable inputs, occlusion, transparent regions, chroma keys, rotated source masks, legacy settings, scene packages and asset-free layouts.
- The practice scene rendered in both orientations. Selecting the original patch with RGB (95, 135, 154) produced warmth 68 and tint 24, matching the neutral patch with RGB (128, 128, 128) at 100% midtones.
- At 25 and 30 fps the encoded trial checked 918 decoded frames across two loopback streams and a clean MP4. Maximum channel error was 4 out of 255. Both connections reported zero retries and zero skips. A separate keyed shadow and opacity regression also passed.
- Verified 11 files and the embedded sample in `target/portable-0.2.188-white-balance/orange-streaming.exe`. A separate 720p25 trial recorded 10,069 ms at 25.05 fps. The workspace passed 1,270 tests with 438 ignored. Two selected output tests passed separately. Formatting and strict Windows Clippy passed, along with strict Clippy for the programme, desktop, session and media worker crates on both Mac targets.
- [Native workflow 216](https://github.com/jihuisoftware/orange-streaming/actions/runs/52909615232) was pending at review. The earlier [Intel Mac storage trial](https://github.com/jihuisoftware/orange-streaming/actions/runs/52899672141/job/163776973963) reported one skipped frame and one late reply. Native Mac timing, physical camera and lighting trials, real platforms, endurance and installation checks remain open.

## 2026-12-31 · Fixed recording windows (0.2.188 development preview)

[Source 38ae4acc](https://github.com/jihuisoftware/orange-streaming/commit/38ae4acc0e7969c1a519c1b36b61447ecda96672) · [Operator guide](recording-windows.md) · [Measurements and hashes](evidence/windows-recording-windows-0.2.188.json)

- Studio and Windows room operators can approve local start and end times together. The worker checks the clock while waiting, skips missed starts and enforces the finish while paused or awaiting an upstream keyframe. New timer events omit the folder.
- With the studio detached, a six second window triggered 3 ms after the requested start. The closing event followed 5,999 ms later. The portrait MP4 contained 143 frames starting at a keyframe. Each RTMP receiver decoded 303 frames. Both connections stayed up with zero skips or retries.
- An idle relay produced no file after expiry and subsequently sent 80 frames to the receiver. The Windows room rejected a replacement stop timer and closed the paused second run at its approved end.
- Verified 11 files and the embedded sample in `target/portable-0.2.188-recording-window/orange-streaming.exe`. The 720p25 trial recorded 10,112 ms at 25.03 fps. Windows workspace tests passed 1,263 with 437 ignored. Sixteen selected integration tests and 13 diagnostic parser tests passed separately. Formatting and strict Clippy passed on Windows and strict Clippy passed on both Mac targets for the affected crates.
- The earlier [Apple silicon job](https://github.com/jihuisoftware/orange-streaming/actions/runs/52899672141/job/163776973977) failed the playlist single-file assertion. The annotation did not establish a cause. Future failures now include bounded recording, encoder and queue counts. [Native workflow 215](https://github.com/jihuisoftware/orange-streaming/actions/runs/52906942232) was pending at review. Mac playback and timing, device and account trials, endurance, installation and upgrade remain open.

## 2026-12-31 · Scheduled recording start (0.2.188 development preview)

[Source 57f3a3e0](https://github.com/jihuisoftware/orange-streaming/commit/57f3a3e02b4af3d8602b9feb82f51ef98a83735a) · [Operator guide](recording-start.md) · [Measurements and hashes](evidence/windows-scheduled-recording-0.2.188.json)

- Independent studio and local Windows room operators can schedule one recording while the programme runs. The desktop checks the selected folder and freezes the settings for review. The worker validates the previous run and countdown revision, rejects conflicting starts and checks the resolved directory again at expiry and before the first file.
- A three second countdown triggered after 3,006 ms with the controller detached. The portrait MP4 contained 80 frames. Both receivers decoded 180 frames, with unchanged connections, zero retries and zero skipped frames. The countdown initiates a wait for the next eligible keyframe.
- The external relay created no recording while waiting for its first upstream after expiry. The recording and receiver then decoded 81 frames each. Ending another idle session before expiry created no file. The Windows room cancelled a pending start and sealed two recording runs without replacing either connection.
- Verified 11 portable files and the embedded example in `target/portable-0.2.188-scheduled-recording/orange-streaming.exe`. A separate 720p25 trial recorded 10,069 ms at 25.04 fps. The workspace passed 1,259 tests with 434 ignored. Thirteen selected integration tests passed separately. Formatting and strict Windows Clippy passed. Both Mac targets passed strict Clippy for desktop, worker, programme and sessions.
- [Native workflow 214](https://github.com/jihuisoftware/orange-streaming/actions/runs/52904613029) was pending at review. It includes the previous Mac encoding change. Workflow 213 was superseded before it ran. Native Mac, hardware, account, endurance, installation and upgrade checks remain open.

## 2026-12-31 · Concurrent Mac video encoding (0.2.188 development preview)

[Source 0940205b](https://github.com/jihuisoftware/orange-streaming/commit/0940205bab2f2b03094e722a1d0acfb28e806e83) · [Operator guide](static-encoding.md) · [Measurements and hashes](evidence/windows-static-encoding-0.2.188.json)

- Concurrent Mac encoders request hardware acceleration and a speed preference. Each lane can reuse a complete IDR-led second for byte-identical still pictures. A changed pixel, discontinuity or explicit refresh ends reuse and requires a new IDR. The 55 ms shared deadline and zero-skip receiver assertions are unchanged.
- A Windows test harness wrapped the native H.264 codec with the same reuse logic. FFmpeg decoded all 125 frames at 25 fps and 150 frames at 30 fps. The wrapper reused 30 and 35 pictures respectively. Both first changed pictures and forced refreshes were keyframes.
- The Windows production path passed all nine playlist cases on two loopback receivers and one recording. The peak scheduled trigger delay was 41 ms. Moving bars and clean recording passed at both rates. Two 630 ms encoder-stall tests passed in separate processes. The combined test invocation hit a process-global monitor initialization conflict.
- Verified 11 files and the sample in `target/portable-0.2.188-encoder-work/orange-streaming.exe`. The workspace passed 1,256 tests with 430 ignored. Eight ignored cases passed separately, along with 12 diagnostic parser tests. Formatting, strict Windows Clippy, both Mac target checks and a build check with the local working changes passed.
- [Native workflow 213](https://github.com/jihuisoftware/orange-streaming/actions/runs/52901753681) was pending at review. The earlier Mac skips remain open until native results confirm both processor families. Compare motion quality and static reuse counts alongside the packet and timing checks.

## 2026-12-31 · Schedule scene and mix together (0.2.188 development preview)

[Source 5e879dd8](https://github.com/jihuisoftware/orange-streaming/commit/5e879dd8d5822bd1dd94687f1addb6ebdf8f2a1d) · [Operator guide](automatic-mix.md) · [Measurements and hashes](evidence/windows-automatic-mix-0.2.188.json)

- In the studio and Windows scene rooms a one-shot schedule can recall mix A or B. The worker checks for changes while waiting and at entry. A stale recall cancels the whole operation. History reports the intended slot, trigger and outcome.
- At 25 and 30 fps the first linked take occurred exactly 480,000 samples after arming with the studio disconnected. A second scheduled mix applied on an early take during a paused countdown. Frame colours on both RTMP receivers and MP4 matched the mixer boundaries. The raw monitor had the expected tone or silence on both sides of each cut.
- After pausing and resuming a trimmed clip, video and mix both changed at the expected samples of 489,600 and 484,800 in the two trials. The Windows room cancelled a stale schedule, preserved master mute on a new one and sealed the same recording.
- Verified 11 files and the embedded sample in `target/portable-0.2.188-auto-mix/orange-streaming.exe`. A separate 720p25 check recorded 10,069 ms at 25.03 fps. Windows workspace tests passed 1,251 with 429 ignored. Five selected integration tests passed separately. Formatting and strict Windows Clippy passed. Both Mac targets passed strict Clippy for the desktop, worker, programme and session crates.
- Earlier native playlist receiver checks remain open. The [Intel Mac run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52880610866/job/163719438856) reported two skipped frames at 25 fps and a peak encode time of 137,762 µs. The [Apple silicon run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52889770941/job/163745736315) reported two skipped frames at 30 fps and a peak of 90,781 µs. Both reported zero lagged packets. This revision still needs native Mac checks, real equipment and account trials, endurance, installation and upgrade validation.

## 2026-12-31 · Recall a mix on scene entry (0.2.188 development preview)

[Source b1ca6ae9](https://github.com/jihuisoftware/orange-streaming/commit/b1ca6ae91ee6553cd16fea1dd266292750c62de9) · [Operator guide](scene-mix-take.md) · [Measurements and hashes](evidence/windows-scene-mix-take-0.2.188.json)

- The independent studio and local Windows scene rooms can recall mix A or B on a reviewed, preloaded take. The worker checks sources, scene, standby, mix revision and input locks before changing either side. F9 cannot bypass the review. Ordinary takes retain their existing mix.
- At 25 and 30 fps, both loopback streams and the recording changed colour on the frames corresponding to both mix recalls. Raw monitor samples switched between silence and tone at the same boundaries. Decoded audio confirmed separate recording and stream routes after controller reattachment.
- In a Windows room the mix applied at sample 65,280 and the dissolve ended at sample 94,080. Master mute remained set. An intervening level change cancelled a stale review. The recording closed normally.
- Windows x64 portable preview · `target/portable-0.2.188-scene-mix/orange-streaming.exe`. Verified 11 files and the embedded example. A separate 720p25 check recorded 10,069 ms at 25 fps. The original installer is unchanged.
- Workspace tests passed 1,248 with 426 ignored. Seven selected integration tests passed separately. Formatting and strict Clippy passed on Windows and Clippy passed for the desktop, worker, programme and session crates on both Mac targets. Native Mac, real equipment, accounts, endurance, installation and upgrade checks remain open.

## 2026-12-31 · Protect inputs from the first frame (0.2.188 development preview)

[Source 6b6b293](https://github.com/jihuisoftware/orange-streaming/commit/6b6b2937301bbdb4b699c20f66c168b4c518c2f1) · [Operator guide](opening-inputs.md) · [Measurements and hashes](evidence/windows-opening-inputs-0.2.188.json)

- Local scene setups can start with window and display layers, cameras, microphone and system audio protected independently. The preflight audio plan reflects the locks. Scene files and saved mix levels remain unchanged.
- The Windows studio test confirmed both cover and mute events at sample zero and the same recording after reattachment. The room check reported only the selected groups. Synthetic PCM checks covered all four lock combinations across three buses.
- In the dedicated window test the first 71 frames at 25 fps and 87 frames at 30 fps were covered on each of two loopback streams and the clean MP4. No frame showed the window before release. Media audio continued through a 600 ms dissolve. Neither connection skipped frames or retried.
- Windows x64 portable preview · `target/portable-0.2.188-opening/orange-streaming.exe`. Verified all 11 files and the embedded sample. A separate 720p25 trial recorded 10,069 ms at 25.02 fps. The original installer is unchanged.
- Workspace tests passed 1,245 with 424 ignored. Five selected integration tests also passed separately. Formatting and strict Clippy passed on Windows and Clippy passed for the desktop, worker, programme and session crates on both Mac targets. Native Mac, real equipment, accounts, endurance, installation and upgrade checks remain open.

## 2026-12-31 · Independent screen and camera covers (0.2.188 development preview)

[Source cd4d013](https://github.com/jihuisoftware/orange-streaming/commit/cd4d013dcb9f6e983abbadb8d58f4c5ff613cff2) · [Operator guide](capture-curtain.md) · [Measurements and hashes](evidence/windows-capture-cover-0.2.188.json)

- Independent studio and local Windows room operators can cover windows and displays separately from cameras. The worker keeps the choice across takes and controller reattachment. Release requires a fresh confirmation. Raw capture health still drives protected standby. The desk shows the group states and local history records acknowledged changes.
- Checked the unsigned preview in `target/portable-0.2.188-capture-cover`. The studio rehearsal armed both groups, cancelled a release, reattached and restored each group without changing the session, recording run or mix.
- The dedicated Windows test window had a direct view and a copy delayed by 600 ms. During a 600 ms dissolve both RTMP receivers and the clean MP4 showed exactly 35 covered frames at 25 fps and 43 at 30 fps. FFmpeg checked all 654 decoded frames. The uncovered region and test audio continued. Neither destination skipped frames or retried.
- The packaged 720p25 trial averaged 25.04 fps with nine matched markers. The Windows suite passed 1,241 tests with 422 ignored by default. Strict Clippy passed for the Windows workspace and affected crates targeting both Mac architectures.
- [The current native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52892947823) was pending at review. In [earlier run 207](https://github.com/jihuisoftware/orange-streaming/actions/runs/52880610866), both Mac edits reopened on Windows and the Apple silicon job passed. The Intel playlist receiver reported skipped frames. Native Mac performance, physical devices, real accounts, long broadcasts and installation acceptance remain open.

## 2026-12-31 · Layer shadows and Moonlight (0.2.188 development preview)

[Source 2e60baa](https://github.com/jihuisoftware/orange-streaming/commit/2e60baacb848ee38af1ac8193d82eb0a35a34d23) · [Guide and previews](layer-shadows.md) · [Moonlight scene](../assets/templates/Moonlight.orange-scene) · [Measurements](evidence/windows-layer-shadows-0.2.188.json)

- The studio and local Windows rooms can set shadow color, opacity, softness and position per layout. Shadows follow keying, masks, borders, motion and fades. The built-in Moonlight waiting scene contains twelve editable layers. Scenes with the effect need a compatible reader.
- Verified the unsigned preview in `target/portable-0.2.188-shadows`, including the embedded template. At 25 and 30 fps, the two local RTMP receivers and clean recorder decoded 921 frames in total. Neither receiver skipped frames or retried. The clean recording excluded the overlay and its entire shadow. Separate checks covered source masking during transitions, green-screen video and three presenter assets.
- For 100 pairs of synthetic 720p compositions with a changing presenter, P95 was 3.818 ms per pair. This measures composition alone. The packaged desktop synthetic test averaged 25.03 fps with nine matched audio/video markers.
- The Windows workspace passed 1,236 tests with 420 ignored by default. Strict Clippy passed on Windows and for affected crates targeting both Mac architectures. [The current native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52889770941) was pending at review.
- On [the earlier Apple silicon job](https://github.com/jihuisoftware/orange-streaming/actions/runs/52880610866/job/163719438865), VideoToolbox selected a 420v pool. The storage trial sealed three parts with 39 matched audio/video pairs and zero retries. Nine playlist receiver cases passed with a peak scheduled delay of 25 ms. These measurements belong to revision a6e7532.

## 2026-12-31 · Portable audience poll collections (0.2.188 development preview)

[Source a6e7532](https://github.com/jihuisoftware/orange-streaming/commit/a6e7532283c6870c59c730675a379d20dee9ab66) · [Operator guide](poll-collections.md) · [Pet Street questions](../assets/templates/PetStreet.orange-polls) · [Verification](evidence/windows-poll-collections-0.2.188.json)

- Prepare up to 24 polls before recording. Import and append a reviewed file, change the order and select a question during a show. The file holds the question text, choice labels, duration and optional scene references. A missing or changed scene requires a new link or explicit text-only loading. Chat selection, votes and device identities stay out of the file.
- The Windows rehearsal reordered three questions, saved them, reopened the file in a new editor and ran two approved polls in one recording. The winners opened previews 2 and 4 while scene 1 remained on air. Only the second poll contributed to the displayed result. FFmpeg verified both lower prompts and the upper result in 134 frames. A negative control rejected an incorrect result timestamp.
- Separate checks covered two simulated chats, moderation, a runoff, a repeat, an explicit scene change and both output orientations. The original profile collision was resolved by running each named-room test in its own disposable profile.
- The unsigned preview is in `target/portable-0.2.188-polls`. The Windows suite passed 1,228 tests with 418 ignored by default. Strict Clippy passed for Windows and the desktop targeting both Mac architectures. [Native checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/52880610866) were pending at review. Physical devices, the system file picker and real platforms remain open.

## 2026-12-31 · Apple silicon encoder input (0.2.188 development build)

[Source be2a039](https://github.com/jihuisoftware/orange-streaming/commit/be2a0392bdab0d565a5c3726af7e459e758d2dd6) · [Reproduction](parallel-encoding.md#reproduce) · [Byte checks](evidence/apple-neon-0.2.188.json)

- The Apple silicon encoder now tries a video-range 420v input pool with BT.601 conversion. A failed pool, format or test-frame check falls back to packed BGRA before publication. The shared 55 ms deadline and receiver assertions are unchanged.
- Cross-target Clippy passed for the programme and worker crates on both Mac architectures. The optional instruction emulator ran the optimized Apple ARM converter on 858 row pairs across 39 widths. All 503,052 output bytes matched the reference. Input and padding checks passed. Ten Windows converter and parallel encoder tests also passed.
- The [native run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52877694912) was pending at review. The previous Apple silicon job reported late frames in deferred publishing and playlist playback. The emulator does not establish real-time performance. The Windows packages below are unchanged.

## 2026-12-31 · Windows 0.2.188 beta and dual-stack publishing

[Source 1d86ba1](https://github.com/jihuisoftware/orange-streaming/commit/1d86ba1c94b62ab28deec1cb1c043faa8a911dbc) · [Packages](windows-beta.md) · [Connection details](dual-stack.md) · [Measurements and hashes](evidence/windows-0.2.188-beta-and-dual-stack.json)

- The desktop server check and live sender share a bounded IPv4 and IPv6 connector. Only the selected TCP socket can negotiate TLS or RTMP. The live desk, local history and diagnostics retain the address family, lookup and TCP times and the winning attempt number. Existing history requires no backfill.
- On this host, both literal loopback families connected directly. An IPv4-only listener reached through localhost connected on the second address after 254 ms of TCP time. In the scoped certificate rehearsal, the successful pre-show check took 279 ms overall and sent no application commands. The separate signed publisher created one media connection. After certificate restoration, the sender resumed writing in 4.28 seconds. FFmpeg verified the recovered media independently.
- Verified all 11 portable payload files, MSI metadata and 0.2.187 upgrade codes, and the nine-file node archive. The unsigned desktop completed the 720p25 check at 24.99 fps with nine matched markers and an absolute P95 of 0 ms. Additional tests covered reconnection at both frame rates, recording faults and playback, capture revocation, a Windows room handoff, team scheduling and two local failover receivers.
- Passed 1,225 Rust tests with 417 ignored by default, 16 Node checks and strict Clippy on Windows and on the affected crates for both Mac targets. [Current native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52876140091) was in progress at review. Installation and account acceptance remain open.
- [Earlier run 201](https://github.com/jihuisoftware/orange-streaming/actions/runs/52699470612) reopened both native Mac edits on Windows. In [run 204](https://github.com/jihuisoftware/orange-streaming/actions/runs/52711589950), both Mac runners passed full-volume isolation with 36 matched pairs and zero retries, and both found independent decoders. Intel passed the frame and playlist checks but artifact upload failed. Apple silicon still lost pictures in deferred publishing and playlist playback. The full Mac gate remains open.

## 2026-12-30 · Check an RTMP destination without publishing (0.2.187 development preview)

[Source f260b1f](https://github.com/jihuisoftware/orange-streaming/commit/f260b1ff8beb28f55efd616f8295bce9b930565a) · [Operator guide](route-check.md) · [Measurements and hashes](evidence/windows-0.2.187-transport-check.json)

- The independent studio and local Windows room editor can test one selected server after confirmation. The desk separates connection, TLS and RTMP times. The test uses the publishing handshake and stops before the application command. It has no stream key or programme input. Ordinary setup checks remain offline.
- Verified the unsigned preview in `target/portable-0.2.187-connection`. The desktop rejected an unknown CA and a mismatched hostname in separate loopback tests. A valid scoped certificate allowed the handshake with zero subsequent application bytes. Changing the server or cancelling discarded pending work. An independent publishing test verified a saved signed link and seven flash/tone pairs.
- Restoring the correct certificate in a separate receiver test returned the sender to sending in 5.99 seconds. FFmpeg decoded the recovered output. The healthy secure route had maximum video and audio packet gaps of 40 and 22 ms. Both Windows storage fault runs preserved both receivers. The desktop synthetic trial averaged 25.04 fps at 720p25.
- Windows passed 1,217 Rust tests, with 416 ignored by default, and 16 Node checks. Strict Clippy passed on the Windows workspace and on affected crates targeting both Mac architectures.
- In [the earlier native run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52699470612), Windows package and installer tests passed. Both Mac app steps measured a flash/tone offset of 0.000 ms. The full-volume checks failed with three skipped pictures on Apple silicon and two on Intel. Both runners failed independent decoder setup. Dedicated Mac encoders now request user-initiated scheduling. The minimal receiver build selects the PCM muxer by its registered name and includes PNG decoding and frame selection. The checks still require zero skipped frames. [Fresh native run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52711589950) pending at review.

## 2026-12-30 · Export a recording frame as PNG (0.2.187 development preview)

[Source 47ccc4e](https://github.com/jihuisoftware/orange-streaming/commit/47ccc4ec0eebe12a06fed83d77214b795961de4d) · [Operator guide](recording-stills.md) · [Measurements and hashes](evidence/windows-0.2.187-recording-stills.json)

- The archived frame viewer reopens the selected presentation timestamp, verifies the thumbnail and displays a full-size picture for inspection. The save handler publishes a new PNG without overwriting an existing file. Live replay has no export control.
- Verified the separate unsigned Windows preview in `target/portable-0.2.187-stills`. The packaged desktop completed a synthetic 720p25 check with nine matched markers. The desktop test harness and packaged worker exported adjacent frames 74–75 at 1280 × 720 and 89–90 at 720 × 1280. FFmpeg confirmed the flash boundary in each pair and rejected a swapped pair.
- For the synthetic flash frame, the default Windows conversion differed from a BT.601 reference by 7.54 levels per RGB channel on average. Selecting the local programme color option reduced the error to 1.00 in each orientation. The system conversion remains the default for external footage.
- Rust passed 1,212 tests with 415 ignored by default. All 16 Node checks passed. Strict Clippy passed on Windows and for the affected crates targeting both Mac architectures. Native Mac playback, the OS file picker, physical devices, accounts, long runs and installation remain open.

## 2026-12-30 · Windows 0.2.187 beta and capture bindings

[Source 917f4b8](https://github.com/jihuisoftware/orange-streaming/commit/917f4b89263094f2818aaecbe1be6fe769635195) · [Operator guide](capture-bindings.md) · [Packages](windows-beta.md) · [Measurements and hashes](evidence/windows-0.2.187-beta-and-bindings.json)

- The new checklist locates capture layers across scenes. An operator can review a preview source once and apply it to selected compatible, unbound layers in the draft. The Windows test window exercised two destinations, a resize during review, mask and size protection, undo and revocation. A separate worker check observed the same protected interval in landscape, portrait and recording.
- The Windows handoff rehearsal reopened a four-scene room with and without a playlist. Both camera slots retained 1280 × 720 locks, a mask, loss protection and 120 ms delay. Neither slot carried a device identity.
- Verified the unsigned portable build, MSI payload, 0.2.186 upgrade codes and node archive. The packaged synthetic 720p25 check averaged 25.07 fps over 10.112 s with nine matched markers and an absolute P95 of 0 ms. Independent playback measured a two-sample offset on the separate recording review. Older MP4 recovery preserved all 114 video and 214 audio packets.
- Rechecked layout recall at 25 and 30 fps, three presenters, held speech, room votes, maintenance conflicts and two local failover receivers. The Rust workspace passed 1,209 tests with 414 ignored by default. All 16 Node checks passed. Strict Clippy passed on Windows and for affected crates targeting both Mac architectures.
- The [native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52703734589) was pending at review. Native Mac timing, cross-system exchange, physical sources, real destinations, long runs, production recovery, installation and upgrade remain open.

## 2026-12-30 · Explicit AAC timing in fragmented MP4 (0.2.186 development preview)

[Source 379fb20](https://github.com/jihuisoftware/orange-streaming/commit/379fb2088b8d356fb583e807efd2ede6eb58f022) · [Upgrade an older copy](recording-timing.md#check-the-aac-start-of-an-older-mp4) · [Packet and playback results](evidence/windows-0.2.186-aac-timeline.json)

- The [previous Apple silicon run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52686382191/job/163061231034) measured zero residual delay on raw AAC but a −44 ms offset during MP4 playback. The recorder now writes an explicit audio edit and roll groups. The 8 ms playback limit and the raw encoder checks are unchanged. The [new native run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52699470612) was pending at report time. Both Mac architectures still require playback verification.
- In **场次记录**, inspect an older Orange MP4 and choose **选择目录并另存副本**. A Windows test using the previous beta worker preserved the original and matched all 114 H.264 and 214 AAC packet hashes, timestamps and flags in the recovered copy. The new recovery reader also accepts interrupted legacy files. Older Orange readers may reject the new metadata.
- Independent Windows review matched 193 video packets and 362 audio packets between FLV and MP4. All 38 audio fragment mappings passed inspection. The player measured 0 ms and FFmpeg measured a two-sample difference at 48 kHz. Four deliberately malformed timing variants were rejected. Separate 25 and 30 fps calibration runs detected the intentional ±200 ms shifts.
- Windows passed 1,206 workspace tests with 413 ignored by default, plus eight desktop and worker cases including stereo, reordered video, interrupted files, segmentation and storage faults. Formatting, strict Windows Clippy and cross-target checks for both Mac architectures passed. Run `target/portable-0.2.186-aac-timeline/orange-streaming.exe` for the unsigned preview. The beta installer and node archive are unchanged.

## 2026-12-30 · Lock the reviewed capture size (0.2.186 development preview)

[Source abf1064](https://github.com/jihuisoftware/orange-streaming/commit/abf1064f82f7aa78e5f057d0e547e23e66f41428) · [Operator guide](native-capture.md#lock-the-reviewed-capture-size) · [Windows results](evidence/windows-0.2.186-capture-size.json)

- Use **锁定采集尺寸** after reviewing the crop and masks in a bound preview. The worker checks the delivered pixel dimensions before video delay, including both sides of a transition. A bad take keeps the old scene. A protected change during playout engages silent standby. Restoring the source still requires operator confirmation. The lock cannot detect content changes at the same resolution.
- The first test used the requested window size and was rejected because the delivered size differed. The corrected fixture reads the shared preview. Resizing from 400 × 225 to 450 × 275 with 200 ms of video delay put both local receivers and the recording on standby at frame 42 in the focused run and frame 43 in the full run. Both trials returned at frame 96. Each decoded file had 135 frames and a silent middle interval. The wait to observe both the mismatch and standby acknowledgement was 112 ms and 638 ms respectively.
- Windows passed 1,203 workspace tests with 412 ignored by default. All ten dedicated window cases and the independent report check passed. The camera and display checks used generated frames. Formatting, strict Windows Clippy and cross-target checks for both Mac architectures passed. The [native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52696974854) was pending at report time.
- Run `target/portable-0.2.186-capture-size/orange-streaming.exe` with its matching workers. This unsigned preview saves the optional size without the device identity. An older reader may reject a scene using the new field. The existing installer is unchanged. Physical device, public platform and Mac acceptance remain open.

## 2026-12-30 · Check overlapping shows before maintenance (0.2.186 development preview)

[Source 7eb19d4](https://github.com/jihuisoftware/orange-streaming/commit/7eb19d4a05eda4bd76f24212530ac14137ff19df) · [Operator guide](node-maintenance.md#compare-overlapping-shows) · [Windows and PostgreSQL results](evidence/windows-0.2.186-maintenance-overlap.json)

- Under **播出节点与维护 → 检查维护影响**, choose **最大缺口** and **只看相关场次**. The 24-hour report compares the proposed live transfers with a fresh assignment for each interval. It leaves bookings and leases unchanged. Expired or incomplete snapshots hide the calculation.
- In a four-room test every show had an alternate node. The proposed live transfers left shortages of 1, 2 and 1 nodes in three successive intervals. Reassigning the live show could reduce these to 0, 1 and 0. After draining the extra node the minimum returned to 1, 2 and 1. The desktop excluded the unrelated fourth room from the conflict list.
- Independent enumeration checked 4,096 eligibility graphs across five time boundaries. An optimized synthetic run with 256 shows and 128 candidates took 145.691 ms for the calculation alone and produced 1,068,623 bytes of report JSON. In a separate local handoff, both receivers decoded the replacement within 1,185 ms of the request and the simulated stalled handoff recovered in 4,063 ms. These measurements cover one machine.
- Windows passed 1,199 workspace tests with 411 ignored by default. Three PostgreSQL cases, two desktop fixtures and the optimized size check passed. Formatting and strict Clippy passed on Windows, with cross-target checks for the affected crates on both Mac architectures. The [native run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52693734400) was pending at report time. Physical node isolation, external channels, endurance and native Mac acceptance remain open.
- Use the matching desktop and team service from `target/portable-0.2.186-maintenance`. This unsigned preview preserves schema 26 and leaves the previous beta installer and node archive unchanged.

## 2026-12-30 · Native video input and receiver checks (0.2.186 development preview)

[Source 25ec818](https://github.com/jihuisoftware/orange-streaming/commit/25ec8187f8a1a356de304736649cb6cd088b7365) · [Video input](parallel-encoding.md#native-frame-preparation) · [Windows measurements](evidence/windows-0.2.186-video-input.json)

- The [earlier Intel Mac job](https://github.com/jihuisoftware/orange-streaming/actions/runs/52674637808/job/163017310652) failed the single-part deferred recording and zero-skipped-frame storage checks, then reached its 90-minute limit during receiver setup. New diagnostics report dispatch and codec time for the same peak frame, recording parts, frame skips and transport lag. The 55 ms deadline and existing assertions remain intact.
- Intel Mac workers with AVX2 can write limited-range NV12 directly into the VideoToolbox source pool. Setup checks the first compressed picture before choosing this path. BGRA remains the fallback and the default on Apple silicon. On this Windows host, packed 1920 × 1080 conversion took 0.599 ms median and 0.682 ms P95 over 41 runs. Separate padded-plane tests matched every visible output byte against the scalar reference.
- Windows passed 1,195 workspace tests with 409 ignored by default, five additional worker cases, an optimized CPU comparison and 16 reporting tests. Independent decoding matched five files during deferred publishing, with one uninterrupted local file. Both destination skip counters stayed at zero in the storage checks. Landscape, portrait and clean outputs each decoded 167 frames at 25 fps and 200 frames at 30 fps.
- The [receiver tool setup](native-playlists.md#independent-mac-receiver-tools) checks existing tools first and limits setup to 15 minutes. The official source checksum, shell syntax and Windows decoder capabilities were verified. Strict Clippy passed on Windows and for both Mac targets. The [native run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52691243643) was pending at report time. The Mac source build, pixel readback, hardware measurements, disk image and native app checks still require a Mac. The unsigned Windows preview is at `target/portable-0.2.186-video-input/orange-streaming.exe`. The beta installer is unchanged.

## 2026-12-30 · Hold comments before selection (0.2.186 development preview)

[Source 7c39b6a](https://github.com/jihuisoftware/orange-streaming/commit/7c39b6a6f069222c272d91b21810e5121fceea66) · [Operator guide](comment-hold.md) · [Windows results](evidence/windows-0.2.186-comment-hold.json)

- Open **评论暂存** on a local studio or Windows room source. Hold all new questions or match up to 12 phrases on that source. The separate 40-row list preserves the provider expiry. Confirming a release makes the question eligible for selection. Cards and spoken answers still require their own approval.
- In a recording-only rehearsal, the operator entered a Chinese phrase, cancelled a release, dismissed one match and released another. The first selection was withdrawn. The decoded peak before approval was 0 and reached 14,256 after approval. Both voice cases required the local Windows speech service outside the sandbox.
- In the room test, one of two simulated chat sources held all new questions. The operator released a question and confirmed a visual reply. Removing the original withdrew the graphic. A subsequent poll still counted 1 / 2 / 0 / 0 votes. Both local receivers and the recording decoded 502 frames each. The export checks found no private comment content.
- Windows passed 1,193 workspace tests with 409 ignored by default and nine additional desktop cases. Formatting, strict workspace Clippy and desktop Clippy for both Mac targets passed. Run `target/portable-0.2.186-comment-hold/orange-streaming.exe` for the unsigned preview. The existing installer is unchanged. The [native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52688600379) was pending at report time. No real account, public channel, physical device or native Mac acceptance is claimed.

## 2026-12-30 · Windows 0.2.186 beta and AAC timing

[Source b4236f6](https://github.com/jihuisoftware/orange-streaming/commit/b4236f6cc8cd45a2c86ba9e0a754fe4b77fd4e59) · [Windows guide](windows-beta.md) · [Package hashes and measurements](evidence/windows-0.2.186-beta-and-aac.json)

- The unsigned x64 beta combines [four live shots](layout-memories.md), [linked movement and fading](live-placement.md#move-and-fade-on-the-same-frame) and [saved and queued package checks](booking-checks.md). The portable folder, desktop MSI, node ZIP and receipt passed verification at their final paths. Both MSI tests passed without installation, including all 11 payload hashes and upgrade codes from 0.2.185. The service retains database schema 26.
- Windows passed 1,188 workspace tests with 407 ignored by default, 12 additional cases and 15 native reporting tests. Strict Clippy passed on Windows and for both Mac cross-targets. Two local receivers and a clean recording yielded 609 decoded frames for layout recalls at 25 and 30 fps. Separate tests covered all three presenter types, recording restart, upstream relay shutdown and two PostgreSQL package checks.
- The Windows recording review marked the flash and tone at the same millisecond. Independent decoding found a two-sample difference at 48 kHz. The separate FFmpeg AAC-LC probe measured 1,024 samples of delay and zero after correction. Neither result verifies Core Audio.
- The [earlier native build](https://github.com/jihuisoftware/orange-streaming/actions/runs/52674637808) reported an Apple silicon failure at the 8 ms alignment check. Intel app and storage steps also failed, with no specific source line confirmed for Intel at report time. The [Mac worker](parallel-encoding.md#apple-encoder-timing) now measures two synthetic markers before opening its live encoder. The 8 ms limit is unchanged. The [new native run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52686382191) was pending at this check. Both native retests, installation and rollback, production signing, real devices and platforms, endurance and cross-system migration remain open.

## 2026-12-30 · Four live layout memories (0.2.185 development preview)

[Source 1bc7f7f](https://github.com/jihuisoftware/orange-streaming/commit/1bc7f7f8d83330fdc49e3c2a3f191def9dd073a4) · [Operator guide](layout-memories.md) · [Windows results](evidence/windows-0.2.185-layout-memory.json)

- Open **现场布局 → 本次出场的布局记忆** to save and recall A through D. Each slot holds the destination and strength of every adjustable view. A reattached desk can recall the same shots. A scene change clears all four slots. Saving, replacing and clearing leave the output alone.
- The studio fixture saved the opening layout, reattached, saved a dimmed inset and switched between them. The 147-frame recording showed the expected position and brightness. A Windows room restored both canvases without reconnecting either receiver. Separate tests covered stale revisions, a standby cancellation and a strength-only recall.
- At 25 and 30 fps the worker saved a moving layout, interrupted it with A, then recalled B instantly. Across both receivers and a clean recording, 17,744 checks on 615 decoded frames found a maximum channel error of 3. The two following scene visits had no saved slots. Independent 2D, GLB and VRM regression cases checked movement, fading and presenter continuity.
- Windows passed 1,187 workspace tests with 406 ignored by default. Thirteen additional worker and desktop cases passed. The packaged recording check measured 25.01 fps over 10.112 seconds. Formatting, strict Windows workspace Clippy and cross-target Clippy for affected crates on both Mac architectures passed.
- Run `target/portable-0.2.185-layout-memory/orange-streaming.exe` for this unsigned preview. The beta installer is unchanged. The [native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52684346198) was pending at report time. Physical devices, external platforms, endurance, installation and native Mac operation remain open.

## 2026-12-30 · Move and fade live layers together (0.2.185 development preview)

[Source dc5bee1](https://github.com/jihuisoftware/orange-streaming/commit/dc5bee1c280701749fc470041dc9dfccb8ad5a50) · [Operator guide](live-placement.md#move-and-fade-on-the-same-frame) · [Windows results](evidence/windows-0.2.185-linked-placement.json)

- Use **现场布局** in the studio or a Windows scene room to review positions and **同步强度** together. One confirmation starts both changes at the same programme sample. Undo restores both after reconnecting. An independent fade made later keeps its new target when the layout is undone.
- The packaged worker drove two local RTMP receivers and a clean recording at 25 and 30 fps. Across 615 decoded frames, 17,633 geometry and colour checks found a maximum channel error of 3. The tests covered interrupted movement, immediate changes, masks, continuous audio and stale edits. All three bundled presenters (2D, GLB and VRM) kept the same renderer and connection.
- Windows passed 1,184 workspace tests with 403 ignored by default. Ten additional desktop and worker tests passed. The portable recording check measured 25.02 fps over 10.112 seconds. Formatting and strict Clippy passed for the Windows workspace, with cross-target Clippy for both Mac architectures on the affected crates.
- Run `target/portable-0.2.185-move-fade/orange-streaming.exe` for this unsigned preview. The beta installer is unchanged. The [native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52681747747) was pending at report time. Physical capture, platform accounts, endurance, installer upgrades and native Mac acceptance remain open.

## 2026-12-30 · Verify a queued broadcast (0.2.185 development preview)

[Source 8e31e2e](https://github.com/jihuisoftware/orange-streaming/commit/8e31e2e9ad85814abdfcee4f7c10159d49c73f0b) · [Calendar instructions](booking-checks.md#recheck-a-queued-show) · [PostgreSQL and playout results](evidence/windows-0.2.185-queued-show-check.json)

- Choose **复查待播场次** on an unclaimed calendar row to verify the scheduled versions. After reading the packages the service checks which execution processes meet the frozen requirements. The report counts distinct nodes and separately identifies how many eligible workers have reported the preferred model. It changes no reservations or fees.
- The operator fixture checked three packages booked at revision 3 while the room was at revision 5. Two workers on one node initially matched. Removing the required voice left zero. A same-length change damaged only the frozen primary. Moving the show away and back invalidated the earlier request. A cancellation during a scan prevented the result from returning.
- In a separate local three-show series, the service restarted after cancellation of the middle show and a four-second move of the last one. The first and third shows ran once each. Both receivers decoded 240 and 258 frames respectively for those shows. The cancelled show had zero attempts.
- Windows passed 1,181 workspace tests, five PostgreSQL cases and three desktop fixtures. Strict Clippy passed on Windows and for both Mac targets. The [native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52679044114) was pending at report time. The existing beta installer is unchanged. The playout used one physical host. Real node separation, public platforms, endurance and native Mac verification remain open.

## 2026-12-30 · Team package verification (0.2.185 development preview)

[Source 7954d30](https://github.com/jihuisoftware/orange-streaming/commit/7954d30573cb67996c60b7883701511b6095c469) · [Operator guide](booking-checks.md#verify-a-saved-rooms-packages) · [Windows and PostgreSQL results](evidence/windows-0.2.185-team-package-check.json)

- Open a saved team room as an operator or administrator and choose **校验已保存素材包**. The service reads the primary scene, backup and team actor from a single database snapshot. Each receives a separate result. The scan leaves the normal booking and live control paths available. Use the matching desktop and service preview. Database schema 26 is unchanged.
- On PostgreSQL 17.12 the desktop confirmed all three published packages. After same-length edits to the primary and actor, the quick length check still accepted the primary. The full scan caught both changes. A missing backup and a numbering gap were also detected. Two blocked scans left the workspace available. A third scan was refused, and a room change or role downgrade invalidated the affected pending responses.
- The separate tenancy regression exercised an upgrade from 0.2.177 and checked access isolation, booking reservations and local failover. After the test worker exited, the two receivers decoded the replacement after 10,110 and 10,109 ms. These are two logical nodes on one machine.
- Windows passed 1,180 workspace tests, two additional PostgreSQL cases and a desktop operator fixture. Strict Clippy passed on Windows and for both Mac targets. [Hosted checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/52676822128) were pending at report time. Physical node separation, production upgrades, endurance, public platforms and native Mac verification remain open.

## 2026-12-30 · Windows 0.2.185 beta and on-screen replies

[Source 4b33c39](https://github.com/jihuisoftware/orange-streaming/commit/4b33c39f722d5d2c4dc3571d9ba959b5d3534c78) · [Windows packages](windows-beta.md) · [Reply controls](live-cards.md#reply-on-screen-without-speech) · [Hashes and results](evidence/windows-0.2.185-on-screen-replies.json)

- Choose **回复上屏** on a pending comment. The original question stays on the operator desk. Review the typed reply or approved facts in both layouts before showing it. The desk marks the source row after observing the start of the reply. A withdrawal, viewer mute or loss of the controller can retire the graphic. This works without a model or presenter.
- The studio and Windows room tests decoded both local receivers and the recording. Each output had 403 frames in the studio exercise and 491 in the room exercise. The recording-only rehearsals verified removal on pause or withdrawal. The tests used synthetic messages and checked redacted session exports.
- The unsigned Windows x64 beta bundles the recent loudness, input monitoring, playlist timing and viewport changes. The portable directory, MSI, node archive, checksums and receipt passed verification before and after moving into the local target directory. The installer guard and upgrade family from 0.2.184 passed inspection without installation. Team schema remains 26.
- Windows passed 1,178 workspace tests, 12 additional worker cases, two installer checks and 15 Node tests. Strict Clippy passed for Windows and both Mac targets. [Native checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/52673786118) were pending at report time. Public platforms, physical hardware, endurance, installation and rollback, release signing and native Mac verification remain open.

## 2026-12-30 · Studio viewport and Mac encoder timing (0.2.184 development preview)

[Source bfc5b20](https://github.com/jihuisoftware/orange-streaming/commit/bfc5b2046abd64b43c2af161032e446af3136103) · [Studio layout](scene-studio.md#small-windows-and-wrapped-controls) · [Timer groups](native-playlists.md#session-and-recording-deadlines) · [Windows measurements](evidence/windows-0.2.184-adaptive-preview.json)

- Reproduced the [Mac layout failure](https://github.com/jihuisoftware/orange-streaming/actions/runs/52660641803/job/162972488670) in a Windows fixture with the same capture notice. At 720 × 480 the preview extended 15 points below its clip. After measuring the actual viewport it ended 3 points above the edge. Both notice settings passed six resize steps each.
- Separated four local timer cases from three requiring FFmpeg. Both groups passed with the packaged Windows worker. The four playlist receiver cases returned all nine measurements. Windows passed 1,174 workspace tests and 15 Node tests. Strict Clippy passed on Windows and for both Mac targets.
- [Apple encoder changes](parallel-encoding.md#apple-encoder-timing) align reported AAC priming to complete packets and request immediate video delivery. The skipped-frame and decoded audio assertions remain unchanged. The previous job's annotations identified failing lines but gave no timing values. New failure diagnostics report bounded numeric measurements. The [new native run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52671022496) was pending at report time. Mac playback, Intel disk-image isolation, physical devices and installation remain open.

## 2026-12-30 · Live playlist timing (0.2.184 development preview)

[Source a4fd6de](https://github.com/jihuisoftware/orange-streaming/commit/a4fd6def81c1c8838335f56abd43547b288b353d) · [Operator guide](live-hold-timing.md) · [Windows measurements](evidence/windows-0.2.184-hold-timing.json)

- In **场景轮播**, add or subtract 1, 5, 30 or 60 seconds from the current fixed hold. Restore the reviewed total while time remains. The worker preserves the prepared successor, elapsed time, pause state and card delay. A later round returns to its planned duration. The approved final shutdown hold stays fixed.
- Two local receivers and the recording agreed on 4, 2 and 3 seconds after two live changes and desk handoff. That measured 100, 50 and 75 frames at 25 fps and 120, 60 and 90 frames at 30 fps. A second run confirmed the same spans. The Windows room also adjusted a paused visit, restored it and completed a separate linked-card list with automatic shutdown.
- Windows passed 1,172 workspace tests, 14 Node tests and 12 distinct additional cases using the packaged worker. Strict Clippy passed for Windows and both Mac targets. The [native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52668166472) was pending at report time. The unsigned preview is separate from the beta installer. Real device, public platform and native Mac trials remain open.

## 2026-12-30 · Independent mix loudness (0.2.184 development preview)

[Source 742aa4b](https://github.com/jihuisoftware/orange-streaming/commit/742aa4b90081383f051456169c20cf206c9b03a2) · [Operator guide](mix-loudness.md) · [Windows measurements](evidence/windows-0.2.184-mix-loudness.json)

- Compare momentary, short-term, gated cumulative and maximum short-term loudness for stream, recording and monitor. Rehearsal can reset the three readings during a WAV trial. The live mixer keeps measuring while the desk is detached and writes minute and closing reports to session history.
- The largest difference from FFmpeg across 517 comparisons on generated mono samples was 0.050 LU. At 25 and 30 fps the largest difference between the exported mix reading and independently decoded AAC from the two local receivers and recording was 0.026 LU. The readings describe the mix even when an output is paused or disconnected.
- Windows passed 1,167 workspace tests, four additional cases and 14 Node tests. Strict Clippy passed on Windows and for both Mac targets. [Native checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/52665752667) were pending when this report was recorded. The unsigned preview leaves the beta installer unchanged. Physical audio devices, public platforms and Mac runtime remain open.

## 2026-12-30 · Input picture monitoring (0.2.184 development preview)

[Source d46932b](https://github.com/jihuisoftware/orange-streaming/commit/d46932b0cf2b3d75a2046f5a1fbeecceb7223396) · [Operator guide](native-capture.md#check-an-input-under-the-overlays) · [Windows results](evidence/windows-0.2.184-source-health.json)

- Open **预览采集统计** or **节目采集统计** to see how long a camera, window or display has stayed near black or unchanged and how many new frames arrived during a still interval. Enable **来源提醒** separately for preview and programme. The local notices leave standby, mute and output alerts unchanged.
- A synthetic camera supplied 125 new frames with identical samples over five seconds. In the Windows test window, the surrounding programme stayed visible while the input turned black. Session history retained the 3,116 ms peak after recovery and closure. All 226 recorded frames decoded. The 400 ms layer delay still measured 10 frames at 25 fps and 12 at 30 fps.
- The [native checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/52663139748) were pending at the time of the local report. Windows passed 1,161 workspace tests, seven additional packaged-worker cases and 14 Node tests. Strict Clippy passed on Windows and for both Mac targets. The unsigned portable preview is separate from the 0.2.184 beta installer. Physical cameras and displays, public streaming and Mac runtime remain unverified for this change.

## 2026-12-30 · Windows 0.2.184 beta and built-in rooms

[Release source e45d38b](https://github.com/jihuisoftware/orange-streaming/commit/e45d38b3f29c69f11d1ba8fb886a30727755f5ac) · [Regression update 5b8b679](https://github.com/jihuisoftware/orange-streaming/commit/5b8b679c67305719c202f9fb85d06b178f80ce0e) · [Starter rooms and previews](starter-rooms.md) · [Package and playback results](evidence/windows-0.2.184-starter-rooms.json)

- Choose **房间管理 → 从示例新建…** in the independent studio. Compare landscape and portrait before creating a separate room. Pet Street includes four illustrated shots and six draft references. The editable mug presentation includes three scenes, cards and a rundown. The corner zoom rehearsal uses two test layouts. Creating a room leaves output off.
- Two loopback receivers and a local recording each decoded 1,280 frames for Pet Street and 733 for the product demo. The four prompter visits followed the Pet Street playlist. The product cards appeared and cleared on both layouts. Each publisher stayed on one connection.
- Windows passed 1,157 default Rust tests, 14 additional worker cases, two read-only MSI checks and 14 Node tests. The first viewer-mute check sampled a newly approved card 120 ms after it started. The revised test checks every frame between expiry and the next approval. Both runs passed after the fixture change. Strict Clippy passed on Windows and both Apple cross-targets. The [hosted run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52659627871) was pending when checked.
- Verified the unsigned [Windows beta set](windows-beta.md) before and after moving the matched files into `target/portable-0.2.184` and `target/installer`. The MSI guard, 11 file hashes and upgrade family from 0.2.182 passed inspection without installation. Actual installation and rollback, signing, real devices and channels, separate physical nodes and native Mac acceptance remain open.

## 2026-12-30 · Reusable prompter files and Pet Street tour (0.2.183 development preview)

[Source d95acee](https://github.com/jihuisoftware/orange-streaming/commit/d95aceece5d9ec580eb5ebb90a29b93540633488) · [How to use the tour](prompter.md#present-the-pet-street-tour) · [Companion manuscript](../assets/templates/PetStreet.orange-prompt) · [Playback measurements](evidence/windows-0.2.183-prompter-files.json)

- Save an explicit .orange-prompt file with text, reading settings and scene links, or exchange UTF-8 TXT. The desk reviews the incoming script and checks scene fingerprints again at confirmation. A mismatch allows text-only loading. Existing filenames are protected. Both formats contain readable text. Loading never starts playback or follows a live scene automatically.
- The Pet Street tour followed all four confirmed scene visits. Both local RTMP receivers and the simultaneous recording each decoded 1,278 frames at 25 fps. The public cards appeared on schedule, the audio stayed silent and the private guide phrases were absent from the worker snapshots and diagnostic export. A separate two-scene check reloaded a saved file before switching the programme.
- Windows passed 1,153 default Rust tests, ten additional packaged worker cases, 14 Node tests, formatting and strict Clippy. Both Apple targets passed cross-target Clippy. The [native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52657147663) was pending when inspected. Native file dialogs, real platforms and Mac hardware remain unverified.
- Run `target/portable-0.2.183-prompter-files/orange-streaming.exe` with the rest of its folder. The beta MSI remains at 0.2.182.

## 2026-12-30 · Presenter teleprompter (0.2.183 development preview)

[Source 4fa6e6a](https://github.com/jihuisoftware/orange-streaming/commit/4fa6e6af9b9fb02af7669b6014faae5e33ef1726) · [Operator guide](prompter.md) · [Recorded and received frames](evidence/windows-0.2.183-prompter.json)

- Open **提词器** on the studio toolbar or in a Windows live room. Paste text, try the Pet Street sample or copy the room rundown. Choose a single section, continuous reading or **跟随切场**. The reader uses the local clock and needs no model or voice. Copy any text you want to keep before leaving the room. Screen capture can expose the window.
- The studio stayed on the original section during preview and followed the confirmed F9 take. The recording and both receivers each decoded 49 frames before the cut and 46 after. The sampled frames stayed uniform and all three decoded audio peaks were zero. The Windows room copied a rundown and switched at the same boundary in its recording and both receivers, with 34 frames before and 30 after. The desktop scripts were absent from the diagnostic exports.
- Windows passed 1,145 default Rust tests, 11 additional worker cases, 14 Node tests, formatting and strict Clippy. Both Apple targets passed cross-target Clippy. The [hosted workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52654858892) was pending when inspected. Real devices, platforms and native Mac acceptance remain open.
- Run `target/portable-0.2.183-prompter/orange-streaming.exe` with the rest of its folder. The beta MSI remains at 0.2.182.

## 2026-12-30 · Repeated audience questions (0.2.183 development preview)

[Source 3afc8f5](https://github.com/jihuisoftware/orange-streaming/commit/3afc8f5110a93e368480540926b9897c3ee2ed69) · [Instructions and rehearsal](repeated-questions.md) · [Measurements](evidence/windows-0.2.183-repeated-questions.json)

- Enable **多人同问** in the studio, a Windows room or the team console. Each group requires at least two accounts. The list follows current filters and source moderation. Choose **查看原文** to review and act on an individual message. Grouping alone cannot select a reply, spend a model call or publish a graphic.
- In two tests with synthetic comments, the operator opened a group from two sources and chose one original. FFmpeg decoded 403 frames per output in the deletion case and 410 per output in the mute case, including each local recording. Only the selected source controlled the approved graphic. A separate rehearsal checked that pausing a recording clears a simulated card.
- A disposable PostgreSQL 17.12 service counted three accounts across four messages, preserved the result through a restart and dropped the group after removal and a ban. The schema 25 to 26 exercise also verified the 80-row capacity, concurrent edits and cross-team isolation. This feature adds no migration.
- Windows passed 1,138 default Rust tests, nine additional integration cases, 14 Node tests, formatting and strict Clippy. Both Apple targets passed cross-target Clippy. The [hosted run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52652090377) was pending when checked. Native Mac and real channel acceptance remain open.
- Use the complete folder at `target/portable-0.2.183-questions`. The Windows MSI remains at 0.2.182.

## 2026-12-30 · Recording deadlines and compact output setup (0.2.183 development preview)

[Timer fca75e3](https://github.com/jihuisoftware/orange-streaming/commit/fca75e3ecd009527a94d3936803ba2f669581c86) · [Studio and checks 5cd761f](https://github.com/jihuisoftware/orange-streaming/commit/5cd761fb898d9dc3d40e70be761c03f0c5d4ef71) · [Instructions](recording-timer.md) · [Measurements](evidence/windows-0.2.183-recording-timer.json)

- **定时停录** stops one recording run in a local show with publishing destinations. The timer counts through pauses, waiting for upstream and background operation. It is independent of the whole-show timer. The studio and Windows room both require confirmation. Stale and duplicate edits cannot stop a later run.
- In the detached studio the four-second deadline fired after 4,006 ms. The MP4 contained 160 frames. Both continuous RTMP receivers decoded 200 frames each without reconnecting. The Windows room stopped a paused recorder and started another without carrying the deadline forward. A late external publisher sent 80 frames after expiry with no file created.
- Windows passed 1,132 default Rust tests, 14 packaged worker regressions, seven playlist controls, three receiver cases and 14 Node tests. The playlist inventory now includes the corner zoom tour. Both Apple targets passed cross-target Clippy.
- The [earlier native run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52630920041) reported Intel Mac failures in the compact studio and ticker tests before timing out. Primary output choices now precede optional scene tools. The resize check includes 720 × 480 and the ticker uses font-specific completion times. Native Mac checks precede FFmpeg installation. The [new hosted run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52649127567) was pending when inspected. Native Mac, device and public platform acceptance remain open.
- Run `target/portable-0.2.183-recording-timer/orange-streaming.exe` with its matching workers. The 0.2.182 MSI remains unchanged.

## 2026-12-30 · Corner zoom transitions (0.2.183 development preview)

[Source cbba9d3](https://github.com/jihuisoftware/orange-streaming/commit/cbba9d34c4c28affe04656e3a42ed7b6b0121c8b) · [Instructions](corner-zooms.md) · [Receiver and recording measurements](evidence/windows-0.2.183-corner-zooms.json)

- Grow a close-up from either lower corner or shrink the outgoing shot back into that corner. Rehearsal, manual takes and playlists use the same clock and compositor on both canvases. Select **填入缩放示例** in an empty playlist to create a five-step draft. Zoom playlists require format 7 and version 0.2.183. Older playlists retain their minimum reader.
- Two local RTMP receivers and a simultaneous portrait recording each decoded 145 frames at 25 fps and 176 frames at 30 fps. Across the four zooms at both rates, 442,740 RGB grid locations outside the edges had a maximum channel error of 4 on a 0–255 scale. The shared tone stayed within 0.42% of its reference amplitude at 72 sampled windows. The desk waited for operator confirmation. Each 800 ms transition took 38,400 samples, with 96,000 samples between completion and the next trigger.
- Windows passed 1,129 default Rust tests, 16 packaged worker cases, 14 Node tests, formatting and strict Clippy. Both Apple architectures passed cross-target Clippy. The [native workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52644881323) was pending when checked. Hardware, real channels, signing and native Mac acceptance remain open.
- Run `target/portable-0.2.183/orange-streaming.exe` with its complete folder. The Windows beta MSI remains at 0.2.182.

## 2026-12-30 · Single-output reconnect rehearsal (0.2.182 development preview)

[Source e5fb571](https://github.com/jihuisoftware/orange-streaming/commit/e5fb571f468463415260cc25bde942369ec4dc1d) · [Instructions](dual-trial.md#rehearse-one-reconnect) · [Measurements](evidence/windows-0.2.182-reconnect-trial.json)

- Enable both local receivers and choose **重连横屏** or **重连竖屏**. The studio requests one connection replacement at 11 seconds and continues recording to 22 seconds. The selected receiver produces two clips. The other receiver and the main file must remain continuous. Disabling dual output clears the selection.
- The 720p25 portrait restart took 20 ms to resume local sending. Both the main file and landscape receiver decoded 552 frames. The 1080p30 landscape restart took 44 ms with 663 frames on both continuous files. Both peers kept one connection with no retries or skipped frames. A report-only test left no media files. These timings cover controlled local restarts. Public playback and recovery from internet outages remain unverified.
- FFmpeg independently decoded 14 files across four runs. Windows passed 1,126 default Rust tests, three desk tests including cancellation after the restart, the nested relay reconnect test, 14 Node tests, formatting and strict Clippy. Apple silicon and Intel targets passed cross-target Clippy. The [hosted workflow](https://github.com/jihuisoftware/orange-streaming/actions/runs/52642261939) was pending when inspected.
- Run `target/portable-0.2.182-reconnect/orange-streaming.exe` with the rest of its folder. The MSI is unchanged.

## 2026-12-30 · Dual-output quick trial (0.2.182 development preview)

[Source 22e2917](https://github.com/jihuisoftware/orange-streaming/commit/22e2917877a54a20de512be56a09d4df3ba23865) · [Instructions](dual-trial.md) · [Native and independent playback results](evidence/windows-0.2.182-dual-trial.json)

- Enable **同时试推横竖屏到本机** in the ten-second trial or add `--dual-loopback` to the command line. The studio sends a synthetic programme to two private RTMP receivers and records the selected orientation. The standard trial remains recording-only. No saved account, device, room or remote destination is required.
- At 720p25 all three files decoded 252 frames each. At 1080p30 each decoded 302 frames. Each file had nine matched flash and tone pairs. Each receiver recorded a single connection with no retries, skipped frames or lost packets. An independent FFmpeg pass verified dimensions, packet cadence, signal timing, existing file protection and profile isolation. A report-only run left no MP4 files.
- Both desktop modes passed cancellation and completion exercises. Windows passed formatting, strict Clippy, 1,124 default Rust tests, ten packaged cases and 14 Node tests. Both Apple targets passed cross-target Clippy. The [hosted run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52639020218) was pending when inspected. Local tests do not establish public delivery or native Mac acceptance.
- Run `target/portable-0.2.182-dual-trial/orange-streaming.exe` with its entire directory. The released 0.2.182 MSI remains unchanged.

## 2026-12-30 · Native frame conversion and encoder timing (0.2.182 development preview)

[Source 092b8ae](https://github.com/jihuisoftware/orange-streaming/commit/092b8aec190c46b1e5899140006181faff626091) · [Operator guide](recording-encoder-recovery.md#scope-and-timing) · [Conversion and concurrent trial evidence](evidence/windows-0.2.182-encoder-timing.json)

- The earlier concurrent microphone test recorded two landscape encoder timeouts and three skipped frames. The portrait encoder stayed healthy. The old counters did not separate thread dispatch from encoding. The timing panel now reports both stages for the same slowest returned picture and for the last discarded late reply on each concurrent software encoder.
- Windows uses an AVX2 path where available and a portable fallback for RGBA to NV12. Both retained the original integer rounding. In two optimized local comparisons at 1280 × 720 the median conversion fell from 1.34 ms to 0.16–0.17 ms. All six landscape and portrait sizes matched the reference bytes. These measurements cover conversion alone.
- The synthetic microphone and scene-room poll trials overlapped for 29.85 seconds. The two receivers and recording decoded 710 frames each in the first trial and 715 each in the second. Neither microphone output reported an encoder gap. A separate microphone test also passed during a build. These checks cannot establish the sole cause of the prior incident or rule out future drops.
- Injected 630 ms stalls still discarded late pictures under the original 55 ms wait limit. The affected primary encoder reported 631.7 ms in the codec stage. The healthy portrait feed remained continuous. Clean recording isolation, standby recovery, 2D, GLB, VRM and direct relay regressions passed.
- Windows passed 1,122 default Rust tests, 12 additional media cases, 14 Node checks, formatting and strict Clippy. Both Apple targets passed cross-target Clippy. [Native CI](https://github.com/jihuisoftware/orange-streaming/actions/runs/52636469794) was pending. Physical hardware, sustained load and native Mac acceptance remain open.
- Run `target/portable-0.2.182-encoder-timing/orange-streaming.exe` with its whole folder. The original beta installer is unchanged.

## 2026-12-30 · Windows 0.2.182 unsigned beta

[Source 3a4789b](https://github.com/jihuisoftware/orange-streaming/commit/3a4789b82b212187d075b95ba36de3f20258c428) · [Package and operator guide](windows-beta.md) · [Checks and hashes](evidence/windows-0.2.182.json)

- The per-user MSI adds **Orange Streaming 独立工作台** alongside the rooms and profile manager entries. It starts scene production with output controls visible. The portable build and team ZIP use matching executables. Team schema 26 and existing scene and playlist compatibility requirements remain unchanged.
- Verified 11 portable files, 11 MSI payload hashes, the embedded installer guard, nine node files and three matching node executables. Compared family and product codes with 0.2.181. Checked all three shortcut records and ran the extracted executable with isolated application data. The previous version's backup restored and a damaged copy was rejected. Installation, registration and upgrade on a Windows account remain separate trials.
- Independent decoding found 252 frames at 1280 × 720 and 303 frames at 1080 × 1920. Each trial matched nine AV pairs. A timed microphone trial reported two timestamp discontinuities and three skipped frames during concurrent testing. A serial rerun passed at 713 frames per output. Performance under concurrent load remains open.
- Windows passed 1,116 default Rust tests, 32 additional package and feature cases, 14 Node tests, strict Clippy and formatting. The schema upgrade and maintenance checks used temporary PostgreSQL. Two logical workers on one host played the first and third scheduled shows once each and skipped the cancelled show. Both Mac targets passed cross-target Clippy. [Hosted checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/52633020636) were pending when inspected.
- Use `target/portable-0.2.182/` or the 0.2.182 files in `target/installer/`. The packages are local unsigned test builds. Public signing, physical devices, real platforms and native Mac delivery remain open.

## 2026-12-30 · Audience poll runoffs and repeats (0.2.181 development preview)

[Source 9ff7620](https://github.com/jihuisoftware/orange-streaming/commit/9ff7620758ebdc3b0802155211b61dc6fea9b7eb) · [Operator guide](audience-polls.md#break-a-tie-or-repeat-a-question) · [Windows measurements and hashes](evidence/windows-0.2.181-poll-runoffs.json)

- Operators can run a new vote among tied leaders or repeat the current choices. Each new prompt needs its own review and display confirmation. The original feed selection and scene links stay fixed. An unsuccessful start preserves the last closed counts while the source and session remain valid.
- The Pet Street rehearsal tied options 2 and 4, continued to a runoff and repeated the reduced list. Choice 2 won the third round. The linked preview opened scene 4 while scene 1 stayed on air. All three prompts used distinct IDs and shared a single recording.
- A Windows scene room counted two synthetic chat feeds in a real local programme. The runoff finished 1 to 2. Both RTMP receivers and the MP4 decoded 718 frames each, with matching prompt and result visibility checks, no reconnections and no private ballot data in the export.
- Windows passed 1,116 default Rust tests, nine packaged cases, 14 Node tests, formatting and strict Clippy. The synthetic trial measured 25.04 fps and matched nine AV pairs. Both Mac targets passed cross-target Clippy for the affected crates. [Hosted checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/52630920041) were queued. Native Mac playback and real chat accounts remain unverified.
- Run `target/portable-0.2.181-poll-runoffs/orange-streaming.exe` with its entire folder. The original beta installer is unchanged.

## 2026-12-30 · Planned recording directory changes (0.2.181 development preview)

[Source fda59f1](https://github.com/jihuisoftware/orange-streaming/commit/fda59f18f066d45016bc5098ffd192816b0dbffe) · [Operator guide](recording-relocation.md#plan-a-one-time-move) · [Windows measurements](evidence/windows-0.2.181-planned-recording.json)

- Operators can schedule a single folder change after another interval of recording or when available space approaches the reserve. The writer rechecks the resolved destination and capacity before moving. Ordinary periodic boundaries preserve the plan. Pause, input loss and stop cancel an unclaimed request.
- The studio cancelled a 1,152 MiB threshold, then armed a five-second interval. The controller detached and the recording crossed a normal segment boundary before switching directories. Three files closed in one run. A Windows room kept both network connections. The external relay switched on its upstream keyframe.
- The FLV and MP4 trials matched all 189 and 228 received video packets and all 355 and 357 audio packets against the ordered local files. Worker tests used simulated free-space readings to check the threshold, unavailable space, a changed destination and late audio. These checks did not fill or disconnect a physical disk.
- Windows passed formatting, strict Clippy, 1,111 default Rust tests, 13 packaged cases and 14 Node tests. The 720p25 check measured 25.01 fps and matched all nine AV pairs. Both Apple targets passed cross-target Clippy for the affected crates. [Hosted checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/52628357309) were queued. Native Mac, hardware and platform acceptance remain open.
- The verified Windows preview is `target/portable-0.2.181-planned-recording/orange-streaming.exe`. Keep the entire folder together. Existing installers are unchanged.

## 2026-12-30 · Change a publishing cutoff (0.2.181 development preview)

[Source e76bf00](https://github.com/jihuisoftware/orange-streaming/commit/e76bf00f08319ec24867985668f3a98a085fad4c) · [Operator guide](publishing-windows.md#change-the-cutoff-without-interrupting-an-output) · [Windows measurements and hashes](evidence/windows-0.2.181-publishing-cutoffs.json)

- A deferred publication window can now end earlier or later without reconnecting. A later cutoff requires another review and a current worker permit. The worker keeps the original monotonic clock reference, rejects expired or replaced deadlines and records the previous and new cutoff. Input mute changes now invalidate a stale programme review.
- In a local two-receiver trial, the operator shortened a future window, extended the running landscape window by ten seconds and brought the portrait stop forward. Both stops ran after desk detachment, 25 and 26 ms after the approved times. Each destination connected once. The local recording stayed in one indexed file. After upstream loss, an external relay rejected an extension and accepted an earlier end.
- Windows passed formatting, strict Clippy, 1,106 default Rust tests, ten packaged cases and 14 Node tests. The affected crates passed cross-target Clippy for both Mac architectures. [Native checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/52625516854) were queued. Native Mac packaging and physical hardware and platform acceptance remain open.
- Both 720p25 trials matched nine AV pairs with zero missing. The peak write measured 597 ms during concurrent local trials and 4 ms when repeated alone. The short runs leave sustained disk performance unverified.
- Run `target/portable-0.2.181-publishing-cutoffs/orange-streaming.exe` with the rest of its directory. The original Windows beta installer is unchanged.

## 2026-12-30 · Native failure diagnostics and output evidence (0.2.181)

[Source 99ab4a8](https://github.com/jihuisoftware/orange-streaming/commit/99ab4a8f91a4f719b427334b1978d819e26700bd) · [Reproduction](native-playlists.md#investigate-a-native-check) · [Local results](evidence/windows-0.2.181-native-checks.json) · [Hosted checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/52622963055)

- The native runner identifies failing stages and links Rust source locations in check annotations. It retains the child exit status and rejects incomplete storage and playlist measurements. Successful notices report aggregate timing and recovery results. The workflow keeps normal log output separate from the generated annotations.
- On Windows, a reserve test failed before deliberate pressure while another target was compiling. The runner emitted exit 101 and linked the initial recording assertion. The isolated rerun passed both tests with zero retries, 40 AV pairs for locked rollover and 36 for reserve pressure. A missing decoder directory independently triggered a decoder lookup annotation.
- The existing mixer-memory worker passed six playlist controls and three receiver tests. The seven receiver cases covered both frame rates with a maximum scheduled delay of 31 ms. The workspace passed formatting, 1,103 default Rust tests and 14 Node tests.
- The new hosted run was pending when checked. [Earlier run 167](https://github.com/jihuisoftware/orange-streaming/actions/runs/52614992240) passed both Windows playlist groups. Apple silicon still had failures in the app and native media step, playlist receivers and full-image isolation. The earlier job exposed only exit codes, so the causes are unconfirmed.

## 2026-12-30 · Session mixer memories (0.2.181 development preview)

[Source daba549](https://github.com/jihuisoftware/orange-streaming/commit/daba549031801b4bb3a2c66d925427dae25fabb3) · [Operator guide](mix-memories.md) · [Windows measurements](evidence/windows-0.2.181-mix-memories.json)

- The local studio and Windows rooms can store the applied mix in A or B. Operators review sends, faders and processing before recall. The worker preserves master mute and input locks, rejects stale edits and invalidates stored levels on audio capture turnover.
- At both 25 and 30 fps the studio detached and reopened before recalling A and then B. In three half-second measurement windows both receivers measured RMS 0, 2,890 and 0. The MP4 measured 1,446, 2,890 and 1,446. The software monitor measured 0, 2,896 and 0. Both connections and the recording run stayed unchanged. The Windows room verified cancellation, overwrite, master mute, stale recall rejection and standby protection.
- Windows passed 1,103 default Rust tests, seven packaged cases, five Node tests, formatting and strict Clippy. The 720p25 synthetic trial measured 24.98 fps with nine AV pairs and zero missing. Apple silicon and Intel Mac cross-target Clippy passed for the affected crates.
- The Windows preview is `target/portable-0.2.181-mix-memories/orange-streaming.exe`. Keep the directory together. The [current native run](https://github.com/jihuisoftware/orange-streaming/actions/runs/52620366197) was queued when checked. On the earlier [c00b883 Apple silicon job](https://github.com/jihuisoftware/orange-streaming/actions/runs/52614992240/job/162817199304), the fixture edit passed but the app build and media step, playlist receiver checks and full-volume recording isolation failed. The public log endpoint returned HTTP 403. Causes and native acceptance remain open.

## 2026-12-30 · Adjusting a live scene countdown (0.2.181 development preview)

[Source b973354](https://github.com/jihuisoftware/orange-streaming/commit/b9733545efe64f3053ac9672c3d3127815585110) · [Operator guide](take-delay.md) · [Windows evidence and hashes](evidence/windows-0.2.181-take-delay.json)

- Operators in the independent studio and Windows rooms can pause a confirmed relative delay, add ten seconds, restore the approved duration or resume from the remaining sample count. The prepared scene stays locked. Each change advances the revision, rejects outdated commands and records the edit in session history.
- The studio ran past its original deadline with the desk detached. On reconnection the countdown was still paused. After a reset and resume the worker waited exactly 144,000 samples. Each receiver and the MP4 showed 214 frames before the cut at 25 fps and 257 frames at 30 fps. The room test reopened a different preview, rejected a stale release and took the original target immediately from pause.
- Windows passed 1,101 default Rust tests, six packaged tests, five report tests, formatting and strict Clippy. The packaged synthetic 720p25 check measured 25.07 fps and nine AV pairs with zero missing. Both Mac targets passed cross-target Clippy for the affected crates. Native runners, real devices and platform accounts have separate acceptance gates.
- The runnable preview is `target/portable-0.2.181-take-delay/orange-streaming.exe`. Keep the folder together. Existing installers remain unchanged.

## 2026-12-30 · Native playlist checks (0.2.181)

[Source c00b883](https://github.com/jihuisoftware/orange-streaming/commit/c00b88346b0a527707e139f650ffd2946792fcf3) · [Reproduction](native-playlists.md) · [Windows measurements](evidence/windows-0.2.181-native-playlists.json) · [Native run 167](https://github.com/jihuisoftware/orange-streaming/actions/runs/52614992240)

- Reproduced exit 101 in the trimmed ending test with `FFMPEG_BIN` unset. The default Mac package now runs six local control tests. Native CI requires a separate three-test receiver group on Windows and both Mac architectures. The extended two-pass packet audit remains available in the Mac loopback build.
- The Windows x64 portable worker passed all ten playlist cases. Seven receiver trials produced identical frame counts across both canvases and the MP4. In the recording-only trial both live audio peaks were zero. The extended audit matched 403 and 485 landscape video packets at 25 and 30 fps and verified common audio across all three outputs.
- The isolated workspace passed formatting, 1,098 default Rust tests and five Node tests. Four negative checks covered missing tools, output reuse, an invalid group and an obsolete test name. The worker came from the guided answers preview with identical Rust sources.
- New main pushes retain the active run and the newest waiting revision. Manual checks run independently. The hosted run started. Native Mac results, physical devices and accounts remain unverified here.

## 2026-12-30 · Guided presenter answers (0.2.181 development preview)

[Source cf6c4b5](https://github.com/jihuisoftware/orange-streaming/commit/cf6c4b5ec6ae3c5ac4c394ba0a221f7680225e86) · [Operator guide](guided-answers.md) · [Windows measurements and hashes](evidence/windows-0.2.181-guided-answers.json)

- Local presenters can answer a direct question using one to three approved products or knowledge entries without a chat connection. Manual preparation works offline. A model draft requires explicit selection and review. Operators can take over before generation completes or write the reply after a model error. Continuous memory and platform answer counts stay separate.
- Four recording-only studio cases covered manual drafting, a controlled model response, failure and operator takeover. A local HTTP fixture checked the selected facts and excluded a competing alias, script and unapproved material. The full-screen Windows room denied approval with a changed notebook and accepted the matching desk.
- A replacement studio desk recovered the same pending review without reconnecting either local receiver. The worker rejected changes to the scene, renderer, host, standby and previous generation, a different material selection and approval without a matching selection. The landscape stream, portrait stream and MP4 each had a signed 16-bit PCM peak of zero before approval and 14,372 during the answer.
- 1,098 default Rust tests, 43 additional local cases and five Node tests passed. Formatting, strict Windows and macOS target checks and portable verification passed. The preview is in `target/portable-0.2.181-guided-answers`. The beta installer is unchanged. Real model quality and latency, platform accounts, physical devices, long sessions and native Mac operation remain open.

## 2026-12-30 · On-air layer placement (0.2.181 development preview)

[Source 3a325e9](https://github.com/jihuisoftware/orange-streaming/commit/3a325e9dd83a6e2c4612f8d639647b72d4d01feb) · [Operator guide](live-placement.md) · [Windows measurements and hashes](evidence/windows-0.2.181-live-placement.json)

- The independent studio and Windows rooms can move and resize several unlocked pictures during a scene. Drag handles, corner presets and numeric fields stage a change. Review both canvases and confirm once. Operators can interrupt a move, undo a group or return to the current keyframe position. A new visit starts from the saved layout.
- At 25 and 30 fps, the two RTMP receivers and a clean MP4 covered 615 decoded frames and 17,633 interior colour checks. Maximum RGB channel error was 3 out of 255. A moving source mask, excluded overlay, locked patch, uninterrupted audio and scene re-entry were checked independently. Reattaching to the same studio session retained the committed position and its reversal.
- The 2D, GLB and VRM presenters changed sides on portrait RTMP and a clean landscape recording without a new renderer or connection. The opposite half contained no foreground in the sampled placement intervals. The VRM credit was visible on 42 checked RTMP frames and 42 checked recording frames.
- 1,095 default Rust tests, 42 additional local cases and five Node tests passed. Formatting, strict Windows and macOS target checks and portable verification passed. The preview is in `target/portable-0.2.181-live-placement`. The beta installer remains unchanged. Physical devices, real accounts, long runs and native macOS checks remain open.

## 2026-12-30 · Team node maintenance checks (0.2.181 development preview)

[Source b0a16a8](https://github.com/jihuisoftware/orange-streaming/commit/b0a16a82dd01c9bd0c991aacf4e17294702c89fa) · [Operator guide](node-maintenance.md) · [Windows measurements and hashes](evidence/windows-0.2.181-node-maintenance.json)

- An administrator can inspect current shows, pending transfers and the next 24 hours of bookings across team rooms before draining a node. The report proposes distinct logical nodes for planned moves and hides stale recommendations. It cannot move a show or reserve a slot.
- The desktop and PostgreSQL checks covered two teams sharing a host. The two live shows initially had distinct alternate nodes. Removing transfer support reduced coverage to one show. Removing the required voice left none. The service withheld the other team's room data, rejected the request when the reader lost administrator access and returned 128 of 129 queued entries with the full count. Assignment coverage matched exhaustive search on all 512 three-by-three graphs.
- With two local playout supervisors, the recommended node took over both loopback outputs. Both receivers decoded the first replacement picture 1,468 ms after the request. With a simulated loss after acknowledgement, the receivers decoded fallback pictures after 4,077 and 4,076 ms. Both replacements started on the frozen silent backup. The original end time was preserved, three generations were accounted for and no claims remained after stop.
- 1086 default Rust tests, 31 additional local cases and five Node tests passed. Formatting, strict Windows and macOS target checks and portable verification passed. The preview is in `target/portable-0.2.181-node-maintenance`. Database schema 26 and the beta installer are unchanged. Physical hosts, device bindings, real platforms, sustained runs and native macOS acceptance remain unverified.

## 2026-12-30 · Timed programme microphone (0.2.181 development preview)

[Source 55c13a6](https://github.com/jihuisoftware/orange-streaming/commit/55c13a612d64ef097da9442e9aec5568f35608f0) · [Operator guide](timed-microphone.md) · [Windows measurements and hashes](evidence/windows-0.2.181-timed-microphone.json)

- Local studios and Windows rooms can release a locked, active microphone for up to 5, 15, 30 or 60 seconds. The media worker restores the lock on its own. A changed mix, standby, a device change or a discontinuous programme clock can end the release early. The operator can mute at any time.
- Using synthetic capture, a five-second release lasted 5000 ms. Both RTMP recordings measured a peak of 10,926 during release and zero before and after. After swapping the audio routes, the microphone went only to the MP4. An applied mix change ended the 15-second release after 1000 ms. Corresponding MP4 peaks were 0, 10931, 0. These values are absolute signed 16-bit PCM peaks in steady measurement windows.
- 1082 default Rust tests, 38 additional local cases and five Node tests passed. The ordinary mute controls also passed with the previous beta worker. Formatting, strict Windows and macOS target checks and portable verification passed. The preview is in `target/portable-0.2.181-timed-microphone`. The beta installer is unchanged. Physical microphones, platform listening, native Mac operation and long-session behaviour remain unverified.

## 2026-12-30 · Windows 0.2.181 beta and operator holds

[Source f7de255](https://github.com/jihuisoftware/orange-streaming/commit/f7de2556d31329a8d6e858a14f5b0b50ac9c6d0f) · [Operator guide](operator-holds.md) · [Beta packaging](windows-beta.md) · [Measurements and SHA-256 digests](evidence/windows-0.2.181.json)

- A playlist can hold a product demonstration or Q&A until a local operator confirms the next prepared scene. Each visit needs a new release. An operator hold on the final item cannot authorize playlist shutdown. Format 6 carries the hold across room transfers. Earlier formats remain available for lists without it.
- After closing the desk, the programme held until the operator returned. The two-round cases checked 1173 frames at 25 fps and 1401 at 30 fps across two loopback receivers and a recording. Every decoded colour change matched its programme sample. The automatic return took exactly one second. The room rejected an old release and sealed the recording after the separately approved 48,000-sample ending.
- The unsigned MSI matched all 11 portable files. Three node executables matched the same build. The extracted desktop measured 25.04 fps in landscape and 30.03 fps in portrait. Independent decoding measured absolute A/V P95 of 0 ms over nine pairs in each recording. The team database remains at schema 26.
- 1074 default Rust tests, 43 additional local cases and five Node tests passed. Formatting and strict Windows and macOS target checks passed. Public platforms, physical devices and nodes, signing, actual installer upgrades, long sessions and native macOS execution remain pending.

## 2026-12-30 · Recording-only comment rehearsal (0.2.180 development preview)

[Source c6c6513](https://github.com/jihuisoftware/orange-streaming/commit/c6c651327052675ae6a06ec1578a3f30cb034282) · [Operator guide](comment-rehearsal.md) · [Windows measurements and hashes](evidence/windows-0.2.180-comment-rehearsal.json)

- The independent studio and Windows scene rooms can rehearse with three simulated viewers. An operator can shortlist or mute questions, preview and confirm a question card, withdraw questions, or approve a presenter reply. A recording with a reserved output refused both a synthetic card and an answer request before any connection.
- The presenter recording had a peak of 0 before approval and 14256 after approval in signed 16-bit audio. Withdrawing the first question invalidated the old approval. The two rehearsal events produced zero platform answer records.
- In the independent studio the upper region had 121 bright pixels and 50 accent pixels during display. Both counts returned to zero on resuming recording and the old edit was rejected. In a room, withdrawing a question cleared the lower region. The separate 720p25 synthetic check measured 25.05 fps and 0 ms absolute P95 across 9 audio/video pairs.
- 1069 default Rust tests, 40 additional local cases and five Node tests passed. Formatting, strict Windows and macOS target checks and portable verification passed. The preview is in `target/portable-0.2.180-comment-rehearsal`. The installer is unchanged. Provider credentials, physical devices, native Mac execution, migration and long-session acceptance remain unverified.

## 2026-12-30 · Local viewer mutes (0.2.180 development preview)

[Source 8740344](https://github.com/jihuisoftware/orange-streaming/commit/8740344e7b271aada948a3ee882e071ddd819fba) · [Operator guide](viewer-mutes.md) · [Windows measurements and hashes](evidence/windows-0.2.180-viewer-mutes.json)

- Both local desks can confirm a mute from a pending question or an active selection. A mute removes that account's questions from the current chat and withdraws related selections and comment cards. The other destinations and valid poll ballots stay independent. Disconnecting releases local markers.
- The studio rejected a stale approval after a mute, then voiced an approved answer from another source with the same simulated account ID. Both receivers and the MP4 had preapproval audio peaks of 0, 0, 0. A separate card exercise verified the matching graphic disappeared on all three outputs. The Windows room test used only destination two, with no presenter or model. Unmuting admitted a fresh comment while rejecting a replay.
- 1065 default Rust tests, 40 additional local cases and five Node tests passed. Formatting, strict Windows and macOS target checks and portable verification passed. The preview is in `target/portable-0.2.180-viewer-mutes`. The 0.2.180 installer remains unchanged. Synthetic chat does not establish real channel authorization or platform behaviour. Native Mac, physical device and long-session acceptance remain pending.

## 2026-12-30 · Windows 0.2.180 beta

[Source 36bb645](https://github.com/jihuisoftware/orange-streaming/commit/36bb645247d69e8941ced24f58b3e4c503164dd3) · [Build, verify and run](windows-beta.md) · [Package hashes and regression results](evidence/windows-0.2.180.json)

- One packaging command produced the unsigned per-user MSI, portable workspace, team node ZIP, checksums and a release receipt. The MSI matched all 11 portable payload files and the embedded guard. The ZIP matched the three shared executables. The MSI shares its upgrade family with 0.2.179 and has a different product ID. No installation or upgrade was performed.
- The extracted desktop recorded landscape 720p25 and portrait 1080p30 at 25.03 and 30.02 fps. FFmpeg decoded 252 and 302 video frames and found nine audio and picture pairs per file. The report-only case retained no movie. The existing profile was untouched and a missing worker was rejected.
- The regression included scheduled routes and playlists, simultaneous landscape and portrait delivery, clean recording, image changes, monitoring, recovery, 2D, GLB and VRM overlays and isolated team playout. The packaged service used schema 26 and passed the database migration checks. 1058 default Rust tests, 46 additional local cases and five Node tests passed. Formatting and strict Windows and macOS target checks passed. Actual platform, device, physical node, longevity, signing, installation and macOS runtime acceptance remain open.

## 2026-12-30 · Independent publishing windows (0.2.179 development preview)

[Source 4561061](https://github.com/jihuisoftware/orange-streaming/commit/456106177c6ac92e73510be64d5227efa882c248) · [Operator guide](publishing-windows.md) · [Windows measurements and hashes](evidence/windows-0.2.179-route-windows.json)

- A running deferred studio session can reserve separate start and stop times for disjoint groups. The worker holds both deadlines from approval. An active window can end early without removing the cutoff from another group. A generic cancellation cannot leave a running window on air indefinitely.
- The detached Windows studio sent a landscape route during seconds 0–10 and a portrait route during seconds 3–16. Both receivers connected once with zero retries. Local decisions were 4–10 ms after the selected instants. These are measurements from a short loopback run and exclude player latency. A second run verified stale and generic cancellation rejection and explicit early stop. Both source recordings and all three receiver recordings were decoded.
- 1055 default Rust tests, 33 additional local cases and five Node tests passed. Formatting, strict Windows and macOS target checks and portable verification passed. The preview is in `target/portable-0.2.179-route-windows`. The installer is unchanged. Real platforms, physical devices, long runs and macOS runtime acceptance remain open.

## 2026-12-30 · Scheduled publishing in a running studio session (0.2.179 development preview)

[Source 95993a5](https://github.com/jihuisoftware/orange-streaming/commit/95993a564bf3de0f40a3b5fdc36640d295132dec) · [Operator instructions](timed-publishing.md) · [Windows measurements and hashes](evidence/windows-0.2.179-timed-publishing.json)

- A deferred session can schedule an explicit enable or stop for a subset of its reserved routes. The worker checks the programme before enabling. A changed review, missed start or large time jump prevents activation. Scheduled stops remain independent of input health.
- The studio enabled two local destinations while detached, later stopped one in the background and kept the other connection and one continuous recording. A mixer edit cancelled an earlier approval. The relay required fresh confirmation after an upstream reconnect and completed a scheduled stop after input loss. Seven local files were inspected and decoded.
- Across these two short runs the worker acted 6–91 ms after the requested instants. These measurements exclude transport and player latency. 1053 default Rust tests, 36 additional local cases, five Node tests, formatting, strict Windows and macOS target checks and portable verification passed. The preview is in `target/portable-0.2.179-timed-publishing`. The installer is unchanged. Actual accounts, devices, long runs and macOS runtime acceptance remain open.

## 2026-12-30 · Scheduled scene playlists (0.2.179 development preview)

[Source e22586f](https://github.com/jihuisoftware/orange-streaming/commit/e22586ff36b4c4cf904ddbf3dadf6aa713e95c17) · [Operator guide](timed-playlist.md) · [Windows evidence and hashes](evidence/windows-0.2.179-timed-playlist.json)

- A running studio or Windows room can hold its current picture until a confirmed playlist start. Only the first visit uses the selected instant. Stop, standby and a missed start revoke the run and its final shutdown action. Presets keep no launch time.
- The detached Windows studio triggered 18 ms after the scheduled instant at 25 fps and 1 ms after it at 30 fps. In both short trials, four cuts were exactly 48,000 samples apart across two rounds. Two loopback receivers and a recording matched the journal across 2103 decoded frames. Trigger measurements exclude platform playback.
- The room test cancelled a scheduled run before its first cut, rejected a stale command and started another run early. The worker completed four visits and sealed the recording after the desk closed. 1048 default Rust tests, 37 additional local cases and five Node tests passed, as did formatting, strict Windows and macOS target checks and portable verification. The preview is in `target/portable-0.2.179-timed-playlist`. The installer is unchanged. Real devices, public channels, long sessions and macOS execution remain pending.

## 2026-12-29 · One-time local scene changes (0.2.179 development preview)

[Source 1234f02](https://github.com/jihuisoftware/orange-streaming/commit/1234f02c4f7162d553dce5ff96b386059d6e0a31) · [Scheduling guide](clock-takes.md) · [Windows measurements and hashes](evidence/windows-0.2.179-clock-take.json)

- The studio and Windows room desk resolve a chosen local time to one UTC instant with the original offset. Both check the schedule before confirmation. The media worker checks it again before and after device activation. Standby, missed deadlines and large clock changes cancel the take.
- Two short Windows runs used a delayed confirmation and a detached desk. The local worker triggered 8 ms after the target at 25 fps and 20 ms after it at 30 fps. The two loopback receivers and recording matched the programme cut across 1695 decoded frames. These observations exclude platform playback. The room test covered cancellation, stale requests, standby and manual advance after reattaching, with no second take.
- 1043 default Rust tests, 36 additional local cases and five Node tests passed, along with formatting, strict Windows and macOS target checks and portable verification. The preview is in `target/portable-0.2.179-clock-take`. The installer is unchanged. External devices, real channels, long sessions and macOS execution remain open.

## 2026-12-29 · Recover interrupted video encoders independently (0.2.179 development preview)

[Source f6ae057](https://github.com/jihuisoftware/orange-streaming/commit/f6ae0571355a3bc19bd8150edecd7974ecabaab2) · [Recovery guide](recording-encoder-recovery.md) · [Windows evidence and hashes](evidence/windows-0.2.179-encoder-recovery.json)

- Multi-picture sessions now use one 55 ms wait budget across video encoders. Each encoder can have one outstanding request. The worker discards late pictures, retries a returned codec failure on the same thread and waits for a keyframe at the current programme timestamp. A recording using the interrupted picture starts another part. The desk and history distinguish the public and clean pictures on the same canvas.
- Windows test binaries used real local codecs with 630 ms delays and injected failures. In 540p25 the healthy landscape sender's largest sampled video write gap was 74 ms. The three recovered clean parts contained 252 decoded frames and no red public marker. Portrait recovery respected emergency cover. In 540p30 the primary landscape output and its recorder recovered twice. The healthy portrait sender's largest sampled video write gap was 98 ms. All six MP4 parts decoded and both sessions kept their connections.
- The packaged worker passed separate 720p25 and 720p30 local receiver checks. 1037 default Rust tests, 34 additional local cases and five Node tests passed, along with formatting, strict Windows and macOS target checks and portable verification. The preview is in `target/portable-0.2.179-encoder-recovery`. The installer is unchanged. Driver faults, physical devices, public channels, long sessions and macOS runtime testing remain open.

## 2026-12-29 · Parallel video encoding and slowest-frame timing (0.2.179 development preview)

[Source d30c805](https://github.com/jihuisoftware/orange-streaming/commit/d30c805c6c4aa62fd69f88b25d0de4f61118be04) · [Operator guide and reproduction](parallel-encoding.md) · [Windows measurements and hashes](evidence/windows-0.2.179-parallel.json)

- The secondary native encoder and private clean encoder process their own buffers while the primary picture is encoded. The programme thread retains delivery and audio control. Both desks and the native trial report now identify the input, composition and output times of the same slowest frame.
- On this Windows host, the mean local publish interval fell at 25 fps from 10.56 to 5.04 ms and at 30 fps from 10.27 to 5.03 ms. These are two short runs per rate per build with two 720p loopback publishers and one clean file. Each run checked the markers, flashes and packet timing of all three outputs, including 2190 decoded frames on the new worker. Other machines and workloads may differ.
- A separate single-output 720p25 trial averaged 24.99 fps with 9 complete sync pairs. The Intel Mac single-output performance gate remains open. 1034 default Rust tests, 31 additional local cases, five Node tests, formatting, strict Windows and macOS target checks and portable verification passed. The preview is in `target/portable-0.2.179-parallel`. The installer is unchanged. Device, account, longevity and Mac runtime testing remain pending.

## 2026-12-29 · Detect black or still output pictures (0.2.179 development preview)

[Source be60c19](https://github.com/jihuisoftware/orange-streaming/commit/be60c19da0d0d1ab98ea8d775f9a3b93a7c3c8cd) · [Operator instructions](picture-watch.md) · [Windows measurements and hashes](evidence/windows-0.2.179-picture-watch.json)

- The local studio and room mixer can watch landscape publishing, portrait publishing and the recording independently. Each check starts disabled. The worker samples the final local picture before encoding. Acknowledgement affects just the current incident. A new picture, a pause or standby ends the interval.
- At 25 and 30 fps, a still green overlay triggered a landscape still alert. Both portrait and the clean recording triggered black alerts. All six timers fired after exactly 144,000 samples (three seconds). The worker continued while detached. Exported recovery timestamps matched the cut to blue on all three outputs. The receivers and recording yielded 1332 decoded frames. Both connections stayed open. A separate room test verified the pause boundary, standby and two completed recording parts.
- 1030 default Rust tests, 30 additional local cases and four Node tests passed. Formatting, strict Windows and macOS target checks and portable verification passed. The Windows preview is in `target/portable-0.2.179-picture-watch`. The installer is unchanged. Actual devices, public channels, long sessions and macOS runtime acceptance remain pending.

## 2026-12-29 · Replace images across a room (0.2.179 development preview)

[Source ba8f044](https://github.com/jihuisoftware/orange-streaming/commit/ba8f0441f361363269a95cadc0d1c3d3efdc202d) · [Operator instructions](image-replacement.md) · [Windows measurements and hashes](evidence/windows-0.2.179-image-swap.json)

- Replace a subset of still layers and individual slideshow pages from one draft. The operator can check both canvas orientations, cancel without importing the candidate or undo the confirmed change in one step. A change to shared mask coverage blocks the entire edit.
- The Windows receiver test replaced four occurrences in two scenes. A locked third scene supplied the new image. The first take was blocked during review. Both RTMP connections stayed open. Across 807 decoded frames at 25 and 30 fps, both receivers and the clean recording kept the old colour until the requested cut and the new colour afterwards. No red marker escaped the centre mask.
- 1026 default Rust tests, 33 additional local cases and four Node tests passed. Formatting, strict Windows and macOS target checks and portable verification passed. The Windows preview is in `target/portable-0.2.179-image-swap`. The installer is unchanged. Real devices, public channels, long runs and macOS runtime acceptance remain open.

## 2026-12-29 · Reconnect one live publisher (0.2.179 development preview)

[Source f62c071](https://github.com/jihuisoftware/orange-streaming/commit/f62c07122b62c74fb34959ab2317a551cbcdb733) · [Operator instructions](manual-reconnect.md) · [Windows measurements and hashes](evidence/windows-0.2.179-reconnect.json)

- Confirm a reconnect for one active destination in the studio or Windows room. The worker retires that connection before opening its replacement. Old confirmations cannot affect another destination or a later connection. The new connection requires a fresh viewing check. A platform may end its event when the socket closes.
- At 25 and 30 fps the portrait output and the downstream relay reconnected independently. The landscape connection and local recording continued. All 12 local files began on keyframes. FFprobe checked 1,623 frames. The local sender history recorded 49, 294, 56, 321 ms gaps across four restarts.
- With the second receiver unavailable the Windows room entered retry. A replacement FFmpeg listener decoded the expected image 1,663 ms after launch. The other route stayed connected and the local MP4 closed successfully. This timing describes local loopback only.
- Windows x64 passed 1,021 default Rust tests, 32 extra integration checks and four Node tests. Both relay regressions now use [independent fixture directories](https://github.com/jihuisoftware/orange-streaming/commit/e976915550651af876234ce7f02df86febcb22b2). Strict Clippy passed on Windows and both Mac targets. Use `target/portable-0.2.179-reconnect`. The installer and node archive are unchanged. Real platforms, long runs, physical failover and native Mac operation remain pending.

## 2026-12-29 · Warn on sustained silence (0.2.179 development preview)

[Source 748ce1c](https://github.com/jihuisoftware/orange-streaming/commit/748ce1c1a336e86539674a13499161b1873898cf) · [Operator instructions](silence-watch.md) · [Windows measurements and hashes](evidence/windows-0.2.179-audio-watch.json)

- The independent studio and Windows room console can watch stream and recording audio separately. Each warning is opt-in for this session. The worker continues while the studio is detached. Acknowledgement changes no mixer settings.
- At 25 and 30 fps, each of the four warnings opened exactly 144,000 programme samples after the corresponding send was silenced. The public mix recovered after 9,600 samples of sustained sound. Two local receivers and an MP4 per rate showed a maximum quiet peak of 0 and a minimum audible peak of 4,100. AAC timestamps deviated by at most 667 µs from the packet clock.
- In the Windows room, pausing recording interrupted only that timer. Both receivers remained connected and standby suspended both warnings. Session history and the structured export retain incident and recovery events.
- Windows x64 passed 1,017 default Rust tests, 31 extra integration checks and four Node tests. Strict Clippy passed for Windows and both Mac targets. Use `target/portable-0.2.179-audio-watch`. The current MSI and node ZIP are unchanged. The warning measures local mix levels. Platform playback, real devices, long-duration and native Mac checks remain pending.

## 2026-12-29 · Windows 0.2.179 beta and team database checks

[Source cd4345a](https://github.com/jihuisoftware/orange-streaming/commit/cd4345a797ab343bcfb7a1d0a62873b210094809) · [Upgrade instructions](team-upgrades.md) · [Test measurements and package hashes](evidence/windows-0.2.179.json)

**Team deployments use schema 26.** Back up PostgreSQL and route files before upgrading. Use `check-database` for a read-only report. Start each service and worker with `--require-current` to prevent implicit migration. Normal startup without that flag still applies pending changes.

- The isolated schema 25 fixture reported one active show, one due slot, one upcoming slot and one recent worker. A forced index creation failure rolled back the preceding table change. After the conflict was removed, only one of two concurrent explicit upgrades applied migration 26. All four schedules survived and strict service startup succeeded.
- The Windows portable folder, MSI and node ZIP were built with matching service binaries. WiX extraction confirmed all 11 MSI files against the portable manifest and the guard against the compiled DLL. The 0.2.178 and 0.2.179 installers have the same upgrade family and different product IDs. The ZIP contains three matching executables. The packages are unsigned.
- Windows x64 passed 1,013 default Rust tests, 32 additional integration checks and four Node tests. Strict Clippy passed on Windows and both Mac targets. Local checks included rescheduling across a service restart, alert upgrades from schemas 24 and 25, presenter handback, dual receivers and recording.
- Outputs are in `target/portable-0.2.179` and `target/installer`. No installation, in-place upgrade, removal or changes to an existing team database were performed. Signing, native Mac, physical failover, real devices, accounts and long-duration trials remain pending.

## 2026-12-29 · Find and reschedule a team broadcast (0.2.178 development preview)

[Source abdf057](https://github.com/jihuisoftware/orange-streaming/commit/abdf057f2061c077844b32bca72c6dfddc2f4288) · [Operator and upgrade instructions](rescheduling.md) · [Windows evidence and checksums](evidence/windows-0.2.178-retime.json)

**Back up PostgreSQL and route files before starting the team service or a worker.** This preview upgrades team databases to schema 26. The earlier series preview has the same application version and uses schema 25.

- Members can retrieve an exact ID, page through a room or reopen a whole series. An operator can move one unclaimed show while retaining its ID, duration, original rates and frozen programme.
- The disposable database upgraded from schema 25. Five pages returned all 240 shows in descending ID order. One of two competing changes succeeded. Destination overlap, a hard budget limit and stale controls left the existing booking intact. The alert watch followed all three successful time changes.
- Alert upgrades from schemas 24 and 25 produced 139 and 140 distinct entries respectively. The [corrected regression](https://github.com/jihuisoftware/orange-streaming/commit/10b95b60ef6b5737c7514ad2082f02368e8c0454) accounts for one pending failure already tracked by schema 25. A normal ending generated no alert on either path.
- Two workers on one PC started the first and third shows exactly once each after the service restarted. The second had zero attempts. The third used the revised start four seconds later than planned. Landscape and portrait receivers each decoded 252 frames on the first show and 245 on the third.
- Windows x64 passed 1,012 default Rust tests, 31 additional integration checks and four Node tests. Strict Clippy passed for Windows and both Mac targets. The portable preview and node ZIP have matching workers. Native Mac, platform accounts, physical failover, installer and long-duration checks remain pending.

## 2026-12-29 · Daily and weekly team bookings (0.2.178 development preview)

[Source 6302a4e](https://github.com/jihuisoftware/orange-streaming/commit/6302a4e70b2cd58ec75e276a1437dd371a9234c6) · [Operator instructions](booking-series.md) · [Windows measurements and hashes](evidence/windows-0.2.178-series.json)

- Inspect and submit 2–31 dates from a saved room. The desktop resolves each local start separately, flags clock changes that produce missing or ambiguous times and presents the monthly commitments. The service checks the complete batch in one transaction. Each accepted show can be cancelled separately.
- Two simultaneous requests returned the same four IDs. A hard budget denial and a destination conflict on the last date each left zero new bookings, rate reservations or audit entries. A separate 31-show submission took 382 ms in this local test. A retry created no additional shows.
- The local playout test used two worker processes on one PC and three ten-second slots. After a room edit and a service restart, shows 1 and 3 each ran once with the frozen opening. The cancelled middle show had zero attempts. Both the landscape and portrait receivers decoded 240 frames from the first show and 245 from the third.
- Windows x64 passed 1,011 default Rust tests, 25 additional integration checks and four Node tests. Strict Clippy passed on Windows and both Mac targets. Use the matching desktop and team service from `target/portable-0.2.178-series`. The existing installer and database schema are unchanged. Real platform, physical node, long-duration and native Mac checks remain pending.

## 2026-12-29 · Return to a prepared rundown segment (0.2.178 development preview)

[Source 2192dda](https://github.com/jihuisoftware/orange-streaming/commit/2192ddada4cc2e79c1f36d5c96399916e118ba70) · [Operator instructions](host-return.md) · [Windows measurements and hashes](evidence/windows-0.2.178-host-return.json)

- After F7, prepare another rundown segment while the human presenter remains in control. Confirm to start it at the beginning. Ordinary return keeps the original position and pause state. Reopening the Windows room controls preserves the prepared selection.
- At 25 and 30 fps the studio returned directly to the third segment. Its first audio block matched the encoder handoff at samples 203,520 and 204,800 respectively on the 48 kHz clock. Both RTMP connections stayed open. All 10 stale, mismatched or premature requests were rejected.
- The two local receivers and the recording had a maximum absolute peak of 0 inside the measured takeover windows with all other audio off. The maximum frame timestamp deviation was 0.667 ms. Separate ordinary return tests checked speech, silence, captions and product headings for the three bundled presenters.
- Windows x64 passed 1,007 default Rust tests, 29 additional integration checks and four Node tests. Strict Clippy passed on Windows and for both Mac targets. The verified portable build is in `target/portable-0.2.178-host-return`. Installers are unchanged. Microphone and model interaction, platform accounts, long runs, physical failover and native Mac operation remain pending.

## 2026-12-29 · Review an instant replay during the show (0.2.178 development preview)

[Source 50db13b](https://github.com/jihuisoftware/orange-streaming/commit/50db13be75ad89f0d1d2356b1d11e8a23bf52643) · [Operator instructions](instant-replay.md#review-a-saved-replay-during-the-show) · [Windows measurements and hashes](evidence/windows-0.2.178-live-review.json)

- Open a completed replay from the current recording in the studio or Windows room. Pause, seek and inspect the waveform without opening speakers. Saving again keeps the first clip on screen until the operator selects the new one. The review window can still appear in a shared desktop capture.
- At 25 and 30 fps the studio recorded a green clean feed with a private tone. Independent decoding found the public red overlay on all 1,262 frames across the four local receiver files. Public audio peaked at 0. The two originals and four replay files retained the clean picture and peaked at 4,155 or more.
- In a Windows room the recorder stayed paused at 4.224 s while the operator viewed a saved clip with an empty buffer. Both connections remained active through resume and both recording segments closed. After an earlier test exposed overlapping controls, the player now opens on the opposite side of the screen.
- Windows x64 passed 1,003 default Rust tests, 36 additional integration checks and four Node tests. Strict Clippy passed on Windows and for both Mac target architectures. The verified preview is in `target/portable-0.2.178-live-review`. The existing installer is unchanged. Native Mac, real accounts, physical devices, multi-node failover and long-duration checks remain pending.

## 2026-12-29 · Rehearse an unsaved excerpt (0.2.178 development preview)

[Source c565428](https://github.com/jihuisoftware/orange-streaming/commit/c5654281c5b006a5329cb18d4fd53e07872252ac) · [Controls and checks](media-trim.md#loop-before-applying) · [Windows measurements and hashes](evidence/windows-0.2.178-excerpt.json)

- Mark an in point and an out point, then preview the selection on repeat. The desk blocks manual takes until the original or applied range reopens. Returning keeps the proposed points. Applying preserves the original repeat setting and supports undo.
- Pausing during a late read now keeps a decoded frame available for marking. A pending seek still waits for a real frame. Progress labels no longer move the pause and restart buttons. Four focused tests passed six consecutive rounds. Both defects reproduced independently, though the exact cause of the earlier intermittent failure remains uncertain.
- At 25 and 30 fps the operator preview looped the green 19.300–20.300 s selection twice. Captions appeared on all 102 sampled preview frames. The two local receivers and recording retained the red programme across 693 decoded frames. The strongest preview tone measured 3.62 against a limit of 120. Both connections stayed open and the draft remained unchanged.
- Windows x64 passed 1,000 default Rust tests, 35 additional integration checks and four Node tests. Strict Clippy passed for Windows and both Mac targets. The verified portable preview is in `target/portable-0.2.178-excerpt`. Existing installers are unchanged. Native Mac, live devices, platform accounts, physical failover and endurance remain pending.

## 2026-12-29 · Monthly team usage by room (0.2.178 development preview)

[Source badceb7](https://github.com/jihuisoftware/orange-streaming/commit/badceb711f1651aeb54571438c7a528ad50b813f) · [Usage controls and checks](room-usage.md) · [Windows measurements and hashes](evidence/windows-0.2.178-room-usage.json)

- The team desk compares rooms across the entire selected UTC month. Operators can rank by costs including reservations, programme time or retries. The review filter identifies partial and unmetered observations or rejected checkpoints. Opening a room resets the individual show cursor. The comparison and CSV retain the original per-show rounding rules.
- A temporary PostgreSQL service held two teams. The first team had 22 rooms and 122 synthetic shows. The room pages contained 20 and two entries, independently of the 100 and 22 individual shows on the detail pages. All room sums matched CSV show rows. Three rooms needed review. The fixture recorded 157 fen with another 137 reserved. Checks covered cross-team refusal, viewer revocation and missing GPU readings.
- The original 0.2.178 node ZIP declared schema 14 even though the service used 25. The preview manifest and the migration array now share a constant. The extracted manifest and the temporary database both reported 25. The three node binaries matched the portable files. No migration was added.
- Windows x64 passed 996 default Rust tests (316 ignored), four Node tests and 28 additional integration executions. Formatting and strict Windows and macOS cross-target Clippy passed. An early CSV test incorrectly parsed a blank unmetered amount as a number. The corrected test requires a blank and checks the separate count. A paused media trim test failed once in parallel and passed in isolation and with two test threads. Its cause remains unknown.
- The desktop and server are in `target/portable-0.2.178-room-usage`. Use the matching ZIP in `target/installer/room-usage`. The existing MSI is unchanged. Production operations, installation, physical inputs, real platforms and native Mac execution remain pending.

## 2026-12-29 · 0.2.178 Optional platform status checks

[Source 6ae8b54](https://github.com/jihuisoftware/orange-streaming/commit/6ae8b54a791e848bf46bae9fca8c4655d56b1a7d) · [Operator controls and regression steps](platform-watch.md) · [Windows measurements and hashes](evidence/windows-0.2.178-platform-watch.json)

- YouTube and Twitch comment connections can check platform status every one, three or five minutes. Each destination starts with automatic checks off. The desk shows changes outside the collapsed inbox, respects retry limits and cancels the watch on connection changes. A result cannot start or stop a broadcast or register a viewing observation.
- The packaged worker ran a presenter-free scene with two loopback receivers and one MP4. Local HTTP and WebSocket fixtures both reported live on the first request. With the inbox collapsed, the second responses arrived after 60088 ms. An ended YouTube video stopped its watch. Twitch reported an inactive channel and the operator stopped that watch manually. Each fixture received two lookups. The YouTube collector delivered 59 more page responses during the interval.
- Video packet timestamps stayed continuous at 25 fps across the landscape receiver, portrait receiver and recording (1562, 1562, 1562 frames respectively). Both original connections and the same recording run remained active. The viewing log stayed empty. Deterministic tests covered longer intervals, query failures, retry deadlines, authorization changes and cancellation in studio and room controls.
- Windows x64 passed 993 default Rust tests (315 ignored), four Node tests and 42 additional integration executions. Concurrent development changed the shared workspace during an earlier run. The counted workspace and integration tests used a clean export of the linked release revision. Formatting, strict Windows and macOS cross-target Clippy and package verification passed.
- Windows portable, MSI and node builds are available for local testing. Real account authorization, public playback, physical capture, installation, prolonged operation and native Mac execution remain pending.

## 2026-12-29 · 0.2.177 Microphone and presenter compression

[Source fb6e1cb](https://github.com/jihuisoftware/orange-streaming/commit/fb6e1cbd44062613504266e1088568a94bd132eb) · [Controls and verification](speech-compression.md) · [Windows measurements and hashes](evidence/windows-0.2.177-speech-compression.json)

- Both speech inputs have optional threshold, ratio, attack and release controls. Each output bus measures and processes only the speech sent to that bus. The controls default to bypass. The full-screen presenter retains its programme fader and send switches. Unit tests covered sample timing, the soft knee, muting, device resets, the final limiter, the rehearsal recorder and desktop controls.
- With a shared synthetic input, the stream received microphone audio and the MP4 received system audio. Across bypass, compression and bypass, the two loopback receivers both measured peaks of 10966, 2902, 10806. System peaks were 11267, 11239, 11261. The compressed microphone meter indicated 11.5 dB of gain reduction.
- A continuous presenter test tone at 25 and 30 fps passed through five live settings per run. FFmpeg checked 660 frames and 1128 audio packets. The largest amplitude errors were 9 in 30 encoded windows and 1 in 10 monitor windows, relative to a dry amplitude of 6,000. The isolated recording measured 0 at the tone frequency while the stream and monitor remained audible.
- An early assertion treated an identical retry as a conflicting edit when returning to bypass. The final test checks both cases. An identical retry retains the applied revision. Changing the mute flag on a stale revision is rejected.
- Windows x64 passed 987 default Rust tests (314 ignored), four Node tests and 41 additional integration executions. Formatting, strict Windows and macOS cross-target Clippy, 11 portable files and nine node files passed verification. The separate Pet Street application was excluded.
- The Windows portable directory, MSI and node ZIP are ready for local testing. Tests used synthetic speech signals and a local capture relay. Physical microphone performance, subjective listening, real accounts, extended operation, installation and native macOS execution remain pending.

## 2026-12-29 · 0.2.176 Change recording folders during a show

[Source 7554c03](https://github.com/jihuisoftware/orange-streaming/commit/7554c038d265bb4cb2aace1299d1e17cfa4782e1) · [Operator guide and regression steps](recording-relocation.md) · [Windows measurements and hashes](evidence/windows-0.2.176-recording-relocation.json)

- Both local desks can probe a new directory, confirm within 30 seconds and start a new file at an eligible keyframe. The recorder retains its run, view, audio routing and rolling policy. A refused initial write keeps the keyframe available for the original file. Unit tests covered missing and aliased directories, a simulated reserve failure, a partial first write, cancellation, late AAC, pause and resume, and retention across directories.
- At 25 fps in FLV and 30 fps in MP4, the folder change and a subsequent normal split produced six complete files. All 306 video and 522 audio packets matched the two local receivers in order. The largest AAC spacing deviation across 4 joins was 0.667 ms. The recording run, monitoring epoch, connection and bookmark associations stayed intact.
- A controlled external encoder supplied a keyframe every 75 frames. The request was still pending at 1680 ms and the two files decoded to 75 and 35 frames. Four saved replay clips used the new locations and the private recording mix. The Windows room test retained both publishing connections. The independent studio test used recording only.
- Windows x64 passed 979 default Rust tests (312 ignored), four Node tests and 46 additional integration executions. Formatting, strict Windows and macOS cross-target Clippy and the portable and node package checks passed. Regression coverage included injected storage pressure, prior-service upgrades, local room transfer, scene transitions and presenter recovery. The separate Pet Street application was excluded.
- The Windows portable build, MSI and node ZIP are ready for local testing. Storage tests used disposable directories on one machine. File selection was supplied at the picker boundary. Physical drive changes, real disk exhaustion, public accounts, prolonged sessions, installation and native macOS execution remain pending.

## 2026-12-29 · 0.2.175 Directional cover and reveal transitions

[Source b05b46a](https://github.com/jihuisoftware/orange-streaming/commit/b05b46aaf5b4eff0086610637eb723ac25d6e46e) · [Slides and verification](slide-transitions.md) · [Slide tour](../assets/templates/SlideTour.orange-playlist) · [Windows measurements and hashes](evidence/windows-0.2.175-slide-transitions.json)

- The upper scene can slide in or out in four directions. The lower scene stays in place and receives a soft edge shadow. Manual takes, rehearsal and playlists share the renderer. Playlists with a slide require format 5. Earlier effect sets retain their own minimum reader. This build also includes scene recall and manual recovery of pending comment drafts from the two development previews.
- At 25 and 30 fps, FFmpeg decoded 1,803 frames across four loopback receivers and two local recordings. All eight movements used distinct colour quadrants. The maximum channel error was 4 on the 8-bit scale across 874,800 sampled cells away from resampling and shadow edges. Coordinate-tagged unit tests checked the shadow and the exact source pixels on small, odd, wide and tall layouts.
- Across 144 audio windows the largest shared-tone amplitude error was 0.37% relative to the reference. The largest absolute fade error was 0.28 percentage points. The programme clock kept the shared file playing. The recorded nine-step example required confirmation and used 38,400 samples per slide with a 96,000-sample hold between transitions.
- Windows x64 passed 974 default Rust tests (307 ignored), four Node tests and 55 additional integration executions. Formatting and strict Windows and macOS cross-target Clippy passed. Regression runs included scene switching, external relay, presenter recovery, a Windows-only room transfer, local PostgreSQL isolation and upgrade from the 0.2.174 service. The separate Pet Street application was excluded.
- The Windows portable directory, MSI and node ZIP are ready for local testing. The portable manifest verified 11 files and the node package verified nine. All three node executables matched the portable files. Public platform playback, real capture hardware, extended sessions, signed installation and native macOS migration remain pending.

## 2026-12-29 · Recall recent scenes for preview (0.2.174 development preview)

[Source 71d3784](https://github.com/jihuisoftware/orange-streaming/commit/71d3784c9d2280616328dca56870e00ce436b441) · [Scene recall and regression steps](scene-recall.md) · [Windows measurements and hashes](evidence/windows-0.2.174-scene-recall.json)

- The local media worker keeps the six most recent distinct scenes that left the programme. The operator can select a matching saved layout for preview and take it separately. The list excludes the current scene and unfinished transitions. A changed layout or active device binding prevents recall. Opening the list suspends F9.
- The studio switched from red to blue at 2360 ms and back to red at 4800 ms. The Windows room switched at 1120 ms and 2560 ms. A fresh room control panel rejected an edited draft with the same ID, then selected and preloaded the matching layout.
- FFmpeg decoded 768 frames at 25 fps across four local receivers and two MP4 files. All 261 initial frames, 291 frames between takes and 216 return frames matched the expected colour and programme interval. Both tests kept the original connections and one continuous recording each.
- Windows x64 passed 971 default Rust tests (305 ignored), four Node tests and 44 additional integration tests. Formatting of the three edited packages, strict Windows Clippy, Apple Silicon and Intel Mac cross-target Clippy and verification of the 11 portable files passed. The separately developed Pet Street application was excluded.
- The development package is in `target/portable-0.2.174-scene-recall`. The 0.2.174 installer is unchanged. Device matching used synthetic window identifiers. Physical capture, platform accounts, long sessions, installation and native Mac execution remain pending.

## 2026-12-29 · Local comment drafting recovery (0.2.174 development preview)

[Source 09e94dd](https://github.com/jihuisoftware/orange-streaming/commit/09e94dd90840690458897769157a5c3ad6d20600) · [Operator controls and tests](draft-recovery.md) · [Measurements and hashes](evidence/windows-0.2.174-draft-recovery.json)

- An operator can stop a pending model request and fill the answer manually. Model errors also open a blank review. The original question, selected materials, connection and deadline stay in force. The session log distinguishes these two paths from a direct manual answer.
- A local HTTP 500 fixture reproduced a failed generation request in the studio. The manual editor appeared after 288 ms with both chosen entries and the original question. The second fixture held generation open while the Windows room operator stopped it. Both tests checked that a single request was made and the resulting approved line stayed out of conversation memory.
- FFmpeg decoded two local receivers and one recording per case. All six preapproval windows had peak zero. The approved peaks were 23,617 in the studio and 10,117 in the room. A separate run with the installed model reached normal review in 4877 ms. The underlying cause of the earlier model service error remains unknown.
- Windows x64 passed 968 default Rust tests (303 ignored), four Node tests and 26 additional integration executions. Checks included formatting of the three edited packages, Windows Clippy, Apple Silicon and Intel Mac cross-target Clippy, and verification of all 11 portable files. The separate Pet Street application under development was excluded.
- The Windows preview is in `target/portable-0.2.174-draft-recovery`. The existing 0.2.174 installation packages are unchanged. Synthetic comments and local outputs cover the workflow. Real accounts, listening checks, long sessions, native macOS runs and installer acceptance remain pending.

## 2026-12-29 · 0.2.174 One-shot presenter backup recording

[Source 3bddb19](https://github.com/jihuisoftware/orange-streaming/commit/3bddb19d615dca72db6d56c7e0db1837037b93ac) · [Backup voice and verification](backup-voice.md) · [Windows measurements and hashes](evidence/windows-0.2.174-backup-voice.json)

- The studio and Windows presenter rooms accept one approved WAV for the current show. Manual playback is the default. An operator can opt in to automatic playback on the first synthesis failure for a local announcement or question. Opening, programme items, comments, team tasks, speech recognition and model failures leave the slot untouched.
- The Windows worker requested a missing voice and played the approved one-second tone once. Repeating the request and starting a new one without reloading produced no second playback. Human takeover cut a manually triggered three-second clip after 640 ms. Handback did not resume it. The session recorded two activations, no failed line in the export and zero dialogue turns.
- Two local receivers and a recording yielded 456 video frames and 855 audio packets with continuous timestamps. Across all three files the 770 Hz amplitude measured at least 6,000 during playback and rounded to zero in each of the three control windows. No speech panel appeared for the failed text.
- Both desktop tests supplied a stereo WAV in place of the file chooser and exercised the controls with pointer input. The studio retained its renderer and recording. Its measured peaks before, during and after the clip were 0, 2952, 0. The Windows room played 76,800 samples manually after scripted speech failed and the source file had been removed.
- On the first run one selected-material answer did not reach review in 55 seconds. The local model service logged HTTP 500 during that request. All four model tests passed on a fresh profile with identical assertions and deadlines. Totals count only the rerun. The cause of the first failure remains unconfirmed.
- Windows x64 passed 965 default Rust tests (301 ignored), 4 Node tests and 100 additional integration test executions. Formatting, strict Windows and macOS cross-target Clippy, portable file verification and node package checks passed.
- Measurements use synthetic audio. Listening quality, physical inputs, public accounts, extended multi-machine operation, installation and upgrades on real systems, and native macOS execution remain pending.

## 2026-12-29 · 0.2.173 Live presenter captions and product headings

[Source 0644eb4](https://github.com/jihuisoftware/orange-streaming/commit/0644eb4368fdacdb7fcd03f06b3dc68f62919e2b) · [Live controls and checks](live-captions.md) · [Windows measurements and hashes](evidence/windows-0.2.173-live-captions.json)

- A local show launched with presenter captions can change the two layouts together. Speech and product headings have independent visibility controls on each canvas. The operator can preview example text and card placement, apply to the current session or restore the launch settings. The renderer reflows the current phrase from its audio cursor.
- Pointer tests covered the studio and a full-screen Windows room. The studio kept the same renderer, recording and notebook bytes through handoff and return. A second room session with captions disabled refused the command. The worker rejected invalid layouts and stale edits, and recorded revision and programme time without the spoken text.
- Two synthetic Mandarin shows with the 2D duck at 25 fps and 3D fox at 30 fps changed both views four times. Each exercise used landscape and portrait RTMP receivers and a portrait MP4. The ordinary recording followed the portrait changes. The clean file contained no presenter caption panels or product headings in the checked intervals.
- FFmpeg decoded 603 frames across the six files. The test checked 498 frames across five states and 1029 audio packets. The largest speech panel edge deviation was 0 pixels on the half-resolution analysis grid. The lowest audio peak during the all-hidden interval was 8389 on the signed 16-bit scale. Separate controls covered card avoidance and takeover for three built-in presenters.
- A first regression run exposed a handoff race after scheduling a countdown. The studio now checks the outstanding preparation result again before background handoff and allows up to 80 ms for its reply. A targeted rerun and the full rerun each reattached to the paused five-second countdown and switched exactly 240,000 samples after resume.
- Windows x64 passed 958 default Rust tests (298 ignored), 4 Node tests and 97 additional integration test executions. Formatting, strict Windows and macOS cross-target Clippy, portable file verification and node package checks passed.
- Timing describes local programme rendering. Within a speech clip, page timing remains approximate. Physical inputs, public channels, prolonged cross-machine operation, signed deployment and native Mac execution remain pending.

## 2026-12-29 · 0.2.172 Arrange multiple layers as one edit

[Source e986eb4](https://github.com/jihuisoftware/orange-streaming/commit/e986eb4ad9f3faae65a6e55b6d2abbed99e01722) · [Arrangement guide](layer-arrangement.md) · [Windows measurements and hashes](evidence/windows-0.2.172-multi-layer.json)

- The independent studio and Windows room editor can move and scale a selection, align its layers, or distribute the gaps. Only the chosen canvas and the selected keyframe or start position change. The selection is temporary. Applying it saves ordinary scene coordinates in one undoable edit.
- Editor checks covered shared edges during resizing, minimum dimensions, spacing with unequal sizes, ineligible and locked layers, keyframe isolation, Escape during a drag and cancellation. A Windows room test verified one persisted revision, undo and redo.
- At 25 and 30 fps the operator arranged three panels in a landscape row and a portrait column. F9 during the edit left the original programme on air. After applying both layouts, a separate preloaded take switched both receivers and the recording. Each receiver showed three panels. The clean MP4 excluded the middle panel.
- FFmpeg decoded 663 frames across the two runs and FFprobe checked 1134 audio packets. The largest measured edge deviation was 1 pixel on the 320 by 180 landscape or 180 by 320 portrait analysis grid. The largest packet timestamp deviation from the nominal cadence was 667 microseconds. Both connections stayed up in each run.
- Windows x64 passed 953 default Rust tests (295 ignored), 4 Node tests and 93 additional integration test executions. Checks also covered single-layer placement, scene overview, rolling retention, formatting, Windows and macOS cross-target Clippy, portable file verification and node packages.
- The runs used synthetic layers, local recordings and loopback receivers. Physical inputs, real platform accounts, prolonged cross-machine operation, signed deployment and native macOS execution remain pending.

## 2026-12-29 · 0.2.171 Search and preview saved scenes on two canvases

[Source f307556](https://github.com/jihuisoftware/orange-streaming/commit/f307556e1a1a24ee5a63b3f63cfd66c9e181b63e) · [Scene overview and checks](scene-overview.md) · [Windows measurements and hashes](evidence/windows-0.2.171-scene-overview.json)

- The independent studio and Windows room editor display up to six saved scenes per page. Each tile pairs landscape and portrait layouts. Search by name or ID, filter by source and select by pointer or page position. Selection goes through the normal draft editor. F9 is suppressed while browsing. A previously scheduled switch can still run.
- The overview replaces captures, avatars and video with colored blocks, removes audio-only clips and uses one background worker per editor. Tests covered a late render after a page change, missing images, text focus, held and simultaneous keys, room revision changes, undo and redo. The scene format remains unchanged.
- A live test selected the blue scene in preview while the red programme continued. F9 while browsing left the programme untouched. After closing the overview, a separate F9 command applied the cut at sample 115200 on the 48 kHz clock. The two loopback receivers and the local MP4 stayed on their original connections and recording run.
- FFmpeg decoded each frame at 25 fps and checked its area-averaged color against the timeline. Both receiver files and the recording contained 60 red frames followed by 39 blue frames. No preview frame was observed before the take.
- Windows x64 passed 945 default Rust tests (294 ignored), 4 Node tests and 91 additional integration test executions. Formatting, strict Windows and macOS cross-target Clippy, the portable manifest and the node package checks passed.
- The overview shows static layouts. Actual preview after selection can acquire bound sources. Local tests used synthetic media. Physical capture devices, public accounts, sustained cross-machine operation, signed deployment and native Mac keyboard and permissions checks remain pending.

## 2026-12-29 · 0.2.170 Keep selected files during rolling recording

[Source 5af5d44](https://github.com/jihuisoftware/orange-streaming/commit/5af5d447a64fdbf41370695c0bb3547c84d0e105) · [Operator guide and test commands](rolling-retention.md) · [Windows measurements and hashes](evidence/windows-0.2.170-rolling-retention.json)

- The Windows studio and room console can exclude the active file or an earlier segment from rolling cleanup. A keep request and automatic expiry compete under the same lock. The writer deletes an expired file through its original Windows handle. The protected files consume additional space. A separate SQLite association identifies them in recording history and bookmarks.
- Two consecutive recording runs shared a loopback RTMP connection. With a one-file rolling limit, the MP4 run retained two operator selections plus the final segment. The FLV run retained one selection plus its final segment. FFmpeg decoded all 5 remaining files and 340 frames from the uninterrupted receiver. The first protected file remained byte-identical and an unrelated file stayed intact.
- The test rejected stale, duplicate, expired, future and mismatched requests. Diagnostic exports showed the three keep flags without filenames or addresses. Unit tests exercised both orders of the expiry race, unavailable history and a sequence of 500 eligible files.
- Pointer input in the independent studio kept the first of four files. Files one and four remained after shutdown. In a separate Windows room, the operator kept the first completed file of a second run. The previous recording stayed intact and both RTMP outputs kept their connections.
- Windows x64 passed 939 default Rust tests (293 ignored), 4 Node tests and 90 additional integration test executions. The recording pressure test reached the 192-packet limit and checked two playable recovery copies. Formatting, strict Windows and macOS cross-target Clippy, package verification and node executable checks passed.
- Automatic deletion remains Windows-only. The tests used temporary local profiles and synthetic sources. Physical drives, live accounts, cross-machine operation, long-duration recovery, signed deployment and native macOS trials remain pending.

## 2026-12-29 · 0.2.169 Split a recording without stopping the programme

[Source 3ee239f](https://github.com/jihuisoftware/orange-streaming/commit/3ee239f3b66c078a320cf220863bd6c229fd038b) · [Recording controls and checks](manual-recording-split.md) · [Windows measurements and hashes](evidence/windows-0.2.169-manual-split.json)

- The studio and Windows room controls can start a new file at the next eligible video keyframe. The current file continues receiving video and late audio. The operator may cancel before that frame enters the queue. Rolling retention requires separate confirmation. A timer rollover already in the queue wins without opening an extra file.
- The 25 fps FLV and 30 fps MP4 runs each created three files and preserved the recording run, monitor and output connection. FFmpeg decoded every part independently. All 308 AVC and 526 AAC packet hashes matched the continuous local receivers in order. Across 4 joins the largest deviation from nominal AAC packet spacing was 0.667 ms. Bookmarks remained attached to their original files.
- With a three-second external keyframe interval, the recorder was still waiting at 1640 ms. The two files decoded to 75 and 35 frames. The studio pointer test saved two files without publishing. The [Windows room test](https://github.com/jihuisoftware/orange-streaming/commit/3ce418ee1e63b1d8bcb9fd0827ae9c22991f87cd) rejected a repeated request and decoded 50 and 24 frames from the two MP4 files. The two receiver files each contained 74 frames and both connections stayed open.
- The initial unoptimized fault test reached 143 queued packets and timed out before the warning. Repeating the same test with the documented optimized packaging profile reached 192 packets during a 3500 ms stall. Each receiver decoded 616 frames. The six recording runs included redirection, a simulated reserve breach, partial writes and a healthy restart. 13 complete files and 2 recovery copies decoded.
- Windows x64 passed 935 default Rust tests (290 ignored), 4 Node tests and 87 additional integration test executions. Formatting, strict Windows and macOS cross-target Clippy, portable file verification and node package checks passed.
- These tests use local processes, synthetic media and injected storage faults. Physical storage failure, devices, public accounts, prolonged cross-machine operation, signed installation and native macOS execution remain pending.

## 2026-12-28 · 0.2.168 Custom color transitions and a five-step demo

[Source 499486a](https://github.com/jihuisoftware/orange-streaming/commit/499486ab134fbca37bb51ada52d076fb5510298a) · [Rehearsal and reproduction](transition-rehearsal.md#try-the-color-transitions) · [Sample playlist](../assets/templates/ColorTour.orange-playlist) · [Windows measurements and hashes](evidence/windows-0.2.168-color-transitions.json)

- The studio and Windows room controls can fade through an exact sRGB color, sweep left or right with an accent stripe or reveal the incoming picture through a diamond. The shared painter handles fractional pixel boundaries without allocating a third full image. Rehearsal pauses on a visible frame for color edits. The new effects require playlist format 4 and reader 0.2.168. The earlier playlist formats and scene files remain supported.
- In a recording-only studio test, pointer input filled an empty playlist using two local scenes, saved it, reviewed it and confirmed playback. The five recorded takes matched the saved palette and order. The initial cut was immediate. Each subsequent transition occupied 38,400 samples and each hold after a completed take lasted 96,000 samples at 48 kHz. Playback finished with the recording still active.
- FFmpeg decoded 936 frames in total across the portrait recordings and four loopback receiver files at 25 and 30 fps. The test checked 533,334 color samples including 4,358 on the leading stripe. The portrait receiver and recorder had identical compressed video payloads. In 72 audio windows the largest shared-tone amplitude deviation from unity was 0.31%. The original transition exercises also passed.
- The first dense grid run encountered a channel difference of 12 after encoding and failed its initial strict below-12 threshold. For the new effects the test now measures both the distribution and individual outliers. In the packaged run the largest difference was 12, the highest 99th percentile was 6 and the largest per-frame mean was 2.337 on a 0–255 scale. 8 of 1,600,002 channel samples differed by at least 12. The evidence records limits and coverage exclusions. Unit tests check subpixel geometry independently before encoding.
- Windows x64 passed 929 default Rust tests (286 ignored), 4 Node tests and 79 additional integration test executions. Formatting, strict Windows and macOS cross-target Clippy, portable and node package verification passed.
- These checks used synthetic images and tones, local recordings and loopback receivers. Native macOS, physical devices and hosts, public accounts, endurance, cross-machine recovery and signed installation remain pending.

## 2026-12-28 · 0.2.167 Retry a team output during backoff

[Source 6cfa1f0](https://github.com/jihuisoftware/orange-streaming/commit/6cfa1f0fc3d66492941302d8521e2f8dd520978f) · [Operator and API guide](team-retry.md) · [Windows measurements and hashes](evidence/windows-0.2.167-team-retry.json)

- Operators can skip one reconnect delay from a scheduled show's console. The offer belongs to a show, publisher generation, destination and timer. The service deducts the age of its status and the sender checks its own deadline. An older worker or supervisor continues automatic retries. The database stays at schema 25.
- A host-free scene sent two layouts to local RTMP receivers. With one receiver down, two operators used different service instances to request the same retry. Only one request succeeded. The worker accepted that retry and the alert stayed open while the receiver was offline.
- After one HTTP service stopped, the test restored the listener during a later delay. A desktop pointer click and a replay of the same request ID returned the same receipt. The desktop observed acceptance in 620 ms with an estimated 3269 ms remaining at the last reading. This measures command acknowledgement. The target changed from connection 2 to 3 and the alert subsequently recovered.
- The unaffected output kept connection 1. FFmpeg decoded 396 video frames and 757760 mono samples at 48 kHz. Both distinct retries were audited and their queued payloads were cleared. The service refused attempts from a viewer or another team. It also rejected the wrong show, generation or output, as well as attempts to reuse an earlier wait.
- Windows x64 passed 920 default Rust tests (284 ignored), 4 Node tests and 74 additional integration test executions. Checks included schema 24 and 25 upgrades, scene transfer and recovery, strict Windows and macOS cross-target Clippy, formatting and package verification.
- The test used local receivers, temporary PostgreSQL and one computer. Remote playback, physical hardware, public accounts, long-duration and cross-machine recovery, signed installation and native macOS execution remain pending.

## 2026-12-28 · 0.2.166 Show incident timelines and offline review

[Source d50580c](https://github.com/jihuisoftware/orange-streaming/commit/d50580c0b893c6e93a1e8dadbc8dcf64b6f41e5d) · [Review guide](alert-review.md) · [Windows measurements and hashes](evidence/windows-0.2.166-alert-review.json)

- The alert inbox and schedule history now open a timeline for one show. Selecting an interval jumps to the first relevant incident. The desktop shows the acknowledgement, outcome, node and matching output quality. An export saves the same snapshot under a new filename. The service remains on schema 25.
- One of two local RTMP receivers was stopped twice. The first incident recovered and the second closed at show end. The final report covered 6518 ms with a longest acknowledgement delay of 2146 ms. The affected output recorded 3 retries for the generation. The healthy receiver kept its connection and FFmpeg decoded 235 frames and 448512 mono samples.
- An active viewer could download the 620-byte final export. The offline command reproduced the summary and rejected a truncated copy. A foreign show and a revoked member could not be used for download. The desktop refused to overwrite the first export.
- Four incidents from synthetic node and status inputs covered 27222 ms after merging overlaps, compared with 30259 ms summed separately. Adding 70 intervals inside that coverage preserved its duration. Seeking out of sequence returned 74 distinct records across 3 pages. A separate 96-record desktop test used pointer events to select a later interval and the newest alert.
- Windows x64 passed 915 default Rust tests (283 ignored), 4 Node tests and 73 additional integration test executions. Checks included upgrades from 0.2.164 and 0.2.165, previous-node compatibility, formatting, strict Windows and macOS cross-target Clippy and package verification.
- Alert windows describe sampled service state. They cannot establish viewer downtime or billing. Tests here used local receivers and temporary databases. Physical devices and hosts, public accounts, endurance, signed installation and native macOS execution remain pending.

## 2026-12-28 · 0.2.165 Team alerts and incident acknowledgement

[Source 97a5c27](https://github.com/jihuisoftware/orange-streaming/commit/97a5c27c6f1cbea6e8f9e30f4b6649dd1e6fe4a5) · [Operator workflow and upgrade notes](team-alerts.md) · [Windows measurements and hashes](evidence/windows-0.2.165-team-alerts.json)

- The team service monitors scheduled shows even when the desktop is closed. It records late starts, lost nodes, target interruptions, video and status delays, protected input loss and terminal failures. The workspace separates unread alerts, active problems and the complete history. Acknowledging an occurrence records the member and time without changing playback.
- The temporary PostgreSQL installation upgraded from schema 24 to 25 and retained its previous room and a due schedule. A completed show from before migration generated no retrospective alert. Deployment requires a backup and matching versions. In a separate mixed-version test, two 0.2.153 supervisors started before the migration and kept the old media return behaviour through a transfer.
- The live exercise stopped one of two local RTMP receivers before opening the inbox. An operator acknowledged the problem with the pointer. Two service instances agreed on its ID. A replacement listener restored the target. The next interruption needed a new acknowledgement. Stopping the show while the second incident was open recorded an end without claiming recovery.
- The healthy receiver kept its original connection. FFmpeg decoded 234 green frames and 446464 mono samples at 48 kHz. The tone remained audible in every checked half-second interval. Competing acknowledgements yielded one winner and 2 audit entries across the two incidents. Viewer writes, a foreign team and a revoked member were denied.
- Separate synthetic database inputs checked stale status, generation replacement and protected input and video recovery. With 131 additional terminal records, the API returned 139 unique occurrences across 5 pages. Upgrade regressions included membership, billing integrity, backup and restore and comment moderation.
- Windows x64 passed 908 default Rust tests (283 ignored), 4 Node tests and 73 additional integration test executions. Formatting, strict Windows and Mac cross-target Clippy and package verification passed.
- The service samples periodically and can miss transient events between observations. All trials here used disposable databases and local processes. Public channels, physical devices and nodes, prolonged use, signing, installation and native macOS execution remain open.

## 2026-12-28 · 0.2.164 Team multiview and generation-safe standby

[Source 2bb84c5](https://github.com/jihuisoftware/orange-streaming/commit/2bb84c59e3ed0ff8247d8630bdc2f4279bb21563) · [Operator guide and reproduction](team-multiview.md) · [Windows measurements and hashes](evidence/windows-0.2.164-team-multiview.json)

- The shared team workspace can display four active shows and up to eight programme pictures per page. The service derives team membership from the active connection and scopes pictures by show, generation and layout. Each row reports the latest sending and retry counts. During switching the service withholds old pictures until the applied scene boundary is known.
- Administrators and operators can cover one scene programme and review its return with the existing media gain controls. Viewers receive no scene controls. The test rejected a viewer command and returned an empty roster to a different team. Revoking the connected viewer cleared the active pictures on the next authorization check.
- The Windows fixture used temporary PostgreSQL, a real local HTTP service, three logical playout processes and two native desk test clients. Two simultaneous shows sent four local RTMP streams. Pointer events drove the first room into standby and back. A cancelled return made no change. The next return faded media from zero to full gain in 1000 ms starting at programme sample 291840. The service recorded one media return audit.
- The first room transferred to a second node process. The viewer dropped the old generation's frames. An obsolete command could not control the new generation. Its two new receivers decoded 94 and 94 silent standby frames. The second room stayed on the original generation with both connections unchanged.
- Across six receiver files the test decoded 1198 frames. The first two receivers contained 82 and 82 standby frames. The largest absolute PCM peak inside the covered interval was 0. The other room stayed green with an audible tone in every checked half-second interval.
- Windows x64 passed 907 default Rust tests (281 ignored), 4 Node tests and 68 additional integration test executions. Formatting, strict Windows and Mac cross-target Clippy, portable verification and node package checks passed.
- All workers ran on one computer with local media and loopback receivers. Physical node failover, prolonged operation, public viewing, real devices, signing, installation and native Mac execution remain open for this version.

## 2026-12-28 · 0.2.163 Multi-room monitoring and standby in Windows

[Source 31bf9f1](https://github.com/jihuisoftware/orange-streaming/commit/31bf9f1e3667137972bfefca611e3583ff1a3414) · [Operator guide and reproduction](room-multiview.md) · [Local measurements and hashes](evidence/windows-0.2.163-room-multiview.json)

- The Windows overview now offers an opt-in multiview with four rooms per page. Each room independently reports its programme pictures, source, recording status and destination progress. Leaving the overview releases the tiles. The view does not start a stream, open a capture device or play audio.
- Emergency standby targets one room and session. Recovery needs a second confirmation for the same standby revision and hidden scene. The desk discards old pictures on a switch, on failed or stale reads and on a session change. The monitor response excludes editable content, private recording comparisons, destination URLs and local paths.
- Two local Windows workers recorded two MP4s and sent landscape and portrait RTMP to four loopback receivers. The test verified all four displayed thumbnails. Covering the first room left the second room live. Changing the scene behind the cover cancelled the pending return. A new confirmation restored the programme after 2.60 seconds of cover. All four connections retained their initial identifiers and both recordings were complete.
- The six outputs yielded 909 decoded frames. Colour checks passed on 813 frames outside the transition margins. The highest absolute 16-bit PCM peak during cover was 0. The lowest peak in the corresponding windows of the other room was 4128.
- A recording-only test observed pause and resume. Restarting the worker at the same room address invalidated the previous return approval even with matching scene and standby revisions. Stale journal data removed the tile. The independent studio retained its separate multi-room and damaged-draft recovery controls.
- Windows x64 passed 903 default Rust tests (278 ignored), 4 Node tests and 65 additional integration test executions. Formatting, strict Windows and Mac cross-target Clippy, portable verification and node package checks passed.
- Tests ran on a single Windows machine using temporary profiles, synthetic content and local receivers. Public channels, remote viewing, physical inputs, separate machines, prolonged operation, signing, installation and native macOS execution remain open for this build.

## 2026-12-28 · 0.2.162 Scene preloading and automatic takes in Windows rooms

[Source af0ba37](https://github.com/jihuisoftware/orange-streaming/commit/af0ba375ce316cc1d7310a18ec406a41a8411c47) · [Workflow and reproduction](room-switching.md) · [Windows measurements and hashes](evidence/windows-0.2.162-room-switching.json)

- The Windows desk can rehearse a transition, preload one scene for up to 60 seconds, and take it with F9 or confirm a single automatic switch. A scheduled target remains fixed when the draft changes or the operator leaves. The overview summarizes active plans from validated session events and omits incomplete or stale records.
- Room controls rejected a mismatched preview, a foreign session, a stale standby revision and a superseded automatic command. A stale cancellation preserved a newer slot. The independent studio initially reported 59778 ms left on an idle slot and observed its removal 60555 ms later. A separate loopback test delayed a preload response and verified that cancellation also released the ticket after the late response. F9 stayed inactive during rehearsal and review.
- The first room rehearsed a 600 ms dissolve, preloaded a scene with a local test signal and switched from red to blue. The media stayed paused across a desk restart. Its end triggered a green cut at sample 433920 on the 48 kHz clock, matching the resumed position and duration. The two local RTMP receivers kept their connections. Across the receivers and MP4, the tests decoded 756 frames and checked the expected colour on 645 stable frames and the midpoint of each dissolve. The highest absolute PCM peak in the silent windows was 0.
- Another recording exercised cancellation, emergency cover and a manual early take. The six-second countdown had 4440 ms left after arming and reached its original deadline. The separate ten-second delay ran without a desk. The slideshow recording held for 1.04 seconds while paused and switched 96,000 samples after the linked resume.
- Windows x64 passed 900 default Rust tests (276 ignored), 4 Node tests and 61 additional integration test executions. Regression included independent desk switching, room playlists, narration, moderation, media, team recovery, external relay and same-host room transfer. Formatting, strict Windows and Mac cross-target Clippy and Windows package verification passed.
- The checks used isolated local profiles, synthetic media and loopback receivers. Public viewing, physical devices, long sessions, separate machines, signing, installation and native macOS execution remain open for this build.

## 2026-12-28 · 0.2.161 Automated scene playlists in Windows rooms

[Source ff373d2](https://github.com/jihuisoftware/orange-streaming/commit/ff373d228693958914eff80de06b5207e5b487a7) · [Operator workflow and reproduction](room-playlists.md) · [Local measurements and hashes](evidence/windows-0.2.161-room-playlists.json)

- A Windows room can save and run a scene playlist with up to 32 entries. The desk supports fixed holds, layer end conditions, transitions, media fades, linked cards, optional narration and a separately approved final stop. Closing the Windows room desk leaves the confirmed run active. The operator can rejoin, pause, resume, advance or stop it.
- Scene and card references are checked against the room database on save and final confirmation. Tests covered concurrent windows, switching rooms, stale settings, corrupt content, backup and restore, and handoff with a matching card deck. Portable settings exclude device bindings, text, narration permission and final-stop approval.
- The first room saved and reopened its list, held a pause across desk reattachment for 1.32 seconds and advanced early. The desk cancelled automatic shutdown, stopped rotation and took a scene manually. The worker rejected a wrong session, a stale resume and an earlier run's stop. The 32-entry list expanded to 123456 bytes of scene objects. The monitor media gain reached 50 percent while the stream and recording controls stayed at 100 percent.
- Two final lists ran after the operator panel was dropped. Each held a red scene for six seconds, switched to blue with an 800 ms push and stopped six seconds after the second transition completed. The archive recorded the expected final hold and shutdown. Both MP4s were complete. Both local RTMP connections remained on their first attempt.
- Across 1633 decoded frames, 1120 background checks, 8 visible card samples and 16 blank samples passed. The recording-only room required separate approval for system narration. Its two spoken peaks were 28550 and 26844 in 16-bit PCM. The unvoiced programme stayed silent in the same windows.
- Windows x64 passed 898 default Rust tests (273 ignored), 4 Node tests and 50 additional integration test executions. The regression covered independent studio playlists, moderation, voice and model review, card rotation, team recovery, external relay and same-host handoff. Formatting, strict Windows and Mac cross-target Clippy, portable checks and the node package comparison passed.
- The tests used loopback receivers and isolated profiles on one machine. Native macOS execution, public channels, external viewers, physical devices, separate machines, prolonged operation, signing and installation remain unverified for this release.

## 2026-12-28 · 0.2.160 Saved card rotation in Windows scene rooms

[Source ecfa8d0](https://github.com/jihuisoftware/orange-streaming/commit/ecfa8d0d5a3ff8e4ec94a05793f186e6dcf46d68) · [Windows desk and reproduction](room-graphics.md#rotate-prepared-cards) · [Measurements and hashes](evidence/windows-0.2.160-room-card-decks.json)

- Operators can prepare up to 12 timed cards in a Windows scene room. They can use approved product or knowledge text, preview both orientations, publish one item or start the full list after reviewing every page. Pausing, resuming, advancing and withdrawing a list leave the programme running.
- The room saves its list in SQLite. Save and clear check the room and card revision, including after a clear. Tests covered concurrent windows, room isolation, damaged data and backup restoration. The default room handoff omitted the cards. A second handoff with explicit consent installed the frozen text in an independent studio room after the source list was cleared.
- The first recording exposed a pause during the entry fade that left the text dim. The fix keeps a paused card at full opacity, preserves the remaining time and leaves a gap empty. The worker tests cover both fade edges at 25 and 30 fps. The packaged desk held the timer at 2960 ms while the programme advanced 3.80 seconds.
- The two-card run finished at exactly 720000 programme samples (15 seconds), including three one-second gaps. Editing and saving a shorter draft left the two running rounds unchanged. The next run rejected an outdated advance. Clearing the saved list left a separately approved single card on screen until expiry.
- The two local RTMP receivers and MP4 yielded 2082 decoded frames. All 24 visible samples met the text and accent thresholds. Both display regions were clear at all 21 expected blanks. Both connections remained up, and the diagnostic export omitted card text.
- Windows x64 passed 894 default Rust tests (271 ignored), 4 Node tests and 41 additional integration test executions. Regression included polls, moderation, local model review, Mandarin speech, voice controls, relay recovery, team recovery and room transfer. Formatting, strict Windows and Mac cross-target Clippy and package verification passed.
- All sessions ran locally. Public accounts, physical devices, separate machines, long broadcasts, signing, installation and native macOS execution remain open for this version.

## 2026-12-28 · 0.2.159 Cards and polls in Windows scene rooms

[Source 60427b7](https://github.com/jihuisoftware/orange-streaming/commit/60427b76409380166407cad05c098784feee62cb) · [Guide and reproduction](room-graphics.md) · [Windows measurements and hashes](evidence/windows-0.2.159-room-graphics.json)

- Windows scene rooms can show an announcement, approved product details or a moderated viewer question. Operators review both layouts before confirming a display. They can run the Pet Street poll, preview the leading scene and publish the totals separately. A scene needs no presenter, model or platform account for a recording-only rehearsal.
- One local recording held a product card beyond three seconds and then stopped controller renewals. The worker removed the card while recording continued. A second room sent landscape and portrait RTMP to local receivers. Removing the selected comment on output 2 cleared its graphic. The two original connections remained active.
- The simulated poll and the paired synthetic YouTube and Twitch feeds each finished with 1, 2, 0 and 0 votes. The paired run included a duplicate vote, a deletion, a ban and matching identifiers on different platforms. Previewing option 2 kept the live scene unchanged. Closing the desk removed the confirmed result. Both histories recorded six overlay events and passed export privacy checks.
- Across two MP4s and two loopback receivers the tests decoded 1895 frames. All 24 on-screen samples contained text and accent pixels in the expected region. Both regions were clear at all 16 off-screen samples. The independent studio also passed its card, rotation, poll and rehearsal regressions.
- Windows x64 passed 889 default Rust tests (270 ignored), 4 Node tests and 40 additional integration test executions. Formatting, strict Windows and Mac cross-target Clippy, portable verification and node package checks passed. Regression covered room moderation, Mandarin speech, local model review, voice controls, external relay, team recovery and same-host room transfer.
- Real provider accounts, remote playback, physical devices, prolonged operation, separate machines, signing, installation and native Mac execution remain unverified for this version.

## 2026-12-28 · 0.2.158 Comment moderation in Windows rooms

[Source a5c4f0e](https://github.com/jihuisoftware/orange-streaming/commit/a5c4f0ece36c49b513e72d9a02f09eeecbb109c6) · [Guide and reproduction](room-comments.md) · [Windows measurements and hashes](evidence/windows-0.2.158-room-comments.json)

- Windows rooms now share the independent studio's YouTube Live and Twitch collectors, merged inbox, filters and shortlist. An ordinary scene needs no presenter or model to read and sort comments. A presenter can speak an operator's prepared line or a reviewed model response. Every viewer reply requires explicit approval.
- The ordinary fixture used only output slot 2. The desk kept the correct slot number, filtered a duplicate, shortlisted the question and removed it while recording continued. Two further fixtures used a full-screen presenter for manual replies and an avatar layer for model-assisted replies. Both selected one approved product and used the same operator-approved line.
- The two hosted sessions recorded 2 completed replies and 6 cancellations. The tests removed a comment before approval, closed and reattached the desk and disabled the selected output. The healthy connection kept sending. A different controller, a changed connection and a late removal for an earlier selection could not change the current approval.
- On the four RTMP receivers and two MP4s, the maximum absolute 16-bit PCM sample in the pre-approval windows was 0. The lowest observed peak during the first 400 ms of an approved answer was 9945. The exported answer records matched the selected targets and omitted message text, viewer identifiers and the approved script.
- Windows x64 passed 887 default Rust tests (268 ignored), 4 Node tests and 34 additional integration test executions. Regression included independent studio moderation with two simulated providers, manual and model material selection, room voice controls, team recovery, external relay and same-host room migration. Formatting, strict Windows and Mac cross-target Clippy and package verification passed.
- The Windows room tests supplied synthetic feed events. The independent studio tests used local stand-ins for the provider interfaces. No public account or remote viewer was used. Live channel authorization, physical equipment, remote machines, endurance, signing, installation and native Mac execution remain open.

## 2026-12-28 · 0.2.157 Voice questions in Windows rooms

[Source 2955e74](https://github.com/jihuisoftware/orange-streaming/commit/2955e74d33f6a1cce8be450efac43c014c5c65e9) · [Guide and reproduction](voice-input.md#windows-room-regression) · [Windows measurements and hashes](evidence/windows-0.2.157-room-voice.json)

- Full-screen presenters and avatar layers in local Windows rooms now share the studio's F8 controls. Operators select a question microphone and review the transcript by default. They can opt in to automatic submission on release. The room's answer approval policy still applies. The separate rehearsal controls retain their previous behaviour.
- A protected gesture waits for both programme input locks and for any interrupted voice to stop. The operator can keep the original mix for one gesture. The room desk also pauses local monitoring during the hold. Releasing F8 ends the question recording. The programme inputs stay locked, and any connected programme devices can continue capturing.
- A cold development run took 22.83 seconds from release to reply with the local model. We added optional warm-up to the room setup and live controls. The first warm-up in the release fixture took 19.33 seconds. With the model already loaded, three direct replies reached programme audio in 1.04–2.14 seconds. The three reviewed replies took 2.27–3.64 seconds including the approval step. These short runs cannot establish the required long-series percentiles.
- The test used all three built-in presenters in both modes. Each of the six sessions first discarded an unsubmitted draft, then interrupted speech with a protected question. All 48 altered submissions were rejected. The maximum measured interruption was 54.4 ms. Each stream kept its connection. Across six RTMP captures and six MP4s, the highest hold peak was 0 in 16-bit PCM and the lowest reply peak was 17890.
- Windows x64 passed 886 default Rust tests (265 ignored), 4 Node tests and 33 additional integration test executions. Regression covered the independent studio, human takeover, local room transfer, team recovery, external ingestion, recording and audio routing. Strict Clippy for Windows and both Mac targets, formatting and package checks passed.
- All output receivers and test services ran on one host. The questions were synthesized in memory. Physical devices, acoustic leakage, public channels, long runs, distinct physical nodes, installer operation, signing and native Mac execution remain open.

## 2026-12-28 · 0.2.156 Protected voice questions

[Voice controls 94f83e3](https://github.com/jihuisoftware/orange-streaming/commit/94f83e3bf3d7f63fc07f0516ef37e144d660b1ca) · [Guide and reproduction](voice-input.md) · [Windows measurements and hashes](evidence/windows-0.2.156-voice-input.json)

- In the independent studio, F8 and the question button now wait for a mixed block with the programme microphone and system feed locked. A speaking presenter must also stop. The operator can keep the current mix for one gesture. The two locks stay on after protected capture and require individual release. Devices can still be capturing.
- The desktop test exercised the three built-in presenters with in-memory Mandarin prompts, Windows speech recognition and a local model. Each run discarded a keep-mix draft, asked a protected question and interrupted a spoken line to ask another question with approval. The worker refused competing requests and attempts to unlock the mic. All six protected turns reached programme audio.
- The three MP4s and three loopback RTMP captures yielded 12 hold windows. Maximum absolute amplitude was 0 in 16-bit PCM during those windows. The first 400 ms of every reply reached at least 10592. Release to programme onset took 1249–1597 ms for direct turns and 3030–4144 ms including operator review. The longest interruption to silence was 35.1 ms. These short runs cannot establish the required long-series percentiles. The evidence includes the earlier development timings separately.
- A separate mixer test started with two audible synthetic feeds before requesting protection. The stream and recording stayed silent after capture finished. Releasing system sound restored only the recording, then releasing the mic restored both streams. Across the full device switching and question sequence, 35 of 60 windows were expected to be silent. Their maximum peak was 0. The export matched all nine lock events. In a preliminary run two edits were only 720 ms apart on the programme clock. We changed the [test fixture](https://github.com/jihuisoftware/orange-streaming/commit/eaa4252b70e887629e61385633ad3b1c4a34305d) to wait for a full second of mixed audio before each edit and repeated both input tests.
- The first 30 fps gesture check found a one-frame discrepancy after resuming. The desk could pair a pending frame's time with the previously encoded audio cursor. A deterministic test reproduced the mismatch. The first correction also froze the visible programme clock during paused speech, which failed two handoff checks. The final [playout change](https://github.com/jihuisoftware/orange-streaming/commit/5a995cd4ba628b35dca9fb5f222e394bcdd01edc) keeps the clock advancing for pauses and insertions and commits each scripted PCM offset with the matching frame. The 25 and 30 fps gesture checks now have zero sample error on the resumed mark.
- The first room playback invocation lacked the edited input package. The corrected fixture generated the legacy room and playlist, edited and verified both in separate Windows directories and required an explicit voice binding before playback. The 1080p30 recording decoded 88 frames and 141312 audio samples. This was a same-host round trip.
- Windows x64 passed 884 default Rust tests (264 ignored), 4 Node tests and 29 additional integration test executions, counting the three room exchange stages separately. Regression covered live handoff, dialogue isolation, recording, input controls, team standby and transfer. Formatting, strict Windows Clippy, cross-target checks for both Mac architectures and package verification passed.
- One machine hosted the temporary model service, database and receivers. Real microphones and acoustic leakage, real accounts, endurance, separate physical nodes, signed installation and native Mac operation remain open.

## 2026-12-28 · 0.2.155 Live input mute locks

[Source 1c1de38](https://github.com/jihuisoftware/orange-streaming/commit/1c1de38ac708cc5d1037a406b89887f4b975488f) · [Guide and reproduction](input-mutes.md) · [Windows measurements and hashes](evidence/windows-0.2.155-input-mutes.json)

- F3 in the focused studio locks the programme microphone and system sound together. The studio and local room mixer also offer individual controls. Each release needs its own confirmation. The locks survive a change of mixer settings, replacement of a device, standby and controller reattachment. They end with the session. Devices can still be capturing while their signal is locked out of all three mixes.
- A synthetic microphone fed two RTMP receivers and a synthetic system feed went to MP4. At 16 programme marks per output, all 27 expected silent windows had a peak of 0. The other 21 windows reached at least 9673 on the 16-bit PCM scale. The 1527 decoded pictures covered initial connection, switching, input locks, mix edits and individual releases. The test rejected an old mix revision and a duplicate release and checked six exported events.
- In two independent desktop runs at 25 and 30 fps, the operator closed the output panel before pressing F3. The test pressed F3, cancelled a release, applied the mixer, used F6, returned from standby and reattached before changing individual locks. All ten changes matched the session exports. The generated background tone measured 2890–2896 RMS across 40 windows on two streams, the recording and software monitor. The maximum cadence error across 2331 AAC packets was 667 µs.
- Windows x64 passed 876 default Rust tests (263 ignored), 4 Node tests and 28 additional integration tests. Regression covered the ordinary device and monitor controls, team standby and transfer, local fades, live routing, scene changes and recording. Formatting, strict Windows Clippy, cross-target Clippy on both Mac architectures and package verification passed.
- All receivers and simulated inputs ran on one Windows host. The steady-state measurements do not establish physical mute latency. Physical hardware, platform accounts, long runs, separate nodes, signed installation and native Mac operation remain open.

## 2026-12-28 · 0.2.154 Media on return from standby

[Source f11ff59](https://github.com/jihuisoftware/orange-streaming/commit/f11ff592f2090f7602110b98b9b7beaf7e69ebd9) · [Guide and reproduction](team-media-fades.md#standby-and-transfer) · [Windows measurements and hashes](evidence/windows-0.2.154-team-media-return.json)

- The team desk asks how to restore scene media when the node supports it. Keep the displayed gain, keep media muted, or start a fade from zero on the first primary frame. The operator confirms after selecting. The control applies to every public output and leaves speech and device levels alone.
- A return with a new gain needs one command and a matching pair of picture and audio receipts. Tests covered a command arriving during sampling, a protected source failing before the return, a rejected audio change, an outdated reading, a different node and a duplicate submission. When the protected source failed or the audio change was rejected, the picture remained on standby.
- In the host-free transfer test, desktop pointer input restored the green primary scene with a one-second fade. The two receivers switched at 1.840 s, entered standby at 8.840 s and returned with muted media at 10.720 s on the replacement programme clock. All 630 decoded frames matched the switch samples. On both receivers the peak was 408 in 16-bit PCM over the first 100 ms of the fade and zero over the first 800 ms of the muted return. The two changes produced two audit entries.
- The main run covered 40 audio windows across four captures. The maximum relative RMS error was 0.17 percentage points. The same service also ran the original return path with 0.2.154 and 0.2.153 supervisors. With 0.2.153 the service hid the new option and rejected a direct combined request. Plain scene switching and live gain remained available.
- Windows x64 passed 870 default Rust tests (262 ignored), 4 Node tests and 29 additional integration test executions including two runs of the current node test and a comparison with the previous node version. Service upgrade, presenter recovery, recording, routing, playlist and local manual audio controls passed regression. Formatting, strict Windows Clippy, cross-target Clippy for both Mac architectures and package checks passed.
- These runs used a single Windows host, temporary databases, local receivers and synthetic media. Real equipment and accounts, physical node isolation, long runs, installation, signing and native Mac operation remain open.

## 2026-12-28 · 0.2.153 Team media fades

[Source cea74e4](https://github.com/jihuisoftware/orange-streaming/commit/cea74e41877fd14e0af7ac79c38e75642e907cb3) · [Guide and reproduction](team-media-fades.md) · [Windows measurements and hashes](evidence/windows-0.2.153-team-media-fades.json)

- Operators and administrators can fade the scene media on all public outputs of a scheduled show. This also works without a presenter. The desk shows the programme time of the first submitted block and the current gain. The service checks the active node, scene revision and mix revision. Retries returned the original receipt. The service rejected stale edits and requests from viewers, an unrelated team and a demoted operator.
- Two local nodes took turns sending a 750 Hz test signal to two RTMP receivers. The first node lowered the media to 25% and began a ten-second restore. Emergency standby interrupted the fade at 32.2%. The same node resumed at that level without reconnecting either output, then faded to zero.
- The replacement node began on silent standby. An explicit return to primary restored the booked level of 100%. After a new change to 50%, the desktop test clicked through a 500 ms restore and both decoded signals returned to full level. Each of the five changes produced one audit record. Across 4 captures and 24 windows of 80 ms, the largest relative RMS error was 0.16 percentage points.
- Windows x64 passed 865 default Rust tests (259 ignored), 4 Node tests and 25 additional integration tests. Regression checks covered service upgrade from 0.2.152 on schema 24, team permissions, presenter recovery, local live and playlist fades, output routing and recording. The two local fade checks covered a further 208 windows at 25 and 30 fps.
- Formatting and strict Clippy checks passed for Windows and both Mac targets. The portable build, unsigned MSI and node ZIP were generated and checked. Physical devices, separate machines, account trials, sustained operation, signed installation and native Mac runs remain open.

## 2026-12-28 · 0.2.152 Playlist audio

[Source 2266224](https://github.com/jihuisoftware/orange-streaming/commit/226622404b7117794986f9943a76666e98e7bb4f) · [Guide and reproduction](playlist-audio.md) · [Windows measurements and hashes](evidence/windows-0.2.152-playlist-audio.json)

- Each independent studio playlist item can set separate media levels for streaming, recording and monitoring. Fades start on the first accepted frame of a take. They continue during a pause in playlist advancement. Manual changes protect just the affected lanes for the rest of that run, including later rounds.
- Lists with these cues use version 3 and need a 0.2.152 reader. Tests covered standalone files, saved rooms, handoff, mixed card links, older lists and stale launch checks. The saved data excludes live control permissions and revision numbers.
- Both the 25 fps and 30 fps runs played two rounds with a cut and a 400 ms dissolve. All 8 automated cue receipts matched the playlist trigger samples. After the first item the operator took streaming to 25%. The remaining 6 requested stream changes were skipped while recording and monitoring continued on schedule. The test closed and reattached the controller without reconnecting the streams.
- Four RTMP feeds, two MP4s and two software monitor runs yielded 104 measured 80 ms windows. The largest relative RMS error was 0.21 percentage points. The encoded outputs contained 3414 AAC packets with a maximum timing deviation of 667 µs from nominal cadence.
- Windows x64 passed 861 default Rust tests (257 ignored), 4 Node tests and 29 additional integration tests. Regression included two-round media rotation, linked cards with and without local narration, session timing and automatic recording closure. The first combined card run reused one profile and the second import correctly rejected the duplicate room name. Both cases passed with their own fresh profile. The [card guide](scene-cards.md) now uses that procedure. Local Mandarin speech ran outside the sandbox.
- Formatting, strict Windows Clippy and cross-target checks for both Mac architectures passed. The portable build, unsigned MSI and node ZIP were produced and checked. Physical equipment, real accounts, endurance, separate nodes, signing, installation and native macOS operation remain open.

## 2026-12-27 · 0.2.151 Live media fades

[Source 488af3e](https://github.com/jihuisoftware/orange-streaming/commit/488af3ec131c48f041670e33da87b2fbeec1cd18) · [Guide and reproduction](live-media-fades.md) · [Windows measurements and hashes](evidence/windows-0.2.151-live-media-fades.json)

- Local scene programmes have separate media gain controls for streaming, recording and monitoring. The operator can change multiple lanes together, set a duration from 0 to 10 seconds and retarget an active fade. The worker applies the envelope before adding microphone, system and presenter audio. The existing gain, mute, routing and ducking controls still apply.
- At 25 and 30 fps a three-second fade crossed a preloaded scene change. Emergency cover stopped the next fade at the current levels and silenced the programme. After returning and reconnecting to the same session the desk restored the three gains in 500 ms. Stale and duplicate requests were checked. All 10 observed receipts matched the exported session records.
- The two landscape and two portrait RTMP feeds, two MP4s and two software monitor runs yielded 104 measured 80 ms windows. Maximum deviation from the expected relative RMS was 0.20 percentage points. The six encoded outputs contained 3354 AAC packets with a maximum timestamp deviation of 667 µs from nominal cadence.
- Windows x64 passed 852 default Rust tests (256 ignored), 4 Node tests and 30 additional integration tests. Regression included local Mandarin speech, interruption, ducking, monitoring and independent recording. Speech tests used the local Windows service outside the sandbox. Formatting, strict Windows Clippy and cross-target checks for both Mac architectures passed.
- Built and checked the Windows portable package, unsigned MSI and node ZIP. Physical microphones and speaker paths, real providers, separate machines, endurance, signing, installation and native Mac operation remain open.

## 2026-12-27 · 0.2.150 Layer reuse

[Source 359f744](https://github.com/jihuisoftware/orange-streaming/commit/359f7449c0fcb90536d7aadb219d4206dbda634c) · [Guide and reproduction](layer-reuse.md) · [Windows measurements and hashes](evidence/windows-0.2.150-layer-reuse.json)

- The independent studio and Windows room can add several layers from another scene or duplicate layers in place. The operator can inspect both starting layouts and choose whether to keep individual local capture bindings. The copy keeps stacking order and settings, uses new layer IDs and takes one undo step.
- Tests covered an omitted mask owner, per-page slideshow exclusions, mask capacity, presenter version conflicts, new media sends, a revoked binding, hidden layers and save, undo and redo in a Windows room. The picker warns when carrying a missing mask would extend coverage to more slideshow pages or existing references. Binding tests used synthetic identities.
- A 25 fps test took a single local MP4 into a two-view layout using the same file. The largest change in measured RMS level was 0.03%. The 30 fps test disabled the copies’ audio sends. The highest post-cut RMS was 0 on signed 16-bit samples. Both trials held the programme during review, preserved the stream connections and passed a scene package round trip.
- FFmpeg decoded 705 frames and checked 1203 AAC packets across four local RTMP feeds and two clean MP4 recordings. Both views retained the mask from the omitted layer. No red marker pixels appeared. The stripe appeared on the streams only. The maximum packet timing deviation from nominal cadence was 667 µs.
- Windows x64 passed 844 default Rust tests (255 ignored), 4 Node tests and 20 additional integration tests. Formatting and strict Clippy passed on Windows and both Mac targets were cross-checked. The portable build, unsigned MSI and node ZIP were produced and checked. Physical device sharing and loss, live providers, endurance, installation, signing and native Mac testing remain open.

## 2026-12-27 · 0.2.149 Source cropping

[Source 7cf384d](https://github.com/jihuisoftware/orange-streaming/commit/7cf384d1c3d206db02fc9707008ce9848d0b2b04) · [Guide and reproduction](source-cropping.md) · [Windows measurements and hashes](evidence/windows-0.2.149-source-cropping.json)

- The studio and Windows room can frame bitmap inputs on the composited draft. Operators can move a crop, adjust individual edges or corners, or start with the layer's aspect ratio or a preset. Preview shows the result before committing one edit. The existing scene format preserves both canvas layouts.
- Mapping tests exercised all quarter turns, mirror and flip combinations, existing crops and minimum dimensions. Editor tests checked selection in either direction, pan, resize, a simulated source resolution change, an orientation switch, Escape, layer locking, undo, redo and reopening. Crop edges round to the nearest source unit. Mask edges still round outwards.
- The 25 fps run used an MP4 with a test tone. The 30 fps run used a still PNG with silent output. Both included landscape and rotated portrait crops, a scene package round trip, preloading and a confirmed take. A premature F9 did not change the programme. Both RTMP receivers and the clean recording switched on the expected frame. Across 648 decoded frames the test found no exposed red marker pixels. Maximum mask edge error was 0.97 px at 320 × 180 or 180 × 320. The six outputs contained 1113 AAC packets. Maximum deviation from nominal audio or video cadence was 667 µs.
- Windows x64 passed 834 default Rust tests (254 ignored), 4 Node tests and 19 additional integration tests. Formatting and strict Clippy passed on Windows and both Mac architectures were cross-checked. The Windows portable build, unsigned MSI and node ZIP were built and checked.
- A crop changes framing only. The original media can still travel in a package. Physical cameras, windows and displays, real provider playback, endurance, signing, installation and native macOS execution remain open.

## 2026-12-27 · 0.2.148 Canvas editing

[Source 586ac21](https://github.com/jihuisoftware/orange-streaming/commit/586ac21344700d828f356b417e1ebd38ec6a1676) · [Guide and reproduction](canvas-editing.md) · [Windows measurements and hashes](evidence/windows-0.2.148-canvas-editing.json)

- The studio and Windows room support corner and edge resizing, proportional corner drags, snapping and alignment. Optional frames mark 5% or 10% margins. The editor previews provisional placement on a copy. Release commits one change to the current canvas or motion key. Escape cancels it. The stored scene format stays unchanged.
- The pointer tests found that changing the editor controls during a drag could move the preview and interrupt an edit. Moving the panel now keeps the drag active. Resizing the preview cancels it to avoid applying the wrong offset. Tests cover cancellation, undo, a changed motion target, locked layers, modifier keys and independent orientations.
- At 25 and 30 fps a take attempted during the resize left the original scene live. Each run preloaded the finished draft and took it once. Both local RTMP feeds and the clean MP4 changed on the expected frame. Across six outputs FFmpeg decoded 666 frames and checked 1140 AAC packets. Maximum box edge error was 0 px at 320 × 180 or 180 × 320. No decoded pixels matched the guide colour test. Maximum packet time deviation from the expected cadence was 667 µs.
- Windows x64 passed 827 default Rust tests (253 ignored), 4 Node tests and 18 additional integration tests. Regressions covered animated and masked layers, presenter rendering, automation, clean recording and standby. Formatting and strict Clippy passed on Windows and both Mac targets were cross-checked.
- Built and checked the Windows portable package, unsigned MSI and node ZIP. Physical capture, platform playback, extended runs, installation, signing and native macOS execution remain open.

## 2026-12-27 · 0.2.147 Reuse programme versions

[Source b2a1250](https://github.com/jihuisoftware/orange-streaming/commit/b2a12509daba3cad37e8bbf92de3b72ff23e1101) · [Guide and reproduction](programme-versions.md) · [Windows measurements and hashes](evidence/windows-0.2.147-programme-versions.json)

- The studio and Windows room can compare a session's opening, spoken segments and gesture marks with the current draft. Team operators can use a booking from another room in their team. They can choose individual items, replace or append, and undo a change before editing the content again. The target retains its voice, review policy, catalogue and routes.
- The studio test recorded two programmes with 7540 and 7170 ms of detected speech. It reopened the first session, reused its opening and one closing segment, verified undo, applied again and restarted from disk. The second recording kept the destination's review policy. Both sessions completed the greeting scheduled 240 ms into the second segment and kept their own frozen scripts.
- The PostgreSQL fixture read 23 bookings over two pages. A cancelled booking supplied one segment to a different room. The desktop selected the other room, fetched the second page and saved a replacement as revision 3. A separate client confirmed the new list. Requests from another team, a viewer and a demoted operator failed. A stale revision could not overwrite the new draft. The database remains at schema 24.
- Regressions covered catalogue revision and rollback, manual interruption, team transfer and 10 timed greetings across both canvases and local recording. Windows x64 passed 820 default Rust tests (252 ignored), 4 Node tests and 13 additional integration tests, including the nested desktop test. The Mandarin voice and PostgreSQL exercises ran outside the sandbox on the same host.
- Formatting, strict Clippy on Windows and cross-target checks for both Mac architectures passed. The portable build, unsigned MSI and node ZIP were produced and checked. Physical equipment, provider accounts, separate machines, endurance, installation, signing and native macOS operation remain open.

## 2026-12-27 · 0.2.146 Scripted presenter gestures

[Source 310baa3](https://github.com/jihuisoftware/orange-streaming/commit/310baa3ff23c62bf327d92f3a5e723813b56a8e0) · [Guide and reproduction](scripted-gestures.md) · [Windows measurements and hashes](evidence/windows-0.2.146-scripted-gestures.json)

- Openings and individual speech segments can hold up to eight timed greetings, blinks or stops each. The editor keeps marks when reordering, restoring or updating a segment. Local drafts and team bookings freeze the times. The studio, room and team console show the latest cue result. Session history distinguishes an attempted cue from a returned frame.
- The 25 fps layered presenter and 30 fps full-screen presenter ran through a pause, manual override and jump back to the same item. All 10 scheduled greetings appeared across the corresponding landscape and portrait receivers and MP4. The six outputs contained 1527 decoded pictures and 2604 AAC packets. The first matching greeting frame arrived within 40.00 ms on the programme clock. The pause shifted the remaining mark by 600.00 and 633.33 ms respectively. Four cues yielded to a manual gesture. The GLB opening-only test skipped an unsupported blink, played a greeting on the first frame at or after 451 ms and finished once with looping enabled.
- A local two-node team exercise edited the room after booking, switched nodes and waited for an explicit segment choice. The replacement omitted the opening and executed the selected segment’s frozen 70 ms mark. PostgreSQL stayed at schema 24. The local database and Mandarin speech fixtures ran outside the sandbox.
- Separate regression covered manual gestures with 2D, GLB and VRM presenters, presenter-free preview and output, and external RTMP relay. A 60-second outage on one local destination left the other with zero retries and maximum video and audio gaps of 40 ms and 22 ms. The recovered receiver decoded its first frame 4267 ms after the route reopened.
- Windows x64 passed 812 default Rust tests (249 ignored), 4 Node tests and 22 additional integration tests. Formatting and strict Clippy passed on Windows with both Apple targets cross-checked. The portable package, unsigned MSI and node ZIP were built and checked. Physical devices, real accounts, separate machines, long runs, installation, signing and native macOS execution remain open.

## 2026-12-27 · 0.2.145 Live presenter gestures

[Source bddcbe9](https://github.com/jihuisoftware/orange-streaming/commit/bddcbe9bb3fb59b1dff2888ce6fd440891fbba7e) · [Guide and reproduction](presenter-gestures.md) · [Windows measurements and hashes](evidence/windows-0.2.145-presenter-gestures.json)

- The independent studio, Windows room and team console can trigger a greeting, blink or early return while the presenter speaks. The renderer advertises capabilities from the loaded layers, mesh bindings, animation or human rig. A change of scene, standby, renderer or human control invalidates the old action.
- Tests exercised a 2D duck, two different GLB foxes and a VRM human as transparent layers, plus the full-screen duck. The five trials decoded 1458 frames and checked 2547 AAC packets across 10 local streams and five MP4s. Each completed action appeared in both orientations and the recording. At peak response, at least 88% of the sampled pixels were closer to the action pose than to neutral. The largest first matching frame delay for those actions was 66.67 ms on the programme clock.
- The trials verified early stops, standby cancellation, return to service and closing a recording mid-gesture. They caught a handoff revision problem after standby with a visual-only presenter. The fix keeps its controls usable after return. The desktop test showed 67200 samples of script progress during the greeting workflow, followed by a takeover and a new blink. Scheduled playout rejected stale, cross-team and viewer requests. A duplicate request kept the same receipt and the action consumed no model allowance.
- Windows x64 passed 804 default Rust tests (247 ignored), 4 Node checks and 18 additional integration tests. Formatting and strict Clippy passed with both Mac targets checked. The portable build, unsigned MSI and node ZIP were produced and verified. PostgreSQL and Mandarin speech fixtures required local execution outside the sandbox. Team schema 24 is unchanged.
- Production-specific assets, real accounts, physical equipment, separate nodes, long runs, signing, clean installation and native macOS testing remain open.

## 2026-12-27 · 0.2.144 Targeted team answer withdrawal

[Source 21bb6f9](https://github.com/jihuisoftware/orange-streaming/commit/21bb6f9c6f0f95cbf1ff7a553f333549b6d1da73) · [Guide and reproduction](team-withdrawals.md) · [Windows measurements and hashes](evidence/windows-0.2.144-team-withdrawals.json)

- Operators can stop a single selected response. A provider removal, ban or cleared feed also triggers a scoped stop. The supervisor checks only active selections between lease renewals. The worker matches the receipt under the voice lock, releases the role bus and reports the sample boundary. Earlier archive clients can still read the original fields.
- The packaged team trial stopped 23 Mandarin answers during speech. The test used 20 operator requests, a provider removal, a ban and a feed disconnection. The worker P95 across all stops was 56.08 ms. From the start of a local operator HTTP request to submission of the released audio block, P95 was 174 ms. Reading the confirmation back from the archive took 787 ms at P95, including the original request. All measurements were on one PC.
- Both RTMP connections stayed open across 2528 decoded frames. Each stop was checked against both outputs. The first eight frames from the release boundary had no bright pixels in the caption region. In the sampled windows after each stop, the minimum 500 Hz background amplitude was 1837 and the maximum residual RMS was 7 in signed 16-bit PCM.
- A separate local gemma4:26b run completed an approved answer and automatically cancelled a withdrawn draft while it awaited review. Two model calls remained on the usage record. PostgreSQL checks covered schema 23 to 24, a fresh database, old reader compatibility, tenant isolation, role checks, stale receipts and a handoff between local supervisors. Back up the team database before upgrading.
- Windows x64 passed 799 default Rust tests (245 ignored), 4 Node checks and 10 additional integration runs. Formatting and strict Clippy passed with checks for both Mac targets. The Windows portable build, unsigned MSI and node ZIP were produced and verified. Local PostgreSQL, model and speech tests ran outside the sandbox with disposable profiles.
- Real notification and viewer delays, physical capture, separate machines, sustained streaming, signing, clean installation and native macOS testing remain open.

## 2026-12-27 · 0.2.143 Team answer history

[Source 9294f9c](https://github.com/jihuisoftware/orange-streaming/commit/9294f9c3beee427778a08a63944ba5c86e956117) · [Guide and reproduction](team-answer-history.md) · [Windows measurements and hashes](evidence/windows-0.2.143-team-answer-history.json)

- Team members can look up viewer selections by show and playout generation. The archive separates command acceptance, review decisions and local media completion. Pages and clipboard exports omit message bodies, viewer names, drafts and spoken lines. The service checks withdrawal both before accepting a linked model approval and before dispatch.
- Two synthetic questions reached the installed gemma4:26b model. The operator approved a fixed Mandarin replacement for the first draft. A provider withdrawal blocked approval of the second. After chat cleanup the archive retained one finished and one rejected turn. Both RTMP connections stayed open across 1018 landscape and 1018 portrait frames. The largest voice onset difference was 310 samples (6.46 ms). The largest tail peak after the approved line was 0 in signed 16-bit PCM. The test measures the receiving files, independently of public viewer playback.
- The separate manual reply used 0 model calls. A read-only member retrieved its timing and approval after cleanup. Tests with isolated PostgreSQL databases verified an upgrade from schema 22 to 23 and a fresh setup. They checked the cancellation of a queued approval, preserved a legacy completion without invented timing and returned pages of 50, 50 and 5 entries despite a newer insert. Back up team data before updating.
- Windows x64 passed 796 default Rust tests (244 ignored), 4 Node checks and 9 additional integration runs. Strict Clippy passed on Windows and both Mac targets. The portable build, unsigned MSI and node ZIP were produced and their inventories checked. PostgreSQL, the local model server and Mandarin voice tests ran outside the sandbox with temporary profiles.
- Real accounts, physical devices and nodes, sustained streaming, signing, clean machine deployment and native Mac acceptance remain open.

## 2026-12-27 · 0.2.142 Operator-written team replies

[Source 35419e5](https://github.com/jihuisoftware/orange-streaming/commit/35419e51ff261ff677bba0309f20168e43b24d74) · [Guide and reproduction](team-replies.md) · [Windows measurements and hashes](evidence/windows-0.2.142-team-replies.json)

- A scheduled presenter can speak a team member's answer with the model allowance set to zero. Authorised operators can submit, revise, reject or approve one shared proposal. Changing the text requires a new approval. Drafts expire within two minutes or when the original question expires. Console receipts distinguish acceptance from confirmed programme completion.
- On the packaged service, a writer submitted a reply and a separate reviewer approved it. Two concurrent approvals created one accepted command. Withdrawal, a demoted writer, expiry, rejection, stale edits and generation changes prevented approval. The worker reported completion. Usage recorded zero model calls. No pending drafts or command payloads remained after the test.
- Independent decodes covered 240 landscape frames and 240 portrait frames. Both local RTMP connections stayed open. The first second had peaks of 0 and 0. Overall audio peaks were 30732 and 30732 in signed 16-bit PCM. These measurements establish sound and picture at the test receivers. The spoken wording and public audience experience still need review.
- Disposable PostgreSQL tests covered a schema 21 to 22 upgrade and a fresh database, including a busy presenter, a missing worker capability, a changed scene and cancellation before dispatch. The team programme test also checked two local generations and a supervisor loss. PostgreSQL and Mandarin synthesis required local execution outside the sandbox. Back up the database before deploying the new service.
- Windows x64 passed 790 default Rust tests (243 ignored), 4 Node checks and 8 additional integration runs. Formatting and strict Clippy passed, including both Mac targets. The portable build, unsigned MSI and node ZIP were produced and the file inventories verified.
- Public platforms, real equipment, separate machines, long runs, clean installation and upgrades, signing and native macOS testing remain open.

## 2026-12-27 · 0.2.141 Comment shortlists

[Source 7cae0e1](https://github.com/jihuisoftware/orange-streaming/commit/7cae0e1d66cf4c374efd1557f480f4ccd0dbc984) · [Guide and reproduction](comment-shortlists.md) · [Windows measurements and hashes](evidence/windows-0.2.141-comment-shortlists.json)

- An independent studio can prioritise up to 20 viewer questions across YouTube and Twitch. A team can share a separate shortlist per scheduled show. Both desks retain existing expiry, withdrawal and approval rules. Ordering consumes no model allowance and sends no card or speech.
- The packaged service upgraded a disposable PostgreSQL 17 database from schema 20 to 21 with a pending comment and retained the order across restart. The same exercise passed on a fresh schema 21 database. Back up the team database before upgrading. Rollback requires the previous binaries and their matching backup.
- Of 2 simultaneous edits to the same order, 1 succeeded. The service rejected a viewer, a different team and a stale generation. After 125 accepted messages the queue stayed at 80 and kept all 3 prioritised rows. Tests verified withdrawal, a ban, expiry, dismissal, a single answer request on retry, cancellation before dispatch, 28 metadata-only edits and complete removal on disconnection.
- With synthetic comments and local receivers the desktop exercised shortlist ordering, scoped withdrawal and card display across 1218 decoded frames. The Mandarin operator test traced one cancellation, one rejection and one approved answer across 501 frames. All three decoded outputs were silent before approval. The speech test used the local Windows voice service outside the sandbox. PostgreSQL also required a local run outside the sandbox.
- Windows x64 passed 786 default Rust tests (242 ignored), 4 Node checks and 10 additional integration runs including both database starting versions. Formatting and strict Clippy passed on Windows with cross-target checks for both Mac architectures. The portable build, unsigned MSI and node ZIP were produced and the packaged inventories were verified.
- Public platform accounts, physical equipment, separate machines, long runs, signing, clean installation and native Mac acceptance remain open.

## 2026-12-27 · 0.2.140 Live media cues

[Source fd79aa7](https://github.com/jihuisoftware/orange-streaming/commit/fd79aa7230fbb8e065d319025f9c72f23c774c47) · [Guide and reproduction](live-media-cues.md) · [Windows measurements and hashes](evidence/windows-0.2.140-live-media-cues.json)

- Both local desks can prepare one position in a playing file, then confirm playback or a silent hold. The independent studio also has per-file transport, volume and audio sends. The original decoder stays live until confirmation. Readiness expires after 90 seconds. Changes to the scene, standby or transport invalidate a pending position.
- Two local receivers and a clean MP4 produced 603 decoded frames across both trials, with 279 frames at 25 fps and 324 frames at 30 fps. Every frame matched the expected hold, resume and loop sequence at a colour sample and a masked point. The worst RGB channel difference was 3 out of 255. Both RTMP connections stayed open in each trial. The tests checked cadence across 1032 AAC packets. The 500 Hz background amplitude stayed at or above 4087 during adjustments. The strongest excluded file tone in the sampled clean recording windows was 1 in signed 16-bit PCM.
- MP4, WAV, MP3 and M4A retained the previous player when the test library was missing. A valid preparation held the selected block at 575 ms and resumed with sound. The desktop test discarded an earlier cue, reopened a ready position, held at 3794 ms and returned to the 500 ms in point. The armed take fired 159360 programme samples later, on the first 25 fps boundary after the 3295 ms excerpt. The recording closed normally and the saved scene stayed unchanged.
- Windows x64 passed 781 default Rust tests (240 ignored), 4 Node checks and 24 additional integration tests. Formatting, workspace Clippy and strict checks for both Mac targets passed. The Windows portable build, unsigned MSI and node ZIP were produced. Both file inventories and the packaged worker hashes were verified.
- Physical devices, public platform accounts, long runs, failover on independent machines, installation and upgrades, signing and native macOS testing remain open.

## 2026-12-27 · 0.2.139 Live layer controls

[Source 07fcf09](https://github.com/jihuisoftware/orange-streaming/commit/07fcf09063617e6901668d56018163024b7c442f) · [Guide and reproduction](live-layers.md) · [Windows measurements and hashes](evidence/windows-0.2.139-live-layers.json)

- The independent studio and Windows room can fade multiple layers together with separate targets for landscape and portrait. An operator can redirect a running fade, restore previous targets or reset every eligible layer. Changes last for the current visit. Playback, sound, capture and automatic actions continue. Lowering opacity can expose underlying content.
- The packaged worker sent two local RTMP streams and wrote one clean MP4 per trial. Tests decoded 597 frames across the six outputs, with 273 frames at 25 fps and 324 frames at 30 fps. The largest absolute RGB channel difference at the four sampled points was 4 out of 255. Checks covered the source mask, clean overlay exclusion, locked layer, interrupted fades, a dissolve and a fresh visit. The connections stayed open. All 1020 AAC packets were checked for cadence. The lowest peak across full 100 ms blocks of the test tone during adjustments was 4106 in signed 16-bit PCM.
- The [additional presenter test](https://github.com/jihuisoftware/orange-streaming/commit/c7787f1f557aa8951ecb478adec68b4195c186ea) alternated which canvas hid a 2D, GLB or VRM presenter. It decoded 374 frames and checked visibility on 254 settled frames. Each renderer kept its identity and its clock advanced. The required VRM credit stayed visible on all 20 checked frames with the character hidden. This check uses the native image because a reduced thumbnail lost the small lettering.
- The desktop test cancelled a review, hid a layer over 300 ms, reattached to the same recording and restored the previous target immediately. The saved layout stayed unchanged. Session export matched the two confirmed desktop edits and all four worker receipts in each trial.
- Windows x64 passed 775 default Rust tests (237 ignored), 4 Node checks and 16 separately selected integration tests with packaged workers. Formatting and strict Clippy passed for the workspace with additional checks for both Mac architectures. The portable build, unsigned MSI and node ZIP were produced. Portable and node inventories were verified.
- Real capture and playback devices, public accounts, sustained streaming, physical node failover, installation and upgrades, signing and native macOS testing remain open.

## 2026-12-27 · 0.2.138 Live output monitoring

[Source 99b41cc](https://github.com/jihuisoftware/orange-streaming/commit/99b41cc68cd9f79f7b9bd912256c8ed688d26ba7) · [Operating and testing the monitor](output-monitoring.md) · [Windows measurements and hashes](evidence/windows-0.2.138-output-monitoring.json)

- The local desk can compare public and clean recording pictures from the same programme sample. Operators can listen to the monitor column, stream mix or recording mix without changing the mixer. Switching sources stops playback. A recording pause or restart invalidates previous subscriptions and private preview requests.
- At 25 and 30 fps the packaged worker routed independent 500, 1,000 and 1,500 Hz tones. The checks inspected 150 PCM blocks and 76 listening pictures. FFmpeg decoded 488 video frames from two landscape receiver files and six recording segments. The largest measured amplitude at an unselected test frequency was 0.381 against a limit of 50. A portrait test matched both pictures after a cut, under custom standby and on return.
- The independent desktop switched from a silent public mix to a private test tone. The mixer revision stayed unchanged. A simulated speaker clock measured a maximum P95 picture-to-clock difference of 68.48 ms across those two selections. The test opened no physical playback endpoint and cannot establish acoustic latency.
- The workspace passed 767 tests with 234 ignored by default. Ten selected worker tests, three desktop tests and four Node tests passed separately. Formatting, strict Clippy on Windows and both Mac targets, the portable manifest and node executable comparisons passed. Physical endpoints, live accounts, sustained operation, physical nodes, installation and upgrade, native Mac operation and migration remain open.

## 2026-12-27 · 0.2.137 Clean recordings

[Source c4e6a70](https://github.com/jihuisoftware/orange-streaming/commit/c4e6a70f40365f47711e0ddf19877cfe76033f41) · [Operator guide and reproduction](clean-recording.md) · [Windows measurements and hashes](evidence/windows-0.2.137-clean-recording.json)

- The studio and classic Windows room editor now compare the full draft with a clean view. Mark layers for exclusion and enable clean recording before launch. Marking a layer leaves its audio routing intact. The clean view omits live cards and presenter captions while preserving source masks, attribution and standby.
- At 25 and 30 fps the packaged worker published both canvases and encoded a separate local view on one of them. FFmpeg checked 610 public frames, 232 initial recording frames, 70 replay frames and 30 frames after recording restarted. The picture checks included a marked graphic, a live card, a dissolve, source masking and a custom standby. Both public audio tracks were silent in each trial while the recording contained the private test tone.
- In a separate VRM trial all 42 frames of each output carried the character and its required credit. The public receiver showed the product heading and speech caption on 41 frames. The clean file contained neither panel and retained the spoken audio. The recording-only desktop test used one video encoder, reopened the same background session and checked 43 decoded frames.
- The workspace passed 765 tests with 231 ignored by default. Twelve selected desktop and worker tests and four Node tests passed separately. Formatting, strict Clippy on Windows and both Mac targets, the portable manifest and node executable comparisons passed. Physical devices and encoder limits, real accounts, sustained operation, multi-host trials, installation, upgrades and native Mac migration remain open.

## 2026-12-27 · 0.2.136 Slideshow end conditions

[Source c64c242](https://github.com/jihuisoftware/orange-streaming/commit/c64c242694d2f80f2ada509d06b84c41295f510f) · [Scheduling and reproduction](slideshow-automation.md) · [Windows measurements and hashes](evidence/windows-0.2.136-slideshow-automation.json)

- The independent studio can follow a finite slideshow into a preloaded scene or advance a playlist. A separately approved final hold can stop all outputs. The control panel identifies the affected action and asks for confirmation when changing a linked slideshow. Saving a preset preserves the hold and excludes shutdown permission.
- The desktop test cancelled a proposed jump, approved a second jump, reattached to a paused presentation and resumed with 900 ms left. The take occurred 23 frames later at 25 fps. Another test let a presentation expire during a playlist pause, cancelled shutdown, rejected a stale command and confirmed the recording continued.
- At 25 and 30 fps the packaged worker followed a mid-show jump, an incoming dissolve, a playlist advance and a paused final set. FFmpeg decoded 1,677 video frames and checked the cadence of 2,865 audio packets across four local RTMP streams and two portrait MP4 recordings. Both runs reached the first frame boundary at or after each expected deadline. The last video packet preceded shutdown by exactly one frame. Both sessions ended with the recorded playlist stop reason.
- The workspace passed 758 tests with 228 ignored by default. Twelve worker integration tests, three desktop integration tests and four Node tests passed separately. Formatting, strict Clippy on Windows and both Mac targets, portable verification and node executable comparisons passed. Physical devices, live accounts, sustained operation, physical nodes, installation, upgrades and native Mac migration remain open.

## 2026-12-27 · 0.2.135 Image slideshows

[Source 93ed287](https://github.com/jihuisoftware/orange-streaming/commit/93ed2873309aa086f05837ebc9b7330f64793c15) · [Authoring and live controls](slideshows.md) · [Windows measurements and hashes](evidence/windows-0.2.135-slideshows.json)

- A slideshow layer supports ordered PNG and JPEG pages, individual durations, an optional paused start and three end modes. Live operators can pause, step, jump, resume and restart. A new scene visit restores the authored order and start mode. The preview has its own timeline.
- Tests covered batch import, stale replacements, order, undo, timing, missing files, aspect changes, transparency, rotation, per-image exclusions, room and scene packages and rebinding layout slots. The studio control test advanced a paused slideshow, reattached to a background recording and checked five exported actions without original paths or digests.
- The packaged workers ran a 25 fps studio presentation with a preload and a 30 fps classic room presentation. FFmpeg decoded 1,137 frames across four local RTMP streams and two MP4 recordings. Every frame matched the expected slide timing and mask at the sampled positions within four RGB levels. The test tone looped three times in each run. The decoder checked 1,962 audio packets and the generated tone remained audible during the tested page changes.
- The workspace passed 750 tests with 225 ignored by default. Nine selected worker integration tests, one desktop test and four Node tests passed separately. Formatting, strict Clippy on Windows and both Mac targets, the portable manifest and node executable comparisons passed. The file selection fixture supplied local paths directly. Native picker interaction, actual devices and channels, endurance, physical nodes, installation, upgrades and native Mac migration remain open.

## 2026-12-27 · 0.2.134 Presenter caption layouts

[Source 12b2a9e](https://github.com/jihuisoftware/orange-streaming/commit/12b2a9e15fc5a9d061dcca034c87bf4b85626135) · [Layout controls and reproduction](presenter-captions.md) · [Windows measurements and hashes](evidence/windows-0.2.134-presenter-captions.json)

- The independent studio and Windows room editor let operators rehearse both output layouts with the selected segment or sample speech. The programme freezes the settings with the rundown. The shared caption renderer supports two lines, independent margins, text alignment, three colour schemes and a product title toggle per canvas.
- UI tests exercised portrait edits, copying and resetting one layout, the frozen launch configuration and classic room persistence. Renderer tests checked paging, rewind, legacy defaults and the space occupied by animated cards at 540p, 720p and 1080p.
- The packaged workers ran a 2D, GLB and VRM presenter with local Mandarin speech. FFmpeg decoded 909 video frames and read 1,506 audio packets from six local RTMP streams and three portrait MP4 files. The checks covered 834 frames across the five measured phases. On the half-resolution analysis frames, the speech panel cleared the lower card by at least one pixel and the landscape product heading moved above the upper card. The portrait heading stayed hidden. Captions cleared on takeover, the measured audio window was silent and speech resumed on handback.
- The workspace passed 743 tests with 223 ignored by default. Ten selected worker integration tests and four Node tests passed separately. Formatting, strict Clippy on Windows and both Mac targets, the portable manifest and node executable comparisons passed. The first restricted run could not open Windows speech. The speech trials passed with local speech service access. Physical devices, live channels, long runs, multi-host checks, installation, upgrades and native Mac migration remain open.

## 2026-12-27 · 0.2.133 Live text controls

[Source adee9fb](https://github.com/jihuisoftware/orange-streaming/commit/adee9fb9450c1f8930fc28aeaf5ca11736e0dcc9) · [Operator workflow and reproduction](live-text.md) · [Windows measurements and hashes](evidence/windows-0.2.133-live-text.json)

- Operators can review a temporary replacement for an unlocked title or announcement, hide it, show or replay it, and restore the original text. Both canvases change together. The worker preserves keyframes, preloads and media transport. Each new scene visit starts with the saved copy.
- The studio test cancelled a draft, approved another, hid the layer, reattached to a background recording and recovered the live state. After replay and restore, the five accepted actions appeared in history without the wording. A classic room test rejected a stale session and kept its WAV position aligned with the programme clock as the countdown advanced.
- Two packaged worker runs at 25 and 30 fps applied seven changes each. FFmpeg decoded 762 video frames in total from two local RTMP receivers and an MP4 recording at each rate. Title width, blank intervals and ticker visibility matched the frame receipts. Both connections stayed open through the preloaded take and re-entry.
- The workspace passed 735 tests with 222 ignored by default. Eleven selected interop tests and one desktop test passed separately. Four Node tests, formatting and strict Clippy on Windows and both Mac targets passed. Verified the portable files and compared all three node executables. Installation, upgrades, real devices and accounts, endurance, multi-host operation and native Mac migration remain open.

## 2026-12-27 · 0.2.132 Scrolling text

[Source 6fe382c](https://github.com/jihuisoftware/orange-streaming/commit/6fe382c9d49d859a77ed0d8034fb96e9a8006928) · [Guide and reproduction](scrolling-text.md) · [Windows measurements and hashes](evidence/windows-0.2.132-scrolling-text.json)

- Add a scrolling announcement in the studio or Windows room editor, or enable scrolling on an existing text layer. Set the direction, speed, spacing, entry and background. A single pass clears the entire layer. Rehearsal uses the draft timeline. A layout export preserves the style while leaving the text to the recipient.
- Tests checked sample boundaries, very long elapsed times, title compatibility, opposite directions, three resolutions, transparent pixels, overlapping layers, rotation, keyframes, room persistence and undo. The compositor reused its viewport and matched a full repaint.
- The packaged Windows worker sent landscape and portrait RTMP to two local receivers while recording portrait video. Across 25 and 30 fps, FFmpeg decoded 1,047 frames in the scrolling tests. The largest spread in glyph displacement relative to packet time was 1.4 pixels against a 4 pixel limit. Both runs rejected a changed preload, preserved the connections, cleared the single pass and restarted scrolling on re-entry.
- The workspace passed 730 tests with 219 ignored by default. Nine selected integration tests passed separately, covering scrolling, timers, keyframes, layouts, masks, trimmed subtitles and 2D, GLB and VRM overlays. Four Node tests and strict Clippy on Windows and both Mac targets passed. The portable manifest and node executables matched. MSI creation was checked. Installation, upgrades, real devices and channels, endurance, multi-host operation and native Mac migration remain pending.

## 2026-12-27 · 0.2.131 Reviewed catalogue updates

[Source 702859e](https://github.com/jihuisoftware/orange-streaming/commit/702859e93db91b9cc42abd1d19f072cf2f757358) · [CSV workflow and reproduction](catalogue-updates.md) · [Windows measurements and hashes](evidence/windows-0.2.131-catalogue-updates.json)

- The shared programme editor exports a versioned update table. Operators can compare it or a six-column CSV against the room, resolve stale entries, accept drafts and approve individual rows. Omitted entries stay in place. An approved change can replace selected exact copies of the previous script or append a new segment. The review summary includes hidden decisions. The whole update can be undone while the draft remains unchanged.
- Focused tests covered CSV round trips, duplicate and malformed rows, version conflicts, stale edits, ambiguous scripts, cancelled reviews, size limits and a single Windows room revision for both lists. A stale room save could not overwrite the update.
- A Windows fixture launched three shows from one synthetic room and edited a separate draft between launch and the first presenter take. The prepared speech durations were 3.53, 10.49 and 3.53 seconds for the original, updated and restored versions. All three recordings decoded with audible speech. Each session retained the expected script and one approved product. The additional draft stayed out of the programme. The file picker path was supplied by the fixture.
- The default workspace suite passed 723 tests with 218 ignored. Five additional desktop integration tests and four Node tests passed. Formatting and strict Clippy passed on Windows and both Mac targets. Built the portable directory, MSI and node ZIP and checked the manifest and matching node executables. External spreadsheet applications, the native picker, live accounts, physical devices, long sessions, physical nodes, installation, upgrades and native Mac acceptance remain open.

## 2026-12-27 · 0.2.130 Explicit sources for viewer answers

[Source 73f82cd](https://github.com/jihuisoftware/orange-streaming/commit/73f82cddb6a6f4409f689a24254b664aa4cea222) · [Operator controls and reproduction](answer-sources.md) · [Windows measurements and hashes](evidence/windows-0.2.130-answer-sources.json)

- In the independent studio an operator can select one to three approved products or knowledge entries for a single pending comment. The worker checks the selection against its frozen launch catalogue. The local model receives the chosen titles and facts without other catalogue matches or prior dialogue. The manual path keeps the question on the desk. Both paths require approval before speech.
- The operator can compare the question, facts and draft during review. Completed sessions resolve the chosen entries against the original rundown. Diagnostic exports omit the source mapping and the content. Regression tests covered a changed entry, withdrawals, reconnects, a presenter change, stale acknowledgement data and cross-question isolation.
- A synthetic question matched the wrong product by alias. With two sources selected, local Gemma 4 26B returned the intended product and price and omitted the conflicting product and price. The warm model draft took 4532 ms for this sample. The manual editor was ready in 45 ms. Neither figure measures speech latency. Both loopback receivers and the local recording were silent in the preapproval windows and contained audio after approval. Neither turn entered conversation memory.
- The default suite passed 713 tests with 217 ignored. Seven additional studio integration tests and four Node tests passed. Formatting and strict Clippy passed for Windows x64 and both Mac targets. Built the portable package, MSI and node ZIP and verified the manifest and matching node executables. These tests used simulated provider events and local recordings. Live channels, general model accuracy, real devices, long sessions, physical nodes, installation, upgrades and native Mac acceptance remain open.

## 2026-12-27 · 0.2.129 Instant replay across recording splits

[Source e0ac3f5](https://github.com/jihuisoftware/orange-streaming/commit/e0ac3f5c4cdb21ec8fca5d11addbb58671e792b5) · [Controls and local reproduction](instant-replay.md) · [Windows measurements and hashes](evidence/windows-0.2.129-instant-replay.json)

- Operators can enable a 10, 15, 30 or 60 second buffer during local recording and press F4 to save the latest decodable passage as a separate MP4. Each new recording starts with caching off. The recording mix and canvas determine the replay. Ordinary file splits preserve continuity, while pause, disconnect and format changes invalidate earlier media.
- A 25 fps landscape recording and a 30 fps portrait recording used two-second segments and kept one finalized segment each. The first saves lasted 9.840 and 6.018 seconds. The archive reopened both after rolling expiry and sought past the first split. The two receivers kept their connections. Checks covered 122 stream and 89 replay audio windows, keeping recording-only sound out of the stream and monitor-only sound out of the replay.
- In an early external RTMP trial with B pictures, audio ended 151 and 103 ms before the final video coverage. The replay writer now stops before a video reference that needs more audio coverage and bounds AAC to the retained picture interval. The two packaged tests preserved 44.1 kHz stereo. Audio ended 19.274 and 10.158 ms after video, within one AAC packet. All 535 video packets across six replays matched their sources.
- The default workspace suite passed 706 tests with 215 ignored. Five additional media tests, one native desktop archive test and four Node tests passed. Formatting and strict Clippy passed on Windows and both Mac targets. Built the portable directory, MSI and node ZIP and verified the manifest and matching node executables. Physical device and disk trials, platforms, long runs, installation, upgrades, physical nodes and native Mac acceptance remain open.

## 2026-12-27 · 0.2.128 Live recording bookmarks

[Source e09f28d](https://github.com/jihuisoftware/orange-streaming/commit/e09f28dcfd9e426d1234c36ea3966bf71d8ddcd6) · [Controls and local reproduction](recording-bookmarks.md) · [Windows measurements and hashes](evidence/windows-0.2.128-recording-bookmarks.json)

- In the independent studio and Windows room controls, press F5 or use the recording button to mark a highlight, interaction, product or review point. An optional private note goes to local session history. Only a committed entry is shown as saved. The archive filters bookmarks by category and note and opens a muted selection around the marked picture.
- The packaged Windows worker recorded a synthetic 30 fps portrait programme across an automatic split, pause and resume, then a new FLV run. All four bookmarks reopened on their own files, including a linked MP4 review copy. The maximum difference from the nearest independently demuxed video packet was 0.667 ms. This measures file-relative timestamp alignment. Operator reaction and platform delays were outside the test. All four desktop selections exported and decoded at the marked time.
- Two local RTMP connections with B pictures produced separate files. Both bookmarks matched a video presentation timestamp exactly. A rolling recording expired the marked file as intended. The loopback receiver retained 188 consecutive video frames. Tests also rejected duplicate, paused, stopped, invalid and stale requests, checked room isolation and confirmed the private note was absent from status and diagnostics.
- 697 default workspace tests passed with 213 ignored. Six explicit media tests, two desktop integration tests and four Node tests passed. Formatting and strict Clippy passed for Windows and both Mac targets. Built the portable directory, MSI and node ZIP and checked the manifest and matching node executables. Physical devices, platform accounts, disk faults, long runs, physical nodes, installation, upgrade and native Mac acceptance remain open.

## 2026-12-27 · 0.2.127 Recording highlights

[Source 8607aef](https://github.com/jihuisoftware/orange-streaming/commit/8607aef98e4648ebbff3447ef47beee37b3af5ec) · [Controls, selection rules and reproduction](recording-highlights.md) · [Windows measurements and hashes](evidence/windows-0.2.127-recording-highlights.json)

- Recording review now supports in and out marks, timecode edits, shortcuts for the preceding 15, 30 or 60 seconds, first and last picture checks, muted preview and export to a separate MP4. The original file stays intact. The export includes the original audio even when playback is muted. Files are checked before publication and an existing destination is never replaced.
- A requested 317–6617 ms interval yielded 1000–6600 ms on the 25 fps landscape recording, the 30 fps portrait recording and the MP4 copy of a local FLV. The clips decoded 140, 168 and 140 frames respectively. All three reopened as scene media. Two local RTMP recordings with B pictures retained 44.1 kHz stereo and the original 80 ms separation between the first decode and display timestamps. Across five exports every one of 488 video and 852 audio packets matched the independent source hash and rebased timestamp checks.
- Desktop tests marked, checked and previewed three recordings. The preview stopped at the final selected picture. Moving the start to the preceding keyframe invalidated the confirmation and required a fresh check. Each saved file reopened and supported native seeking. Tests supplied the filename at the file picker boundary.
- 687 default workspace tests passed with 211 ignored. Five explicit media tests, one desktop integration test and four Node tests passed. Regressions covered segment changes, pause and resume, crash recovery and rolling retention while streaming to a local receiver. Formatting and strict Clippy passed for Windows and both Mac targets. Built the portable package, MSI and node ZIP and verified the manifest and matching node executables. Native Mac playback, real devices and accounts, slow and full disks, long runs, physical nodes, installation and upgrades remain open.

## 2026-12-27 · 0.2.126 Configurable speech ducking

[Source a02742d](https://github.com/jihuisoftware/orange-streaming/commit/a02742d798109849f0d51030a486d7544a871538) · [Mixer controls and local regression](speech-ducking.md) · [Windows measurements and hashes](evidence/windows-0.2.126-speech-ducking.json)

- Choose the microphone, presenter or either as the trigger. Lower media, system sound or both, with a configurable threshold, retained level, attack, hold and release. The default switch preserves the previous detector threshold and timing. Each output shows its own trigger level, threshold and gain reduction. The independent studio can apply just this effect to a live mix without replacing other settings.
- A ten-second desk test used 440, 660 and 880 Hz signals. With the microphone excluded from the streaming mix, both background tones stayed near 4096 there. In recording and monitoring the requested 40% level measured near 1638 for each selected tone. All three tracks completed without gaps.
- In the packaged Windows worker, an announcement with a 55% background setting left 56.20% of the 500 Hz reference amplitude in the loopback stream and 56.27% in monitoring. Recording excluded the voice and retained 100%. After switching the voice to recording and monitoring with a 15% setting, these outputs measured 15.64% and 15.69%. All three returned to within 0.01 percentage points of their starting amplitudes after interruption. Both AAC files passed packet spacing checks.
- 680 default workspace tests passed with 209 ignored. Five additional packaged media tests and four Node tests passed. The restricted Windows speech API failed during the first local trial. The final tests used local synthesis outside the sandbox. Regression checks included the original ducking behavior, speech interruption and scene cuts with 2D, GLB and VRM presenters. Formatting and strict Clippy passed for Windows x64 and both Mac targets. Built the portable directory, MSI and node ZIP, verified the manifest and compared all three node executables.
- Physical microphones, speaker feedback, actual devices, live platform playback, long runs, physical nodes, signed installation, upgrades and native Mac checks remain open.

## 2026-12-27 · 0.2.125 Resumable team scene transfers

[Source d65ab1b](https://github.com/jihuisoftware/orange-streaming/commit/d65ab1b8e6dfbbecb2108f068bb1e641786255a5) · [Usage, protocol and reproduction](team-transfers.md) · [Windows measurements and hashes](evidence/windows-0.2.125-team-transfers.json)

- Operators can pause and continue scene uploads and downloads within one desktop task. A lost upload reply triggers a check for the next byte or a committed version. The desktop checks resumed download ranges, the selected digest and final length before saving to a new file. Rehearsal imports share the retry path.
- Uploads use 1 MiB parts and private temporary files tied to a member and team. The service rechecks publishing rights before committing. An idle upload can expire after ten minutes. A service restart can require resending the package. The original whole-file endpoints remain available.
- On one Windows host the desktop controller paused a 14,400,651-byte synthetic scene at 2,097,152 bytes on upload and 2,064,384 bytes on download. Progress stayed fixed for 100 ms each time. Both directions resumed without restarting, and the saved package matched the original. A separate client recovered at byte 1,048,576 of 1,440,997. Tests covered a 35-byte read across two database chunks, denied access after demotion or revocation, corrupted data, cancellation and backup restore.
- The workspace suite passed 668 tests with 208 ignored. All nine focused transfer tests passed again. The packaged team service passed the disposable PostgreSQL rehearsal. Six additional media tests and four Node tests passed. Formatting and strict Clippy passed for Windows x64 and both Mac targets. Built the portable directory, MSI and node ZIP and verified the portable manifest and matching node executables.
- These tests used loopback connections and synthetic media. Production proxy behavior, sustained poor connectivity, maximum-size files, device and platform trials, physical multi-node recovery, installation, upgrade and native Mac checks remain open.

## 2026-12-27 · 0.2.124 Asset-free scene layouts

[Source 610b424](https://github.com/jihuisoftware/orange-streaming/commit/610b424fed232a2e0287744746c18a40e2dbb3a9) · [Guide and receiver frames](asset-free-layouts.md) · [Three-scene example](../assets/templates/StudioSet.orange-layout) · [Windows measurements and hashes](evidence/windows-0.2.124-layouts.json)

- Independent studio and room editors can export one design or an entire scene set to an asset-free layout. It preserves style, placement, motion, masks and numbered content slots. The file excludes the original wording, names, media, asset identifiers and capture bindings. Ordinary scene and room packages continue to include source files.
- The recipient selects pages, supplies local content or explicitly omits slots, and appends the set in one undo step. Duplicate file references share assignments. Cancelling before confirmation does not copy selected files. Failed validation leaves the scene list unchanged. Replacement media starts muted from the beginning and devices require a new binding.
- The Windows test exported a three-scene layout with private markers and removed the source directory. Replacements included a generated logo and video, local captions, new text and a built-in presenter. Two loopback receivers stayed connected through both takes. Each output, including the MP4, decoded 132 frames and showed 36 caption frames. The full audio peak was zero on all three outputs despite a tone in the replacement video. The pixel checks covered 362 frames outside the cut margins.
- The default suite passed 659 tests with 208 ignored. Ten explicitly selected native Rust tests and four Node tests passed separately. Regressions covered 2D, GLB and VRM overlays, masks, motion, media fades, caption timing, preview seeking and automatic takes. Formatting and strict Clippy passed on Windows x64 and both Mac targets. Built the portable directory, x64 MSI and node ZIP. Verified the manifest and matching node executables. Device, platform, sustained streaming, physical multi-node, installation, upgrade and native Mac acceptance remain deferred.

## 2026-12-27 · 0.2.123 Rectangular source masks

[Source 3520b8e](https://github.com/jihuisoftware/orange-streaming/commit/3520b8ec4b13cc2bdfb15b0dcfee6bffa18273a3) · [Operator instructions, scope and reproduction](source-masks.md) · [Windows measurements and package hashes](evidence/windows-0.2.123-source-masks.json)

- Studio and room editors now accept up to eight source rectangles per capture, image or MP4 layer. Operators can drag on the composite preview, redraw without first clearing an existing region, edit coordinates, undo and copy masks from other views of the same source. The compositor combines exclusions across repeated sources in the current scene. Source files and shared frames remain intact. Export and team publication guidance warns that packages contain unmasked originals.
- Geometry tests covered 64 canvas, rotation, mirror, flip and fit combinations. Other cases exercised source resize during motion, a full 96-region scene, camera identity, transparent pixels, missing captures and duplicate video ranges. Rehearsal uses masks from hidden copies without decoding them. A separate scene sharing the same poster retained its own appearance.
- A synthetic MP4 had a red marker and a changing cyan/white patch. The worker rejected a malformed take, then dissolved to a mirrored layout. At 25 and 30 fps the two loopback receivers and MP4 produced 639 decoded analysis frames. None contained pixels matching the red marker threshold. The public patch continued to change and both connections remained active. This result covers the fixture only. Changes in content, framing and source bindings require fresh inspection.
- The default suite passed 653 tests with 207 ignored. Twelve selected native Rust tests and four Node tests passed separately, including 15 animated transitions, subtitle timing, keyframes, media fades, preview seeking and 2D/GLB/VRM overlays. Strict Clippy passed on Windows x64 and both Mac targets. Generated the portable directory, x64 MSI and node ZIP. The portable manifest and node executable comparison passed. Physical devices, accounts, endurance, physical multi-node, install, upgrade and native Mac acceptance remain deferred.

## 2026-12-27 · 0.2.122 Live timer controls

[Source efe85cc](https://github.com/jihuisoftware/orange-streaming/commit/efe85ccdae3294dd46e0103380a12061322c707b) · [Controls and local reproduction](live-timers.md) · [Windows results and package hashes](evidence/windows-0.2.122-live-timers.json)

- The independent studio and Windows room controller can pause and resume one on-screen clock, reset it or adjust its reading. Changes affect the current scene visit only. The worker validates the session, scene, standby generation, revision and link. The journal and diagnostic export retain the applied frame and reading without the completion message.
- An approved automatic take or final playlist stop follows the linked clock through a pause. Its position is locked until the operator removes the link. In both 25 and 30 fps tests, the clock held for 105,600 samples on each of two separate pauses. The other timer kept counting. Both the cut and final stop occurred at the predicted programme sample. The two receivers retained their connections.
- The two local receivers and MP4 recordings yielded 1,641 decoded frames. The checker measured the visible progress bar on 1,584 frames, including 726 during linked pauses. Its largest error was below 0.39 percentage points. A classic room recording retained three timer edits. In the desktop test the worker kept a paused five-second countdown during background handoff and took the next scene exactly 240,000 samples after resume.
- The default suite passed 646 tests with 206 ignored. Eleven selected native Rust tests and four Node tests passed separately. Formatting and strict Clippy passed on Windows x64 and both Mac targets. Generated the portable build, x64 MSI and node ZIP, checked the manifest and compared the node executables. Real devices, public accounts, endurance, physical multi-node, install, upgrade and native Mac acceptance remain deferred.

## 2026-12-27 · 0.2.121 On-screen scene timers

[Source 6a133f4](https://github.com/jihuisoftware/orange-streaming/commit/6a133f4d2ceb92c8d37b3f9029e17112df924b73) · [Operator guide and reproduction steps](scene-timers.md) · [Windows measurements and package hashes](evidence/windows-0.2.121-scene-timers.json)

- The room and studio editors can add countdown or elapsed-time layers. The [one-minute waiting scene](../assets/templates/DawnCountdown.orange-scene) places a countdown on Orange Dawn. Digits and separators are rasterized before activation. A timer can change colour, show a progress bar and switch to a message, hide or stay at zero. Draft controls rehearse the timer without changing live output.
- The first frame of each scene sets its clock. A preloaded take can follow a countdown already on air. Playlist holds and a separately approved final stop can use the same layer. A changed duration or unavailable countdown invalidates approval. Pausing the playlist leaves visible timers running. Imported lists do not grant permission to end a session.
- At 25 and 30 fps the worker accepted the first timer trigger after more than a second had elapsed and switched exactly four seconds after scene entry. The next two scenes ran for three and two seconds, including each 400 ms incoming dissolve. The confirmed final stop occurred at the expected 48 kHz sample. The two loopback receivers and local MP4 retained the last picture at both rates. Of 1,548 decoded frames, 1,287 were checked for progress and warning colour. The largest bar width error was 0.59 percentage points or less. The desktop control test also selected a running six-second countdown and verified all three journal events without exporting the message text.
- The default workspace suite passed 642 tests with 203 ignored. Eight selected native Rust tests and four Node tests passed separately. Regression checks covered media ends, keyframes, fades, final-stop consent and the independent session timer. Strict Clippy passed on Windows x64 and both Mac targets. The portable build, x64 MSI and node ZIP were generated and the portable and node contents verified. Real devices, accounts, endurance, physical multi-node, installer, upgrade and native Mac acceptance remain deferred.

## 2026-12-27 · 0.2.120 Scene layer motion

[Source dc6cffb](https://github.com/jihuisoftware/orange-streaming/commit/dc6cffb287e1542ffe2cfb2795ed9f10c3a9658c) · [Controls, example frames and reproduction steps](layer-motion.md) · [Windows measurements and package hashes](evidence/windows-0.2.120-layer-motion.json)

- The studio and room editor now support per-canvas keyframes for position, size and opacity. The timeline starts at scene activation. The two sides of a transition keep independent clocks. Operators can inspect the first pass, drag selected keys, change timing and interpolation, copy a track between layouts and undo edits. Old scenes omit motion settings.
- The built-in [Orange Dawn waiting scene](../assets/templates/OrangeDawn.orange-scene) uses 12 layers, 11 of them animated in both layouts. The team test published it as a standby, downloaded it to a new room and compared all layers before and after profile backup and restore. Both comparisons passed without starting the room. The disposable PostgreSQL test also checked isolation and permission changes.
- At 25 and 30 fps the native test held a preloaded scene for 900 ms, rejected a changed key and verified two dissolves, a reverse leg and a fresh take. Across two local receivers and the portrait recording it decoded 882 frames. It checked 210 blank frames and measured 639 rectangles. The other 33 transition frames were below the geometry threshold. The largest observed edge difference was 0.661 pixels on the reduced 160 × 90 or 90 × 160 analysis frames. The maximum brightness difference was 2.22 levels out of 255.
- All 632 default tests passed with 201 ignored. Seven selected interop tests, the team rehearsal and four Node tests passed separately. Regressions covered all 15 animated scene transitions, media fades, trimmed captions, chroma key and the 2D, GLB and VRM presenter paths. Formatting and strict Clippy passed for Windows x64 and both Mac targets. Built the portable directory, x64 MSI and node ZIP. The manifest and node executable comparisons passed. Device, platform, endurance, physical multi-node, installation, upgrade and native Mac acceptance remain deferred.

## 2026-12-27 · 0.2.119 Media layer fades

[Source 343541a](https://github.com/jihuisoftware/orange-streaming/commit/343541ab7895fdfb30c317732edf9254cfaf99c5) · [Settings and reproduction steps](media-fades.md) · [Windows measurements and package hashes](evidence/windows-0.2.119-media-fades.json)

- Local media layers now support independent audio and picture fade lengths. The editor draws the effective curves and current position. Trimming, seeking, looping and pause all use the selected playback clock. Picture opacity scales attached subtitles and the original layout opacity. Shared decoders preserve progress across a take while each side applies its own fades. Disabled fades leave existing scene fields unchanged.
- A transferred 2,177 ms excerpt ran at 25 and 30 fps. Two local RTMP receivers and the recording showed the intended ramps on both passes, including 60% portrait opacity. The largest brightness error across 717 sampled frames was 9 on a scale of 255. The largest difference from the expected relative tone level across 72 windows was 3 parts per thousand. Six paused editor positions showed the expected start, midpoint and full brightness without modifying the saved scene.
- The regression run covered all 15 animated scene transitions, continuous shared audio, trimmed and full-length captions, draft seeking during publication and two automatic takes at the scheduled sample. Both automatic cases reported zero skipped frames on either output.
- The default suite passed 624 tests with 200 ignored. Eleven selected native Rust tests and four Node tests passed separately. Formatting and strict Clippy passed on Windows x64 and both Apple desktop targets. Built and checked the portable directory, x64 MSI and node ZIP. The node executables matched the portable build. Device, platform, endurance, installation, upgrade and native macOS acceptance remain deferred.

## 2026-12-27 · 0.2.118 Recording timing checks

[Source c6ab8b6](https://github.com/jihuisoftware/orange-streaming/commit/c6ab8b60180fa670d777f357daefd6b94658d69a) · [Operator guide and regression steps](recording-timing.md) · [Windows measurements and package hashes](evidence/windows-0.2.118-recording-timing.json)

- Studio and room history now inspect the timestamps of a selected FLV or fragmented MP4, or scan all original segments of a finished session. Operators can cancel, filter for segments needing review, copy timing reports without file paths and jump to muted MP4 frame and waveform review. The scanner counts only complete tags or validated fragment pairs. A missing track or uncertain ending remains visible.
- The Windows test generated short audio with the 0.2.116 worker. The inspector correctly flagged the 25 fps FLV ending 58.667 ms early and the 30 fps MP4 ending 45.333 ms early, as well as both review copies. Across 11 current recordings the audio extended 0.666 to 18.667 ms beyond the picture, within one AAC unit. None triggered a tail warning. The largest difference from the packet and frame-count reference across all 15 files was 1 µs. Packet coverage alone does not measure lip sync.
- The desktop skipped two expired originals, inspected both retained segments, copied the redacted report and decoded a 30-frame window at the end with sound disabled. An interrupted worker left a separate recoverable 50-frame recording. The storage simulation ran six attempts with two receivers, each receiving 615 frames. Copies of the two partial writes yielded 12 and 17 frames.
- The default suite passed 618 tests with 198 ignored. Twelve explicitly selected Rust tests and four Node tests passed separately. Formatting and strict Clippy passed on Windows x64 and both Apple desktop targets. Built the portable directory, x64 MSI and node ZIP. The portable manifest and node executable comparison passed. Hardware, accounts, sustained operation, installation, upgrade and native Mac acceptance remain deferred.

## 2026-12-27 · 0.2.117 Audio coverage at recording boundaries

[Source 85c18b3](https://github.com/jihuisoftware/orange-streaming/commit/85c18b36ef52215e300a282ffa80166d6aad6ec1) · [Operation and regression steps](recording-boundaries.md) · [Before and after measurements](evidence/windows-0.2.117-recording-boundaries.json)

- Normal local shutdown now finishes pending AAC packets for both scene and full-screen presenter programmes. When a recorder pauses or stops separately, the file writer completes only the pending recording mix from a bounded history of already accepted video blocks. The live encoder and RTMP sessions continue. The desktop now distinguishes a pending pause from a completed pause. The byte count and duration stayed stable after the writer confirmed each pause. Supervised lease shutdown and external ingest retain their existing behaviour.
- Against the 0.2.116 portable worker, the 25 fps private-mix FLV fixture measured audio ending 48.7 ms early on pause, 53.7 ms early on recorder stop and 58.7 ms early on manual session shutdown. The recording-only scene was 58.7 ms short. The baseline runs intentionally failed the new coverage test and are excluded from pass counts.
- The packaged worker completed three streaming runs, nine recording parts, three continuous receiver files and two local-only recordings. In those 14 files, audio covered the final video frame and extended 128 to 896 samples (2.7 to 18.7 ms) past it. The checker allows up to one AAC unit of padding and 2 ms for timestamp rounding. The highest foreign-frequency amplitude was 13.67 against a threshold of 140. The marker routed only during the pause stayed below the detection threshold in the checked windows.
- The optimized storage fixture exercised a simulated 3500 ms stall, free-space limits and partial writes. Each receiver decoded 616 frames without reconnecting. The checker verified 13 complete parts and 2 recovery copies from six recording runs.
- 611 default Rust tests passed, with 197 ignored. Another 8 media tests, 8 desktop tests and one optimized fault-injection test ran explicitly. Four Node tests, the playlist and storage report checks and strict Clippy for Windows and both Apple targets passed. The Windows portable manifest and node executables were verified. The unsigned MSI was built and hashed.
- Tests used synthetic media and temporary profiles on one Windows PC. Real devices, authorised accounts, sustained operation, installation and native macOS trials remain deferred.

## 2026-12-27 · 0.2.116 End a show after a finite playlist

[Source eeb2d47](https://github.com/jihuisoftware/orange-streaming/commit/eeb2d47b61625ef1457f3332ea9f602fca64d519) · [Operator guide and test steps](playlist-end.md) · [Timing, recording and package checks](evidence/windows-0.2.116-playlist-end.json)

- A local studio playlist can stop streaming and recording after its last timed hold or media excerpt. This requires a choice on each finite run. The default keeps the final scene on air. Operators can disarm without ending the show. Standby, invalid media and cancellation clear the ending. An independent session timer can finish a paused show.
- The desktop test exercised review reset, default behaviour, pausing, disarming, duplicate rejection and stale requests. Its timed run stopped exactly 96,000 programme samples after the 400 ms dissolve completed. The journal recorded playlist_stop and the recording closed cleanly.
- Two local RTMP receivers and a recording captured a 1.923-second final excerpt. The 25 fps run finished while detached, with 165 frames in each file. At 30 fps the desktop reconnected before the end and each file contained 197 frames. The frame counts ended exactly at the calculated programme boundaries.
- The first development build cut off 16.3 and 37.7 ms of the test tone at 25 and 30 fps respectively. Draining the final AAC units fixed the shortfall. Every decoded output covered the programme through the final AAC packet. The largest difference between the last above-threshold sample and the expected tone end was 315 samples (6.56 ms at 48 kHz). In a separate recording-only mix the two loopback receivers had a maximum absolute PCM value of 0 while the recording retained the tone.
- 607 default Rust tests passed, with 195 ignored. Another 8 desktop tests ran explicitly. Four Node tests, the two-pass playlist decoder check and strict Clippy for Windows and both Apple targets passed. The portable manifest and node executables were verified. The unsigned Windows MSI was built and hashed.
- These were synthetic local checks. Real devices, authorised accounts, long broadcasts, installation, upgrades and native macOS playback remain deferred.

## 2026-12-27 · 0.2.115 Independent media navigation in the preview

[Source 6fe4100](https://github.com/jihuisoftware/orange-streaming/commit/6fe4100f27cfc900532f330c34191fc53ba08112) · [Operator guide and checks](media-seek.md) · [Decoded media, timing and package hashes](evidence/windows-0.2.115-media-seek.json)

- Operators can drag a preview timeline, enter an original file time, step by 40 ms or one second, and jump to the visible start of a shifted SRT cue. The selected draft layer pauses. The playback range and other saved scene data stay unchanged. The desktop uses a local player method, leaving the live command protocol unchanged.
- The decoder reuses its thread and discards stale blocks and failures. Tests cover invalid targets, a restart superseding an unfinished seek, cached image removal, queued audition audio and continued progress on another layer. WAV checks compare every sample after 160 successive seek requests and a final selection, including a partial loop at both frame rates.
- The desktop exercise opened a 32-second synthetic MP4 with playback limited to seconds 1 through 29. It checked the actual green and blue preview pixels at 19.300 and 26.300 seconds, a 40 ms step across the subtitle edge and a paused hold at 28.999 seconds. The two sending connections remained unchanged. The live media position continued on the programme clock.
- The two local receivers and the MP4 recording yielded 276 red frames at 25 fps and 327 at 30 fps across the three files per run. Every decoded frame passed the colour check. The largest measured amplitude at the later section's 1700 Hz marker was 3.62 against a threshold of 120. These checks used synthetic markers on one PC.
- The MP3, M4A and WAV exercises reopened completed previews, issued four rapid requests and verified the last target at 1.617 seconds. All three paused silently, then delivered 19,200 samples before the selected end. Trimmed and whole-file media-end automation, transitions, recording and subtitle checks also passed.
- 599 default Rust tests passed, with 192 ignored. Another 10 media tests and 4 studio tests ran explicitly. Four Node tests, two automation checks and strict Clippy for Windows and both Apple targets passed. The portable manifest and node executables were verified. The unsigned Windows MSI was built and hashed.
- Real devices, authorised accounts, long broadcasts, deployment upgrades and native macOS trials remain deferred.

## 2026-12-27 · 0.2.114 Media in and out points

[Source 59cafdf](https://github.com/jihuisoftware/orange-streaming/commit/59cafdf60e025d205af0ac8166fc49afc9fce036) · [Playback controls and test steps](media-trim.md) · [Receiver, automation and package checks](evidence/windows-0.2.114-media-trim.json)

- Each MP4, WAV, MP3 and M4A layer can use original source timecodes or marks taken from a paused preview. The original file remains in the library and travels in scene and room packages. Applying the edit updates the draft. Preflight, preview, transition posters, restart, repeat and automatic scene changes use the new range. SRT cues keep the source clock.
- A transferred five-second video played from 1.200 to 4.157 seconds. Two loopback receivers and a recording covered 660 decoded frames at 25 fps and 789 at 30 fps in total. All three outputs showed the selected green picture and 700 Hz signal, with zero red marker frames. The out-of-range 1700 Hz marker stayed below the test threshold. The colour and tone guard bands are documented in the evidence.
- Seven rendered subtitle intervals covered pause, resume, loop, held end and restart. The two receiver timelines matched at each rate. Across both receivers and the recording, the largest measured edge differences were 6 ms at 25 fps and 29 ms at 30 fps. An out-of-bounds take and a missing subtitle file left the on-air scene and both connections intact.
- Separate MP3, M4A and WAV checks measured 39,216 samples per excerpt with a silent tail. The sample-by-sample WAV test covered repeated fractional loop seams and non-looping playback at both rates. A silent MP4 and the transition rehearsal checked that reused files with different in points show the corresponding pictures.
- The desktop test selected 158,160 samples from a 231,840-sample WAV and switched on the calculated programme frame after a background handoff, pause and resume. At 25 and 30 fps the recordings matched all 292 and 356 landscape video packets respectively. Decoded audio matched across the two receivers and the recording. The checker also passed the original whole-file scenario.
- 592 default Rust tests passed, with 191 ignored. Another 10 media tests and 3 desktop tests passed explicitly. Four Node tests, both automation checks and strict Clippy for Windows and both Apple targets passed. The Windows portable manifest and node executables were verified. The unsigned MSI was built and hashed.
- These results used synthetic media on one Windows PC. Physical devices and networks, authorised accounts, endurance, installation and native Mac playback remain deferred.

## 2026-12-27 · 0.2.113 Timed subtitles on MP4 layers

[Source e673728](https://github.com/jihuisoftware/orange-streaming/commit/e67372853511b3a7266043d09e8e89f5852383db) · [Operator guide and test steps](media-subtitles.md) · [Sample SRT](../assets/templates/OrangeLive.srt) · [Frame intervals and package hashes](evidence/windows-0.2.113-media-subtitles.json)

- Import a UTF-8 SRT file on an MP4 layer. Review cues by number, align the entire track to a paused preview frame and adjust position, size and visibility separately on each canvas. A different media file detaches the old subtitles. Scene and room packages carry the original SRT, checked by digest and deduplicated.
- A fresh media library received the transferred scene. The source library was removed before the packaged worker ran. The fixture applied an 80 ms delay and used different vertical positions, paused during a cue, resumed, looped, held the final picture, refused a take with a missing file and restarted the clip. The landscape and portrait RTMP connections stayed open. A separate landscape recording covered the same timeline.
- At 25 fps, each of the three files decoded to 222 frames. The seven visible intervals matched across all three files. The largest measured difference from the intended text boundaries was 0 ms. The pause added 840 ms to the clip timeline.
- At 30 fps, each of the three files decoded to 265 frames. The seven visible intervals matched across all three files. The largest measured difference from the intended text boundaries was 19 ms. The pause added 833 ms to the clip timeline.
- Timings come from decoded white text on synthetic coloured footage. The final test uses the clip duration to locate the last cue boundary independently of the status polling interval. A matching interval establishes text visibility and placement. Font legibility and real platform latency still need separate review.
- 586 default Rust tests passed with 187 ignored. Seven additional media, compositing and transition tests passed, plus four Node checks. Strict Clippy passed for Windows and both Apple targets. The portable manifest and node executables were verified locally. An unsigned MSI was built and hashed.
- Physical devices, authorised accounts, long runs, installation and native macOS scene exchange remain deferred.

## 2026-12-27 · 0.2.112 Team presenter controls and explicit rundown restart

[Source 3265943](https://github.com/jihuisoftware/orange-streaming/commit/3265943c865deb6dcfdc0fa6d88e0b7cbf0150c3) · [Operator guide and API](team-programme.md) · [Packaged regression and checksums](evidence/windows-0.2.112-team-programme.json)

- Operators and administrators can pause, continue, skip, retry synthesis or confirm a starting segment. The team console shows the current cycle, segment and playback position. It resolves titles against the frozen booking. A separate room opening is omitted after takeover. The replacement worker starts without a script cursor and waits for an explicit choice.
- In a hosted scene with two independent local RTMP receivers, the cursor held at 1.200 seconds over a 1.150-second pause check. It reached 1.600 seconds after resume. The operator skipped to the next segment and transferred the show after the room had been edited. Both original rundown items remained available.
- The replacement restored the primary picture at programme time 0.880 seconds. The operator then chose the second item. Both independently decoded files were silent for at least one second after the return. Each crossed the audio threshold at 3.465 seconds and the interval from the first to the last above-threshold sample was 6.112 seconds. These are offsets in local files.
- A separate full-screen presenter lost its supervisor during the opening. After lease expiry the new worker waited for selection, with the opening removed. Both decoded files were silent for at least the first second. Sound began at 2.566 seconds in both after the explicit start. The script finished.
- The suite rejected stale cursor, scene and generation values, out-of-range choices, a command under cover, an unauthorized role and another team. Retrying a pre-transfer request did not start new speech. The same isolated database exercise covered dispatch policy, protected transfers, lease expiry, backup, restore and previous billing history. Both 0.2.111 and 0.2.112 use schema 20.
- The Windows portable manifest passed verification and the node ZIP executables matched. The unsigned MSI was built and hashed locally. 579 default Rust tests passed with 186 ignored. Four Node tests and strict Clippy checks for Windows and both Apple targets passed. The packaged integration test used one Windows PC. Physical nodes, actual accounts and devices, long runs, installation and native macOS acceptance remain deferred.

## 2026-12-27 · 0.2.111 Playback after team recovery

[Source c11aa90](https://github.com/jihuisoftware/orange-streaming/commit/c11aa90b7a949d2fa11f725f543a1570ebf961e6) · [Operator guide and API](recovery.md) · [Checks, timings and package hashes](evidence/windows-0.2.111-recovery.json)

- The console and run history now separate video reports from explicit picture confirmations for each destination, generation and receiver type. Targets that never send video stay visible. Changing the generation, connection, receiver, picture selection or scene revision clears a pending confirmation. Ordinary observations stay available.
- In the packaged [transfer exercise](node-transfers.md#local-verification), two independent local RTMP receivers decoded the first green backup picture 1.454 and 1.456 seconds after the request, landscape then portrait. A second transfer simulated an acknowledged target disappearing. The corresponding intervals were 3.832 and 3.836 seconds, including the priority hold. The captured backup audio was silent.
- After stopping the active scene supervisor, the two receivers decoded the protective picture in 9.711 and 9.714 seconds, including lease expiry. From the database recording expiry, the first video reports took 0.721 seconds on both outputs. Scripted confirmations took 1.045 and 1.095 seconds on that database clock. The fixture returned to the primary scene and checked both generations in history.
- A separate [two-team exercise](team-scenes.md#接管计时与隔离检查) used four local receivers. Each output of the unaffected room delivered 938 consecutive video packets at 25 fps over one connection. The replacement presenter stream yielded a decoded landscape frame after 10.758 seconds. All four targets had at most one publisher at a time. Neither replacement target acquired an automatic playback confirmation.
- Two disposable PostgreSQL runs exercised the upgrade from schema 19 to 20, backup and restore, rejection of stale reports and tenant isolation. The Windows portable manifest and node executables were checked. An unsigned MSI and node ZIP were built locally. 573 Rust tests passed with 186 ignored by default. Four Node tests and strict Clippy checks for Windows and both Apple targets passed.
- The receiver probes, supervisors and databases ran on one Windows PC. Remote-player rows were synthetic. These measurements do not establish platform latency or a real operator response time. Physical nodes, devices, authorised accounts, long broadcasts, deployment upgrades and native macOS trials remain deferred.

## 2026-12-27 · 0.2.110 Planned playout node transfers

[Source da24d35](https://github.com/jihuisoftware/orange-streaming/commit/da24d35513746307a6b9d122ab174b83700fb5ff) · [Operator guide and API](node-transfers.md) · [Local transfer and recovery evidence](evidence/windows-0.2.110-node-transfers.json)

- Team administrators can check eligible destinations, select another node and confirm a transfer for one live generation. The original supervisor verifies the receiver and requester before stopping its child. The programme keeps its frozen content, destinations and end time. The transfer reconnects every output and begins scene playout under cover.
- Two live supervisors on the same Windows PC completed a planned move. Both processes stayed running. The service observed sending 1.285 seconds after the request and 0.724 seconds after the original owner released the show. FFmpeg decoded 35 original frames and 59 backup frames in each orientation. The backup audio was silent.
- The next transfer simulated an acknowledging process disappearing. The database rejected an early competing claim. An eligible supervisor reported sending after 3.573 seconds, with 59 silent backup frames decoded in each orientation. The journal retained three metered generations. Stopping the show left zero room or destination claims.
- Tests covered cancellation, an expired request, role revocation between request and release, same-node and draining-node rejection, tenant isolation, generation fences and request retries. The packaged integration run also exercised the four model dispatch decisions, lease expiry, orphan cleanup and damaged-source recovery. Timings describe local service observations, not viewer playback.
- The service migrated a disposable PostgreSQL database from schema 18 to 19 and retained prior billing history. The Windows portable, unsigned MSI and node ZIP were generated locally. The node executables matched the portable files. 571 default Rust tests passed with 186 ignored, plus four Node checks and the separate PostgreSQL integration test. Strict Clippy passed for Windows and both Apple targets.
- Actual physical node isolation, account and device trials, long broadcasts, installation, upgrades on deployment machines and native Mac playback remain deferred.

## 2026-12-27 · 0.2.109 Model preference for team presenter shows

[Source 94aacb0](https://github.com/jihuisoftware/orange-streaming/commit/94aacb0e04ebf1b237ce27b568eb389ff441f8b5) · [Operator guide and API](model-dispatch.md) · [Dispatch and recovery evidence](evidence/windows-0.2.109-model-dispatch.json)

- Operators can opt into a model preference on a single booking. The default remains ordinary scheduling. Inspection and dispatch evaluate each worker separately against the applicable room version. The worker that claims a preferred show must still pass the ordinary lease and capacity checks. The live console can fill the requested tag without sending a question.
- The desktop tests distinguished inspecting a tag from submitting a preference. After the test invalidated the inspection result, an unchanged retry kept its request ID. The service returned the existing show for an identical request and rejected reuse with a different tag. In the preflight fixture, a missing built-in actor version removed an otherwise matching worker from the candidate list.
- Two local supervisors competed for one presenter show with two loopback receivers. The supervisor with the synthetic matching inventory claimed the first generation. Removing its reported tag updated the current status without moving the show or changing the original decision. After the test stopped that supervisor, the service observed the replacement sending 9.971 seconds later. Recovery bypassed the preference.
- An unresponsive matching registration caused the other worker to yield without acquiring the room or output locks. It claimed the show three seconds after the scheduled start. With an expired report, it claimed during the scheduled start second. FFmpeg decoded both orientations for all four decisions. The separate scene recovery test checked the primary and backup packages, two metered generations and a damaged-source fallback.
- The packaged service upgraded a disposable PostgreSQL database from schema 17 to 18 and retained the previous show's billing coverage. The suite checked restore, team isolation, membership revocation, per-worker eligibility and budget accounting. Windows portable, unsigned MSI and node packages were built locally. The node executables matched the portable files.
- 570 default Rust tests passed with 186 ignored. Four Node tests, strict Windows Clippy and static checks for both Apple targets passed. The additional local PostgreSQL integration test ran with packaged workers and synthetic inventories. No real model, public platform, physical node failover, device, long-run, installation or native Mac acceptance is claimed.

## 2026-12-27 · 0.2.108 Team booking checks

[Source 245045d](https://github.com/jihuisoftware/orange-streaming/commit/245045d5e0f774cec7d53a42dc67180906884349) · [Operator and API guide](booking-checks.md) · [Local PostgreSQL and playout evidence](evidence/windows-0.2.108-booking-checks.json)

- Operators can inspect the saved room revision, time window, route conflicts, team concurrency, expected reservation and package layout before scheduling. The check creates no booking, reservation or audit event. The booking transaction still revalidates its inputs. Repeating a successful request returned the original show.
- Two synthetic registrations on one node split the capture grant and the voice. No single process qualified. Moving both capabilities to the same worker yielded one eligible process. Two playout supervisors on this PC registered as distinct logical nodes. Both were eligible until one entered maintenance. Checking that idle route opened no output connection.
- Tests rejected a viewer, a different team and a stale draft. A missing scene chunk was reported. The first estimated reservation matched the actual 135 fen and cancellation released it. An overlapping request reported the room, destination, capacity and budget conflicts together. The adjacent window had no overlap.
- The optional node probe reads only the local tag endpoint and reports configured tags. A mock endpoint exercised list filtering, redirects and the response limit. The database fixture checked five model states. It did not contact a real model service.
- The previous 0.2.107 server seeded schema 16. The 0.2.108 service migrated that disposable database to schema 17. The upgrade retained the previous booking's billing coverage. The suite also checked backup, restore, membership revocation and team isolation.
- The packaged scene run checked both uploaded packages before submitting a two-output booking. After the test stopped the active supervisor, the service reported that the replacement was sending 10.165 seconds later. The fixture decoded the primary and backup feeds, verified two metered generations and exercised damaged-source fallback. In a separate test with no workers left, the service released the room and its two destinations after 10.877 seconds. These times describe local control states. They do not measure platform playback recovery.
- 568 default Rust tests passed with 186 ignored. Four Node tests and strict Clippy checks passed, including static checks of both Apple targets. The Windows portable, unsigned MSI and node packages were generated locally. The node executables matched their portable counterparts.
- Physical cross-machine recovery, user devices, authorized channels, extended endurance, installer upgrades and native Mac acceptance remain deferred.

## 2026-12-27 · 0.2.107 Scene narration on the programme clock

[Source 924aac5](https://github.com/jihuisoftware/orange-streaming/commit/924aac5d9d7d4167c5c9a4fa5e0a88b1c4b6955c) · [Guide and local checks](scene-narration.md) · [Pet Street room](../assets/templates/PetStreet.orange-room) · [Playback evidence](evidence/windows-0.2.107-scene-narration.json)

- During scene playlist review the operator can request a reading of each selected card body. The worker uses the local Mandarin voice or the active presenter's settings. Speech requires separate confirmation for every run. Neither the text permission nor the audio permission transfers to a saved room.
- The desktop fixture imported Pet Street into two clean profiles and ran it with and without speech. For each run it decoded an MP4 and two local RTMP captures. All four readings started when their cards appeared, 1,000 ms after their respective takes. In the spoken run, the MP4 and both received streams each contained 1,281 decoded frames. All three tracks in the visual-only run were silent. Neither run lost events or reconnected.
- The presenter fixture used a two-second hold and three-second card. The next take waited 10.44 seconds for the first sentence, including the initial delay and a pause. The recording continued through the pause. PCM peaks before, during and after the pause were 29,518, 0 and 30,634. Human takeover cancelled the next sentence. Returning control did not replay it.
- Tests covered early cuts, cancellation, stale approvals, superseded preparation, voice offset, a busy presenter and background handoff. 563 default Rust tests passed, with 186 ignored. Six additional playback checks passed with the packaged worker. Four Node tests passed on Windows. Strict Clippy checks passed for Windows and both Apple targets. The portable build, unsigned MSI and node ZIP were generated locally. The node binaries matched their portable counterparts.
- The local demo video in `target/examples/PetStreet-0.2.107.mp4` is a 960 × 540 copy of the 51.24-second spoken recording with the original AAC packets. The application files and demo stay local. All playout checks used local assets and synthetic scenarios. Live accounts, physical capture devices, long runs, upgrades, installation and native Mac playback remain deferred.

## 2026-12-27 · 0.2.106 Operator replies and product announcements

[Source 4ba1839](https://github.com/jihuisoftware/orange-streaming/commit/4ba18392e1a1422b6cad3f0d32db8fdd63640267) · [Operator guide and checks](operator-replies.md) · [Pet Street material](../assets/templates/PetStreet.csv) · [Playback evidence](evidence/windows-0.2.106-operator-replies.json)

- The studio supports a selected question without a language model. The operator writes a reply or chooses a reviewed room entry. The original question stays on the desk. Only the approved text goes to the voice worker. The review clock, approval, withdrawal, interruption and replay controls apply to both drafting methods.
- By default each chat admits three ordinary messages per account in ten seconds. The operator can disable the limit for an individual chat. A 100-message burst from one account left the first three and another viewer's question in the queue. Tests checked replays, separate rooms, ballots and withdrawal during throttling. The archive identifies the method and reads previous selections after a schema upgrade.
- The Pet Street CSV imports six drafts. The recording-only fixture approved one demo product. Selecting its script was silent. The operator started a 244,320-sample announcement with the built-in 2D presenter. The decoded recording had 193 frames and a speech peak of 24,414.
- With simulated YouTube and Twitch input, one selection was withdrawn, one discarded and one approved. The third response ran for 212,640 samples at 48 kHz. The local MP4 and both loopback feeds each decoded 172 frames, with zero peak before approval and a speech peak of 14,330. No conversation turns were added. The archive had exactly one completed, approved replay candidate.
- A separate test disabled the originating output while the presenter spoke. The worker stopped the response without a withdrawal from the desk. The other receiver stayed connected. Its last half second and the recording's last half second were silent. Stale commands were refused.
- 557 default Rust tests passed with 184 ignored. The packaged worker passed three opt-in speech tests and eight filtered poll checks. Four Node tests and strict Clippy checks passed on Windows with static checks for both Mac targets. The portable build, unsigned MSI and node ZIP were generated locally and the worker binaries matched across packages.
- The sandboxed voice run failed. Local Windows speech synthesis passed outside the sandbox with temporary profiles. These checks used no real channel, microphone or model service. Real devices, accounts, endurance, installation, upgrades and native Mac checks remain deferred.

## 2026-12-27 · 0.2.105 Audience polls and winning scene previews

[Source 5651c48](https://github.com/jihuisoftware/orange-streaming/commit/5651c4848c703217cea09dd0232c039353f20e15) · [Guide](audience-polls.md) · [Pet Street rehearsal](evidence/windows-0.2.105-poll-rehearsal.png) · [Regression evidence](evidence/windows-0.2.105-audience-polls.json)

- Operators can review a timed question, count exact numeric responses across selected YouTube and Twitch chats and approve the result separately. The desktop counts one active vote per account per chat, respects deletions and bans and keeps ordinary questions in the moderation queue. Worker and history receive no individual ballots. An interrupted selected feed cancels its round.
- The recording-only fixture imported the four-scene Pet Street room and used 14 desktop controls to open the simulated poll, cast three votes, close it early and preview the dog shot. The preview switched to scene 2 while the programme stayed on scene 1. A separate operator take changed the programme to scene 2. The approved graphic showed the simulated result of 1 / 2 / 0 / 0. No chat or network destination was configured.
- A second session used two synthetic chat feeds with two independent RTMP listeners. Votes changed from 1 / 4 / 1 / 1 to 1 / 3 / 1 / 0 after moderation. A delayed in-window vote counted during the five-second wait. A post-cutoff vote did not. The confirmed total was 1 / 3 / 2 / 0. The worker rejected a simulated poll on an active stream. Session export checks found no question, options, viewer IDs or test stream key.
- FFmpeg decoded 473 frames in each of the three files. Pixel checks found the lower prompt, a blank interval and the upper result in the MP4 and both received streams. The two receivers kept their original connections. No history events were lost.
- 552 default Rust tests passed with 181 ignored. The additional filtered runs included 8 poll checks and 10 existing manual, moderated, rotation and linked-scene checks, including the opt-in playback fixtures. Four Node tests and strict Clippy checks for Windows and both Apple targets passed. Windows portable, unsigned MSI and node ZIP builds were generated locally. The three node binaries matched the portable files.
- Live provider timing and moderation, physical devices, endurance, installation, upgrades and native macOS playback still need separate acceptance.

## 2026-12-27 · 0.2.104 Scene cards and the Pet Street room

[Source f6d0e2f](https://github.com/jihuisoftware/orange-streaming/commit/f6d0e2fcc1dbc7cfa9dfe1c99330620b5566bc50) · [Operator guide and local tests](scene-cards.md) · [Pet Street room](../assets/templates/PetStreet.orange-room) · [Regression evidence](evidence/windows-0.2.104-scene-cards.json)

- A playlist item can display a saved card after a completed transition. The operator reviews all referenced text and approves display on every output. Pausing freezes the delay or display time. A manual card or independent rotation takes priority. Early cuts retire the old card. Background handoff keeps the approved scenes and drops their cards.
- The new room has four shots with independent landscape and portrait crops from one illustration. Each uses a different saved card. An isolated import and export reproduced the entire file byte for byte. Tests rejected missing and edited cards, refused stale approval and checked that sharing a linked playlist requires explicit permission to include the saved deck. The example contains scripted questions only.
- The desktop fixture ran the imported room through the portable Windows worker at 25 fps. The four completed takes occurred at 0, 11800, 25600, 39400 ms relative to the first take. Each card started 1,000 ms later. All 12 history events matched their expected times exactly. The last card expired at 48.4 seconds with recording still active. A delayed command targeting an earlier scene was refused.
- FFmpeg decoded 1272 local MP4 frames, 1272 landscape frames and 1272 portrait frames from the recording and two loopback listeners. Pixel samples checked all four appearances before, during and after display on every output. There were no reconnects or lost history events. Separate regressions covered moderated cards, rotation gaps, pause, early advance and cover.
- 544 regular Rust tests passed with 179 ignored by default. The additional local runs covered the shipped room and 9 card tests including loopback cases. Four Node tests and strict Clippy checks for Windows and both Apple targets passed. The Windows portable build, unsigned MSI and node ZIP were generated locally. The three node executables matched their portable counterparts.
- Real accounts, hardware, endurance, installation, upgrades and native Mac checks remain deferred. The synthetic run measures local behaviour only.

## 2026-12-27 · 0.2.103 Reusable card decks and timed rotation

[Source c23ea41](https://github.com/jihuisoftware/orange-streaming/commit/c23ea41d790373e7b95daac7a2cf6a790419c493) · [Guide and local tests](card-decks.md) · [Pet Street sample](../assets/templates/PetStreet.orange-cards) · [Regression evidence](evidence/windows-0.2.103-card-decks.json)

- Operators can prepare up to 12 cards per independent room. Edit text, copy approved product or knowledge fields, reorder cards, set their display times, preview both orientations and save or export the list. Live viewer questions stay in the moderation workflow. Loading a deck never starts output.
- During a local scene show, confirm a single item or review each card before starting a rotation. The media worker renders both orientations from the approved snapshot. A gap separates cards and rounds. Pause, resume and early advance address the current step. Later draft edits cannot alter the frozen sequence. Completion removes the overlay and leaves the show running.
- A four-card Pet Street example is included. It runs for 93 seconds across two rounds. Tests checked the sample, room isolation, unsaved edit protection, atomic storage, recovery from a two-room backup and explicit opt-in during handoff. The new room format accepts a deck alone or alongside a scene playlist. Excluding both optional attachments retained the original package bytes.
- A separate 30 fps synthetic run used two three-second cards and one-second gaps. The first two rounds took exactly 15 seconds. Independent decoding verified 148 lower-card frames, 148 upper-card frames and 99 blank frames per file across the MP4 and both local RTMP listeners. A second continuous run paused without pausing recording, resumed, advanced early and stopped on emergency cover. The previous 25 fps manual and moderated card regression also passed.
- 538 regular Rust tests passed with 177 ignored by default. Four Node tests and strict Clippy checks for Windows and both Mac targets passed. Windows portable, MSI and node packages were built. Real devices, channel accounts, long-duration runs, installation and native Mac acceptance remain deferred.

## 2026-12-27 · 0.2.102 Live cards for announcements and moderated questions

[Source 426baf4](https://github.com/jihuisoftware/orange-streaming/commit/426baf4c6dcc623ebd9e43a88ae72f04284187af) · [Workflow and reproduction](live-cards.md) · [Local regression evidence](evidence/windows-0.2.102-live-cards.json)

- A local scene programme can display an announcement, a product or knowledge note, or a selected viewer question without a model, avatar or microphone. Operators can edit the text and preview both canvas layouts before approving. The card appears over the shared programme, including recordings and newly enabled destinations. The original room workflow and external relay remain available.
- A manual card can stay up until removal or run for 3 to 120 seconds. A question can run for 3 to 30 seconds and requires an active connection and fresh controller observations. A deletion in a different chat with the same provider ID does not withdraw it. Standby and background handoff clear cards. The history stores action, revision, timing and optional origin metadata. The approved pixels remain in recorded video.
- Local Windows tests used synthetic chat events and two loopback receivers. Four card displays and four removals were logged without lost observations or reconnects. The recording, landscape stream and portrait stream each decoded to 405 frames. The checks located the text and accent regions for all four cards and confirmed that a lapse in controller updates, moderator withdrawal and emergency cover removed the relevant cards. The staged publishing and recording restart checks also passed.
- The regular workspace suite passed 527 tests with 176 ignored by default. Four Node tests and strict static checks for Windows and both Mac targets passed. The Windows portable package, MSI and node bundle were built locally. Real account, physical device, installation, long-duration and Mac runtime acceptance remain deferred.

## 2026-12-27 · 0.2.101 Transition rehearsal and eleven new effects

[Source 5601e51](https://github.com/jihuisoftware/orange-streaming/commit/5601e51cb007bca0867f23b1f1a87ff3f47d39cd) · [Guide](transition-rehearsal.md) · [Sample playlist](../assets/templates/TransitionTour.orange-playlist) · [Local regression results](evidence/windows-0.2.101-transitions.json)

- The independent studio previews a transition on both saved canvas layouts. Play, loop or scrub by frame, then apply the effect to manual takes or one playlist step. Previewing never switches the programme. F9 is suppressed while the preview window is open. Camera, window, display and avatar layers use placeholders. Video layers can show a verified local MP4 poster. No audio plays in this window.
- Added white fade, two vertical wipes, four directional pushes, two split reveals and two iris effects. All 16 choices use the existing transition settings. A playlist with any new effect requires version 0.2.101. Export without the playlist to keep the earlier room format.
- The sample tour loads in a fresh room with the two default scenes. A headless UI test stepped through the preview, applied an effect to manual takes and then to a specific playlist entry, and checked that the saved playlist and editor were unchanged until explicitly saved. The room handoff fixture preserved every effect and produced the original legacy package bytes when the playlist was excluded.
- Two synthetic local runs exercised all 15 timed effects at 720p25. Independent decoding covered 1,536 frames from two recordings and four loopback streams. The checks compared 56,002 positions across both axes. Peak color channel error was 4. The shared tone stayed within 1% of the reference amplitude across 135 measurements. Separate tests covered 30 fps, odd frame counts, both push directions on each axis and a generated MP4.
- The workspace passed 519 regular Rust tests with 175 ignored by default. Four Node tests, formatting and strict Clippy checks for Windows and both Mac targets passed. Windows portable, MSI and node packages were built. Real-device, account, long-duration and installation acceptance remain deferred. No result here certifies Mac runtime performance.

## 2026-12-27 · 0.2.100 Reviewing an approved answer after a show

[Source b62c584](https://github.com/jihuisoftware/orange-streaming/commit/b62c584c5d7fb661fd0b487de04db534d4cfed2e) · [Workflow and reproduction](answer-replay.md) · [Chat and replay evidence](evidence/windows-0.2.100-replay.json) · [Windows regression](evidence/windows-0.2.100.json) · [MSI lifecycle](evidence/windows-0.2.100-install.json)

- Operators can review a specific answer after a session ends. The archive records the programme sample range, shows 200 selections per page, and summarizes the full show. Corrections preserve the previous entry. A receiver change clears the pending assessment, timecode and attachment. Local recording checks do not affect live player status.
- Three Windows tests used a local model, Mandarin speech synthesis, mock YouTube and Twitch chat services and local RTMP listeners. In the two-chat case the operator fixture rejected one draft, cancelled another and approved an edited answer. The wrong destination was refused. Retrying the same request produced one controlled observation and zero platform reviews. No real channel or human listening test was involved.
- The independent decoder matched 648 landscape video packets to the recording, counted 648 portrait frames and matched 1,213 AAC packets on each receiver. The three audio tracks decoded to identical samples. Speech first exceeded the test threshold 71.42 ms after the scheduled cue. This measures a local test signal and includes leading silence.
- A synthetic profile went from 0.2.100 to 0.2.99 and back through backup and restore. SQLite integrity checks and row comparisons passed for eight tables, including seven selections, three programme ranges, one replay observation and two live viewer checks.
- The regular workspace run passed 507 tests with 173 ignored. Two Node tests, formatting and strict Clippy checks passed on the Windows host, including checks for both Mac compilation targets. Additional tests covered 16 local destinations, staged publication, independent recording, external relay, 10 shared audio runs and restored playlists at 25 and 30 fps.
- The portable package, MSI and node bundle were built locally. The unsigned per-user installer test upgraded from 0.2.99, reinstalled, rolled back and upgraded again. Upgrade and uninstall were blocked during recording. Both recordings continued to grow and decoded afterward. All five installed trials recorded nine pairs of markers each, with zero measured absolute P95 offset. The test installation was removed.
- [Native CI for this version](https://github.com/jihuisoftware/orange-streaming/actions/runs/51982674834) was queued at the time of this entry. Physical devices, real accounts and an operator review of an actual platform replay remain unverified. The four-hour dual-platform and 24-hour physical-node trials, clean-machine installation, release signing and Mac hardware acceptance remain open.

## 2026-12-27 · 0.2.99 双路音画连续发送与中断复盘

[代码 852d395](https://github.com/jihuisoftware/orange-streaming/commit/852d395d3a63a67b3cf6ef306ae688e08f9cff00) · [工作台说明](studio-output.md#试播复盘) · [故障复验](endurance.md#模拟只有声音或只有画面) · [分轨发送与恢复](evidence/windows-0.2.99-tracks.json) · [Windows 回归及备份往返](evidence/windows-0.2.99.json)

- 直播中控和独立工作台显示本次连接的音画连续发送时长，多路同时播出时可查看各组目标的共同持续时间。发送端按本机单调时钟分别记录完成写入的音频包和视频包。配置包、结束指令与界面刷新都不延长时段。任一轨相邻两包相隔超过 3 秒或换连接就分段。复盘保留原字节进度，4 小时提示改用两路共四轨的连续交集。没有分轨记录的旧场次不推算音画时长。
- 外部 RTMP 转推分别录 MP4 和 FLV，先中断画面约 4 秒，再中断声音约 4 秒，期间重复发送音频配置。两路都未重连。按字节上报看，两轮分别连续发送 6.141 秒和 6.183 秒。按音画交集看，两轮都分为 2 段，累计 2.908 秒，最长 1.970 秒。独立接收器分别得到 225 帧视频、422 包音频和 175 帧视频、140 包音频，复核了包数、内容和时间戳。
- 同一连接暂停送入媒体后，3.144 秒时无法登记新的观看结果。恢复后保留原连接，音画时长分成两段。另测单路对端两次无响应，从恢复传输到首帧可解码分别为 1.044 秒、1.162 秒，故障路分成三次连接，健康路的 546 帧保持连续。16 路横竖屏回环也完成解码，120 对目标在直播时和结束后均有音画时长。
- 双路 720p25 合成节目计划测试 130 秒，四轨共同连续发送 140.000 秒，两个接收器各解码 3,502 帧、6,564 包音频，每路 139 对标记绝对偏差 P95 为 0 ms。各路无重试、漏帧或队列丢包。两路在停止请求后各有 1 条解复用 I/O 提示。离线复算检查拒绝了缺失轨道、包数错误、段内间隔超限、交集时长错误和连接编号错误五种样本。本次没有运行真实平台 4 小时试播。
- 0.2.99 的隔离测试资料备份在 0.2.98 还原并重新备份，再回到 0.2.99 还原。三处 SQLite 完整性检查通过，7 场测试的 50 条分轨时段、25 条发送连接、25 条字节进度时段、1 条受控观看记录和 22 条目标记录逐行一致。另用两间恢复的房间分别在 25 和 30 fps 下轮播，核对 6 份录像与收流。
- 工作区常规测试 502 项通过，173 项默认跳过。另有 2 项 Node 测试通过，Windows 和两种 Mac 编译目标严格静态检查通过。已生成免安装版、节点包和 MSI。MSI 提取版两种画幅分别解码 251 和 302 帧。先录后推、独立停录重启、外部转推、私有 RTMPS、三种角色接管及 10 轮共享音频回归通过。
- [本版原生验证](https://github.com/jihuisoftware/orange-streaming/actions/runs/51979171748)已进入队列。真实设备和授权账号、双平台试播与评论、双物理节点 24 小时耐久、正式签名及干净机器安装、Mac 实机验收仍待完成。

## 2026-12-27 · 0.2.98 房间轮播保存与移交

[代码 7269ce0](https://github.com/jihuisoftware/orange-streaming/commit/7269ce0e284838e220d6958746675f9a50aac4b4) · [轮播操作](studio-output.md#场景轮播) · [房间移交复验](scene-studio.md#轮播随房间移交复验) · [房间与逐帧记录](evidence/windows-0.2.98-handoff.json) · [Windows 回归](evidence/windows-0.2.98.json) · [安装与回退](evidence/windows-0.2.98-install.json)

- 独立工作台能按房间保存、还原编辑和清除轮播。切换或关闭房间前会提醒未保存的修改。播出时保存新列表不会改变正在执行的轮播。场景内容有变化时需要重新核对。备份会保留待复查的列表，房间包只可带入已保存且与场景匹配的列表。取消勾选轮播即可给旧版导出原格式。
- 在 Windows 三个独立目录往返两种格式。带轮播的房间在中间目录将两轮改为三轮，顺序从 1、2、1、4 改为 2、4、2、1。返回时核对场景、裁剪、素材与轮播，没有绑定采集设备或启动输出。另在确认本地音色后录得 89 帧视频。此轮只在 Windows 上执行。
- 将两个测试房间移交后备份，移除原资料再恢复。含默认房间共 3 间、10 个场景、1 份共用媒体、2 份轮播共 8 项。0.2.98 可核对 0.2.97 生成的备份，旧版备份不包含轮播。0.2.97 校验含轮播的新版备份时返回失败。需要回退时请保留升级前的备份。
- 恢复房间和直接编排各测 25、30 fps，人工确认后每场切入 8 次，接回工作台时都已完成第 5 次，录像与连接保持不变。400 ms 淡化分别占 10、12 帧。12 份录像及横竖屏本机收流共独立解码 5,337 帧，核对切换帧、横屏视频包和音频采样。另测运行中保存、暂停、提前切入、取消、加载失败及 32 项列表。
- 本机使用未签名 MSI 和隔离的测试资料，完成 0.2.97 安装、升级、重装、回退和再次升级。测试程序预置的三项两轮列表在升级后可备份还原，回退再升级后仍保留。录制中升级和卸载均被拦截，两段录像继续增长且可解码。五次试录各有 9 对音画标记，绝对偏差 P95 均为 0 ms。已卸载测试安装。
- 工作区常规测试 498 项通过、173 项默认跳过，另有 2 项 Node 测试通过。Windows 和两种 Mac 编译目标通过严格静态检查。免安装版、MSI 和节点包已生成。复验了 10 轮共享音频、16 路本机收流、先录后推、外部转推、定时下播、私有 RTMPS 及三种角色接管。
- [本版原生验证](https://github.com/jihuisoftware/orange-streaming/actions/runs/51975158248)已提交，结果待核对。真实设备、授权平台、双平台 4 小时试播、双物理节点 24 小时耐久、签名和干净机器实装及 Mac 实机验收仍待完成。

## 2026-12-26 · 0.2.97 多场景轮播与片尾衔接

[代码 6ebdd23](https://github.com/jihuisoftware/orange-streaming/commit/6ebdd23dc26f80dd9b356f96a678dce43e7ee8bd) · [操作与复验](studio-output.md#场景轮播) · [轮播逐帧记录](evidence/windows-0.2.97-playlist.json) · [Windows 回归](evidence/windows-0.2.97.json) · [团队接管与计量](evidence/windows-0.2.97-team.json)

- 独立工作台可编辑最多 32 项的场景轮播，选择 1 至 999 轮或持续循环。每项分别选择切入方式和停留时间，或按非循环媒体片尾切换。确认后按冻结的场景和设备绑定播出。后台只准备下一项，等待期间保留当前场景。进入备用、加载失败、来源失效或手动停止时不再切入后续项。最后一轮切入末项后直播继续，整场结束仍由操作员或定时结束控制。
- 轮播设置文件只保存顺序、轮数、转场、等待条件、场景编号和内容摘要。复验了文件不覆盖、场景不匹配时保留原列表、载入后重新核对设备，以及控制端确认后设备或场次变化时拒绝提交。32 项测试命令共 123,696 字节，预留目标未收到连接。暂停轮播使之前的启用推流确认失效。内置 2D 主持人从等待到出场后，本场定时结束，后续项未执行。
- 单元测试发现预载完成时遗漏了列表指定的转场，现已在载入待切场景后应用对应参数。另修复相邻两项引用同一段非循环素材，前一项刚输出最后一块采样时下一项沿用已耗尽解码器的问题。跨场景仍在播放的共用素材继续沿用原有规则。
- Windows 默认编码与 Intel Quick Sync 各测 25 和 30 fps。每轮测试用四个场景播放两轮，接回工作台时都已完成第 5 次切场，最终各完成 8 次。相邻两项分别从头播放同一段 2.43 秒的合成测试音。两种帧率每段各占 61、73 帧，400 ms 交叉淡化分别占 10、12 帧。12 份横屏、竖屏与 MP4 文件独立解码共 5,310 帧，逐帧核对颜色和时间戳，横屏视频和本地录像逐包匹配，各组音频解码采样一致，预期静音区间峰值均为 0。
- 专用 Windows 色块窗口在轮播准备后隐藏，切入时保留原画面。窗口恢复后没有自动重启。重新确认并改变窗口颜色，在第 182 帧出现新颜色（首帧编号为 0），206 帧录像未发现旧画面。只采集受控测试窗口。
- 临时 PostgreSQL 双团队回归从 0.2.96 服务切换到 0.2.97，检查撤权、跨团队隔离、场景和角色版本、节点退出及账单。单机四路回环中从终止主管进程到首个可解码备用帧为 12.67 秒，每路并发发送者峰值均为 1，健康房间两路分别接收 954 和 1,005 个连续视频包。另一轮受保护窗口测试中，未授权备用节点只发送备用画面。用量核对覆盖 5 个测试排期，含 1 个计量不完整样本，按测试费率合计 80 分。
- Windows 常规回归 492 项通过、172 项默认跳过。另测单次自动切场、定时下播、先录后推、外部转推、16 路回环、私有 RTMPS、三类角色接管和 10 轮共享音频。Windows 和两种 Mac 编译目标的严格静态检查通过。免安装版、节点包和 MSI 已生成。MSI 提取版试录横屏 720p25 和竖屏 1080p30，分别独立解码 252 和 302 帧，各有 9 对音画标记，绝对偏差 P95 均为 0 ms。
- [本版原生验证](https://github.com/jihuisoftware/orange-streaming/actions/runs/51970677680)已提交，结果待核对。正式签名和干净实装、真机摄像头与音频设备、真实平台评论及双平台 4 小时试播、双物理节点 24 小时耐久及 Mac 实机验收仍待完成。

## 2026-12-26 · 0.2.96 按倒计时或媒体片尾自动切场

[代码 6ec4120](https://github.com/jihuisoftware/orange-streaming/commit/6ec4120c3356ddaf873f4e39fdf5f0c058fcb034) · [使用与复验](studio-output.md#安排下一次自动切场) · [逐帧数据](evidence/windows-0.2.96-automatic.json) · [Windows 回归](evidence/windows-0.2.96.json) · [团队接管与计量](evidence/windows-0.2.96-team.json)

- 独立工作台每次可安排下一次切场。预载后选择倒计时或当前节目中的非循环媒体图层。确认后按冻结的画面、设备绑定和转场执行，新的预览编辑不会改变这次安排。确认时即接入待切画面的采集设备，切入前复检。支持手动提前、取消和后台执行。转入备用后取消等待中的安排，恢复后不补切。新增的切场状态也参与先录后推的确认核对。
- Windows 系统默认编码与 Intel Quick Sync 分别测试 25 和 30 fps。每轮先在后台等待 3 秒，再从红色画面交叉淡化至带合成测试音的蓝色画面，转场分别占 10 和 12 帧。接回工作台后暂停媒体，在界面确认片尾切至绿色。暂停期间没有误切。恢复后以实际素材位置和 231,840 个音频采样推算片尾，四轮的触发帧都与独立解码一致。
- 四轮共 12 份横屏、竖屏及本地录像，合计解码 4,533 帧，逐帧核对颜色和时间戳。每轮横屏与录像的视频负载一致，三份文件的音频包及解码后采样逐个匹配。发送连接未更换。另测 2D 形象在等待期间不出场、手动提前、备用取消、旧指令拒绝、预载手动切入和到期释放。
- Windows 图形采集只使用测试程序自己的色块窗口。第一次安排后隐藏窗口，目标失效，原节目保持不变。窗口恢复后重新安排并改变颜色，在第 132 帧切入新颜色（首帧编号为 0）。158 帧录像中没有出现旧窗口画面。仍需实机摄像头和显示器拔插验收。
- 在隔离的 PostgreSQL 测试库中从 0.2.95 服务切换到 0.2.96，沿用数据库版本 16。核对跨团队隔离、成员撤权、节目版本冻结、受保护窗口和执行进程退出。失去窗口授权的备用节点只发送备用画面。另一次双团队四路回环中，从终止主管进程到首个可解码备用帧为 12.86 秒。四路并发发送者峰值各为 1。健康房间两路各接收 955 和 1,005 个连续视频包。复算用量导出覆盖 5 个排期，含 1 个计量不完整样本，测试费率合计 79 分。均为单机测试。
- 工作区常规测试 485 项通过、168 项默认跳过。Windows 和两个 Mac 编译目标的严格静态检查通过。另测 16 路收流、先录后推、倒计时下播、外部转推、私有 RTMPS、三种角色的固定中文播报与真人接管及 10 轮共享音频。Windows 免安装版、MSI 和节点包已生成。MSI 提取版横屏 720p25 和竖屏 1080p30 各有 9 对音画标记，独立解码的绝对偏差 P95 均为 0 ms。
- [Hosted native checks](https://github.com/jihuisoftware/orange-streaming/actions/runs/51964604046) finished with [one failure](evidence/native-0.2.96.json). Windows and Apple silicon passed the synthetic 720p25 check at 25.03 and 24.14 fps. Windows reopened both Mac edits of the four-scene fixture with matching file digests.
- [The Intel Mac trial](https://github.com/jihuisoftware/orange-streaming/actions/runs/51964604046/job/160708315260) averaged 23.22 fps, below the 23.75 fps threshold. Twenty-four of 240 measured frames exceeded the 40 ms budget. Peak total frame work reached 248.151 ms. All nine audio and video pairs were present with 0 ms absolute P95 offset. The publish stage averaged 22.537 ms per frame. The totals do not identify the cause of the slowest frame. This run remains a failure.
- The [trial reporter](../tools/test-support/native-trial-report.mjs) now displays failed conditions, the slowest sample, frame budget counts and mean stage times without logging raw report fields. Four Node regression tests passed, including a fixture using these Intel timings. A subsequent check of the Windows 0.2.100 binary reported 25.05 fps and 9 pairs. The original frame rate requirement is unchanged.

## 2026-12-26 · 0.2.95 本场定时结束

[代码 69b8b46](https://github.com/jihuisoftware/orange-streaming/commit/69b8b46e9c4aba9258a7df35b25483730010ea80) · [使用与复验](studio-output.md#本场定时结束) · [倒计时与录像](evidence/windows-0.2.95-timer.json) · [Windows 回归](evidence/windows-0.2.95.json) · [正式验收对照表](release-status.md#按正式发布条件核对)

- 独立工作台与原有 Windows 直播间都可设置本场倒计时，默认关闭。可在检查前设置，也可在运行中确认开启、重设或取消。媒体进程按单调时钟计时，关闭工作台并转入后台后仍执行。修改只对原场次和当前版本生效。到时停止全部输出，封好录像，并在场次与脱敏诊断中记录定时事件和结束原因。
- 双路场景开播时设置 60 秒，随后从界面取消，再改为 6 秒。重复提交、旧版本取消及无效时长均被拒绝。工作台转入后台后不再发送结束指令。场次记录显示重新计时 6,006 ms 后触发，发出设置请求至观察到场次完成共 6,076 ms。横屏、竖屏和本地录像各 206 帧和 384 个 AAC 包，横屏视频及两路音频均与本地录像逐包匹配。
- 外部接流在等待上游时继续计时。重新计时、转入后台并接回，剩余时间从 6,000 降至 4,978 ms，最终在 6,005 ms 触发。转推录像的 197 个视频包和 367 个音频包与上游逐包匹配。另测上游始终未连接，3,007 ms 触发，未生成空录像。
- 暂停录像时仍有 4,120 ms 剩余，倒计时在 6,002 ms 触发，录像长 1,840 ms，预留目标未收到任何连接。另一场在运行中开启 3 秒倒计时，取消后仍能超过原截止时间继续录制，最后手动结束。原房间另验备用、接回后取消、跨场次拒绝与手动结束。合计用 FFmpeg 独立解码 7 份文件。上述短测未覆盖系统睡眠或存储设备长时间失去响应。
- Windows 工作区常规测试 479 项通过、165 项默认跳过。另测 16 路本机接收端，共解码 2,985 帧，先录后推核对 5 份文件。私有 RTMPS、外部节目重连、手动重试和 10 轮共享音频均通过。2D、GLB、VRM 分别完成固定台词、接管和打断，三份录像中各 6 个预期静音区间峰值均为 0。
- Windows 和两种 Mac 目标的静态检查通过。Windows 免安装版、MSI 和节点包已在本机生成。核对 11 个安装包文件和节点包中 3 个程序。MSI 提取版合成试录横屏 720p25 与竖屏 1080p30，分别解码 251 和 301 帧，各 9 对音画标记的绝对偏差 P95 均为 0 ms。
- [双团队复验](evidence/windows-0.2.95-team.json)在同一台 Windows 电脑上运行临时 PostgreSQL、两个逻辑节点和四路回环接收端。共同观测 600.004 秒，每房 10 轮，轮流操作与同时操作各 5 轮。四路解码总数与计量均为 60,006 帧。每路连接和并发峰值均为 1，跳帧、滞后包和重试均为 0。队列峰值 2 包，两房最大视频发送间隔为 170 和 205 ms。各路在请求停止后均有 1 条解复用 I/O 提示。按测试费率各房复算为 1,370 分。未取得独立显存读数。
- 两个房间从提交问题到生成待审稿的 P95 分别为 8.571 和 7.742 秒，从请求打断到接收端观察到连续 400 ms 静音的 P95 分别为 993 和 1,109 ms。这两组数据包含团队控制和传输等待。真人提问到首音、角色本机停声按独立指标验收。
- [本版托管验证](https://github.com/jihuisoftware/orange-streaming/actions/runs/51958718171)第 1 次运行的 [Windows 结果](evidence/windows-0.2.95-hosted.json)已核对。合成试录平均 25.07 fps，9 对音画标记绝对偏差 P95 为 0 ms。暂停、等待外部输入、取消定时及安装回退均通过。[Apple 芯片任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51958718171/job/160689563701)未分配到托管机，取消时执行了 0 个步骤。首次运行的 [Intel Mac 与 Windows 回读](evidence/intel-0.2.95-hosted.json)通过。macOS 15.8.3 合成试录平均 24.95 fps，9 对标记绝对偏差 P95 为 0 ms。临时卷写满后两路输出没有重试。Windows 成功回读 Intel Mac 修改的四场景房间。Apple 芯片产物缺失，依赖该产物的回读失败。已针对未启动的 Apple 芯片任务申请第 2 次运行，结果待核对。正式签名、干净机器实装、实机权限及拔插、真实平台互动与双平台 4 小时试播、双物理节点 24 小时运行仍待验。

## 2026-12-26 · 0.2.94 多个聊天室同场选答

[代码 69d598a](https://github.com/jihuisoftware/orange-streaming/commit/69d598a6469da39959f6ec8f94c16ac46a15f995) · [操作和复验](studio-output.md#同时管理多个聊天室) · [聊天与播报数据](evidence/windows-0.2.94-chat.json) · [Windows 回归](evidence/windows-0.2.94.json) · [正式验收对照表](release-status.md#按正式发布条件核对)

- 独立工作台可同时读取不同推流目标的 YouTube 和 Twitch 评论。默认合并显示，可按目标、昵称和正文筛选。每路最多保留 80 条，按目标和频道隔离去重与禁言。切换管理目标不影响其他来源。选答绑定原始目标和当前发送连接，共用场内递增编号。评论被删除或来源断开时，即使撤回指令还在排队，界面也会禁用对应草稿的批准按钮。
- 两个本机模拟聊天室复用相同的消息编号和作者编号。四条留言进入待选列表，先丢弃第一路草稿。第一路迟到的删除没有取消第二路回答，第二路撤回自己的消息时停声确认生效。再选第一路的下一条，撤销第二路授权，第一路草稿仍可审核。批准修改稿后，横竖屏和录像都收到中文播报。历史与导出均按来源核对了三条记录，未发现测试用消息标识、昵称、商品文字或授权数据。
- 模型为本机 gemma4:26b，配置 12 个线程。使用内置 2D 角色、中文合成语音和脚本模拟的审核操作。两路本机 RTMP 和 MP4 各解码 550 帧。横屏视频与录像逐包匹配。两路各核对 1,029 个 AAC 包，三份解码音频的 1,053,696 个采样逐个相同。播报前的静音检查峰值为 0，首次超过 32 的采样在节目播报起点后 71.42 ms。这个差值包含语音开头的静音和编解码延迟。
- 初测错误地在停声确认中查找原选答编号。核对媒体进程后，改为同时检查新一轮停声确认、原回答的最终状态和场次导出。另测按下「略过」后原评论消失，再在同一位置松开，下一条留言仍保留。16 路队列测试共放入 1,280 条合成留言，仅一路超出上限时，其他 15 路保留原留言。没有连接 16 个真实聊天室。
- Windows 工作区常规回归 475 项通过，160 项默认跳过。单独运行评论模块含跳过项共 26 项通过，覆盖双源和各自单源的播报与撤回。Windows 及两种 Mac 架构目标严格静态检查通过。16 路本机收流共解码 2,969 帧，先录后推独立复核 5 个文件。另测仅录排练、外部转推、手动重试和 10 轮共享音频。
- 受限环境下，系统中文合成返回 0x800455A0，Windows 未能载入临时 PKCS #12 测试证书。在独立测试目录使用本机系统组件重测，2D、GLB、VRM 各完成固定台词、后台接回、两次主持交接及打断，三份录像各有 6 个预期静音区间，峰值均为 0。私有 RTMPS 测试中，错误证书未建立应用会话，正确证书接收 193 帧和 359 个音频包。
- 免安装版、MSI 和节点包已在本机生成，核对安装包的 11 个文件和节点包中的 3 个程序。提取版试录横屏 720p25 和竖屏 1080p30，独立解码分别为 253 和 303 帧，9 对音画标记的绝对偏差 P95 均为 0 ms。竖屏试录有 2 帧处理超预算，最长 56.176 ms。未在本轮重做实装升级。
- [本版托管任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51954770103)已排队。北京时间 21:40 核对，0.2.93 第二次尝试已在运行，0.2.92 和 0.2.94 仍在等待。真实频道授权、双平台 4 小时试播、真实观众评论和观看回放、真机采集、双物理节点 24 小时长播和签名发行仍待验。

### 0.2.94 跨系统复验

[原生任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51954770103) · [三台托管机与两次回读的记录](evidence/native-0.2.94.json)

- 北京时间 23:56，六项任务全部通过。Windows 从 0.2.62 到 0.2.94 的测试覆盖升级、备份核对、还原、卸载重装、回退和再升级。首次安装开始至最终卸载返回约 92.33 秒，按分步日志时间戳计算。录制中升级和卸载均被拦截，两段分别有 65、59 帧，回退再升级后保留两条录像索引。
- Windows x64、Apple 芯片 Mac、Intel Mac 的合成试录帧率分别为 25.02、24.89、24.91 fps。每台 9 对音画标记的绝对偏差 P95 均为 0 ms。两台 Mac 各有 1、15 帧超出 40 ms，最长分别为 47.562 和 82.793 ms，仍需在发布设备核对性能。
- 三端先录后推的录像分别有 376、398、399 帧。两种 Mac 架构都复验了临时卷写满后的输出隔离。两条从 Windows 导出、Mac 编辑、Windows 回读的路径都经过核对，返回的固定场景和四场景房间文件摘要分别一致。尚未在真实频道验证授权和观看。此时 0.2.95 已开始运行，0.2.96 和 0.2.97 仍在排队。

## 2026-12-26 · 0.2.93 升级前备份核对与实装回退

[代码 4ad39c5](https://github.com/jihuisoftware/orange-streaming/commit/4ad39c5f9974397a983585edbf99d9bec492abe3) · [还原前核对内容](../packaging/windows/studio.md#还原前核对内容) · [安装与录像核对](evidence/windows-0.2.93-install.json) · [Windows 回归](evidence/windows-0.2.93.json) · [正式验收对照表](release-status.md#按正式发布条件核对)

- 资料管理可查看已校验备份中的房间、场景、素材、角色、场次和录像索引数量，显示文件总大小与资料盘剩余空间。切换目录前重新检查，已知空间不足则保留原资料。备份格式仍为第 1 版。录像文件需单独保管，独立工作台的推流目标在直接升级时保留，备份还原后需重新配置。
- 用新版 `--inspect-backup` 核对 0.2.92 备份，读到旧房间和独立房间各 1 个、6 个场景、2 个场次和 2 条录像索引。11 个条目共 882,569 字节。摘要拒绝覆盖已有文件或写入备份目录。另测篡改检测和还原中断后的启动恢复。
- 在一台 Windows 开发机的当前用户下，用隔离测试资料实装未签名 MSI。从 0.2.92 升至 0.2.93，卸载重装、回退、再升级、最终卸载合计 115.64 秒。五次约十秒的合成试录均通过，平均帧率在 24.97 至 25.03 fps 之间，每次 9 对信号的音画绝对偏差 P95 均为 0 ms。卸载后未发现测试安装残留标记。
- 旧版录制期间尝试升级、新版录制期间尝试卸载，两次均被拦截，录像继续增长。两段 MP4 分别解码出 65 和 57 帧、119 和 104 个音频包。再升级后重新核对了原录像文件摘要和场次引用。托管机另用 0.2.62 作为升级起点，本机结果不能替代该项。新版安装测试增加分步耗时、等待提示和超时处理，托管安装步骤限时 15 分钟。
- Windows 常规回归 468 项通过、159 项默认跳过。Windows 与两种 Mac 架构目标静态检查通过。另验 16 路本机收流、10 轮共享音频、外部接流、MP4 与 FLV 异常恢复及逐帧回放。先录后推测试独立解码 5 个文件，本地录像共 398 帧，两次横屏推流间有 36 帧仅保存在本地。MSI 提取的 11 个文件和节点包中的 3 个程序均与免安装版对应文件一致。
- GitHub 在 0.2.90 超时后启动了 0.2.91。同一时间，[0.2.92](https://github.com/jihuisoftware/orange-streaming/actions/runs/51946928553) 和 [0.2.93](https://github.com/jihuisoftware/orange-streaming/actions/runs/51950054487) 的首次排队请求均因存在更高优先级的等待任务而取消，两次都没有启动测试。已重新提交这两版的原生验证，结果待核对。正式签名、干净机器安装、真实设备与账号、双平台 4 小时试播、双物理节点 24 小时长播和 Mac 实机发行验收仍未完成。

### 0.2.93 跨系统复验

[第二次原生验证](https://github.com/jihuisoftware/orange-streaming/actions/runs/51950054487/attempts/2) · [分步安装、双架构测试和 Windows 回读](evidence/native-0.2.93.json)

- 北京时间 22:26，六项托管任务全部通过。Windows 从 0.2.62 实装升级到 0.2.93。首次安装开始至最终卸载返回约 105.82 秒，包含升级、资料核对、还原、卸载重装、回退和再次升级。两次录制中升级或卸载均被拦截，每段各有 65 帧和 119 个音频包，回退再升级后两条录像索引仍在。该时长按托管日志时间戳计算，未计入旧安装包构建。
- Windows、Apple 芯片 Mac 和 Intel Mac 的合成试录平均帧率分别为 25.03、24.98 和 25.04 fps，9 对音画标记的绝对偏差 P95 均为 0 ms。Intel Mac 有 3 帧超出 40 ms，最长 69.048 ms。三端先录后推的录像分别有 377、408 和 405 帧。两个 Mac 架构还分别验证了一次性测试卷写满后的输出隔离。
- 两台 Mac 的编辑结果均已在 Windows 回读。使用固定场景和带角色的四场景旧房间，两端返回的场景文件摘要相同，房间文件摘要也相同。该结果只对应 0.2.93 和测试素材。0.2.94 与 0.2.95 仍待托管复验。

## 2026-12-26 · 0.2.92 外部视频恢复与音视频分轨告警

[代码 de75f2f](https://github.com/jihuisoftware/orange-streaming/commit/de75f2f428275c0af6590a1ff1c9648570914ab0) · [操作与复验](studio-output.md#外部-h264-画面中断和恢复) · [两种容器逐包验证](evidence/windows-0.2.92-avc.json) · [Windows 回归](evidence/windows-0.2.92.json) · [正式验收对照表](release-status.md#按正式发布条件核对)

- 外部输入和 MP4 录制共用 H.264 参数及单元长度检查。接流按实际 IDR 修正 FLV 关键帧标签。配置更换或视频单元长度异常后，跳过无法独立解码的画面，等待新的 IDR。恢复期间禁止通过「先录后推」新增线路，恢复前的确认不能复用。检查仅覆盖封装和帧类型。
- 逐连接分别计时视频和音频的最近发包。编码参数和元数据不刷新计时。只有一种媒体在发送时，另一种停顿超过三秒会提示并写入场次历史。工作台将本机停顿告警置于旧的观看登记之前，实际观看仍需人工核对。
- MP4 与 FLV 各测一轮。每轮生成 350 帧，跳过源第 0 帧再开始发送，反转视频包的关键帧标签，截短 4 个视频包。修正 225 个标签，丢弃 124 包，其中 4 包结构异常。第一个目标和本地录像均从源第 25 帧开始，分别核对 225 帧和 422 个 AAC 包。后加入的接收器从第 175 帧开始，核对 175 帧和 140 个 AAC 包。两路均只连接一次，未重试。FFmpeg 解码并逐包核对负载、时间戳与关键帧标志。
- 初版测试错误要求后加入的接收器也超过 200 个音频包。按其加入时刻和主动停发的四秒计算，实际应有 140 包。复验改为逐路按源文件计算完整应收序列。两轮分别观察到视频约 3.68 秒、音频约 3.52 秒没有发送进度，停发音频时反复送入 AAC 参数，告警未被掩盖。每轮记录三次单轨停顿和三次恢复。
- 另测整条连接停流，停顿 3.101 秒时拒绝新观看登记，恢复后同连接可以登记。145.182 秒双路回环中，健康路收到 3,629 个视频包和 6,802 个音频包，故障路重开监听后 410 ms 观察到数据。全段检测识别出主动加入的 21 次 160 ms 偏差。这些数字不代表真实平台播放器的恢复时间。
- Windows 常规回归 464 项通过、159 项默认跳过。另测默认与硬件编码下的先录后推、16 路回环、B 帧及双声道接流、私有 RTMPS、三类角色固定中文播报、录像恢复、安装包提取和十轮音频共享。Windows 与两种 Mac 目标静态检查通过。真实账号、物理采集、双独立节点长播及本版原生 Mac 验证仍待完成。
- [原生任务队列 a392fca](https://github.com/jihuisoftware/orange-streaming/commit/a392fca37b482d274815f271ca5f20666ae9cd33)使用 GitHub Actions 的[工作流排队设置](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)。已核对 0.2.90 运行期间 0.2.91 和 0.2.92 同时处于等待状态。拉取请求仍只保留最新版本。

### 0.2.92 跨系统复验

[第二次原生任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51946928553/attempts/2) · [三个运行环境和两条回读路径](evidence/native-0.2.92.json)

- 北京时间 23:12，0.2.92 的六项托管验证全部通过。Windows 以 0.2.62 为升级起点，复验使用中拦截、安装升级、隔离还原、回退和再升级。首次排队被取消的记录仍保留。
- Windows x64、Apple 芯片 Mac、Intel Mac 的合成试录平均帧率依次为 25.02、24.47 和 25.04 fps，均有 9 对音画标记，绝对偏差 P95 为 0 ms。Apple 芯片 Mac 有 1 帧处理超过 40 ms，最长 244.184 ms，需在发布硬件复核。三端先录后推的本地录像分别有 382、411 和 391 帧。两台 Mac 均在一次性测试卷上验证了实际写满后的故障隔离。
- 两台 Mac 编辑的测试场景和带角色旧房间返回 Windows 后均可回读，场景和房间的返回文件摘要分别一致。本次核对只覆盖 0.2.92 的托管环境。此时 0.2.94 已开始运行，0.2.95 和 0.2.96 仍在排队。

## 2026-12-26 · 0.2.91 先录像，再按目标启停推流

[代码 c190476](https://github.com/jihuisoftware/orange-streaming/commit/c19047655287dd1c1c2da8961f90e360aa6a8434) · [操作和复验方法](studio-output.md#先录像再启用选定的平台) · [逐路收流核对](evidence/windows-0.2.91-staged.json) · [Windows 回归与团队测量](evidence/windows-0.2.91.json)

- 独立工作台可在本场开始前勾选「先录像，手动开始推流」。媒体进程预留本场配置的全部目标，初始全部停用。中控确认后只启用选定线路，支持中途加入、停止全部与重新开始。要完全隔离推流码，仍可用「仅录不推，保留目标」。
- 控制命令核对场次、线路版本和整组选定目标。新增发送还要核对最近三秒内的节目状态，包括场景、混音、备用、录制状态或上游连接。重复目标、未知目标、过期确认、旧版单路启用命令均未触发发送。停推无需等待上游恢复。场次记录区分人工启用与发送进度。
- 默认 H.264 和 Intel Quick Sync 各测一次先录后推。关闭并接回工作台，依次启用横屏、加入竖屏、停止全部、恢复横屏，录像均为同一场次的一个完整分段。每轮三处本机接收器在相应确认前都没有收到连接。横屏首次发出的关键帧分别来自节目第 4.160 和 3.960 秒，竖屏加入时原横屏连接保持不变。另一路从外部输入第 3 秒的关键帧开始转推。
- 每轮用 FFmpeg 解码五份 MP4。本地录像分别有 394 和 378 帧，两段横屏发送之间各有 36 帧只留在本地。逐包比对横屏、恢复后横屏及外部接收录像的视频与音频负载。竖屏独立编码，核对尺寸、关键帧、时间与音频负载。另测先停录、启用推流、重开录像和单独停推，每轮两段录像均完整，发送端只有一次连接，无重试。
- 单机两逻辑节点、两团队和四个回环接收端共同观测 300.003 秒。每个房间完成五轮切场、打断、中文问答与审核。四路共解码 30,124 帧，队列峰值均为 2 包，单路发布并发峰值为 1。两房按测试费率复算各 687 分。四路各有一条解复用 I/O 提示，均在请求下播后。未使用两台物理主机。
- Windows 常规回归 456 项通过、158 项默认跳过。Windows 与两种 Mac 目标静态检查通过。另测仅录排练、16 路回环、私有 RTMPS、外部节目重连、三种角色的中文台词及交接、逐帧回放和十轮音频共享。安装包提取的 11 个文件与三个节点程序均和免安装版的对应文件一致。本版仍待真实设备、平台账号、双物理节点长播、签名安装和 Mac 实机验收。下方补记托管机验证结果。

### 0.2.91 跨系统复验

[GitHub 原生验证](https://github.com/jihuisoftware/orange-streaming/actions/runs/51942296664) · [按任务核对的试播、安装和回读数据](evidence/native-0.2.91.json)

- 该版六个托管任务均已通过。Windows x64 测试了从 0.2.62 到 0.2.91 的安装、使用中拦截、备份、回退和再升级。0.2.90 的托管安装超时仍单独保留。
- Windows、Apple 芯片 Mac 和 Intel Mac 的合成试录平均帧率分别为 25.08、24.98 和 25.02 fps，各有 9 对音画标记，绝对偏差 P95 均为 0 ms。Intel Mac 有 1 帧处理超过 40 ms，最长 65.732 ms。两种 Mac 架构均使用一次性测试卷验证实际写满时的故障处理。
- 三台托管机都用本机接收端验证先录后推、接回后台、启停目标和拒绝过期确认。三份本地录像分别为 392、399 和 394 帧。两条从 Windows 导出、在 Mac 编辑后回到 Windows 的路径均通过场景和四场景旧房间核对。两台 Mac 返回的场景和房间文件摘要分别一致。此处使用固定测试素材，真实设备、权限和外部频道另验。

## 2026-12-26 · 0.2.90 逐帧对齐动作和声音

[代码 9cc887e](https://github.com/jihuisoftware/orange-streaming/commit/9cc887e7a6ba5ef0cadd8581d46c0193e22d0a60) · [拍手对齐与复验](studio-output.md#用拍手录像对齐画面和声音) · [逐帧、波形与故障数据](evidence/windows-0.2.90-alignment.json) · [Windows 回归](evidence/windows-0.2.90.json)

- 旧房间和独立工作台的 MP4 回放可在静音状态下浏览两秒内的原始显示时间戳、选取动作帧并标记声音起点。支持逐帧移动、起音建议、毫秒微调、回看和更正。最多保留 120 组临时标记，复制的报告不含文件路径、画面或音频。调整画面或音轨延迟仍由操作者决定。
- 首轮 25 fps 解码测试在定位至 10.815 秒时提前读到视频末尾，同位置仍有音频，导致附近一段无法查看。现在普通回放和逐帧工具遇到首次读取即返回末尾时，最多向前回退两次，再按原始时间戳定位。用同一份录像复验，已取到目标区间的 50 帧。另用两份新录像逐次检查标记附近的普通暂停画面及整段帧序列。
- 25 fps 和 30 fps 各测 17 个事件，分别为 6 次同步、6 次声音晚 200 ms、5 次声音早 200 ms。34 个区间内合计比对 1,870 个帧时间戳，重叠区间含重复帧。每组标记偏差与 FFmpeg 独立解码结果最多相差约 0.042 ms。外部 RTMP 重连前后的两段录像均采用含 B 帧的 H.264 和 44.1 kHz 双声道 AAC。非周期方块与短音分别测得 −230 和 +230 ms，与独立解码结果相差约 0.21 ms。上述时差为测试输入，不能用作真实拍手测量精度。
- 默认编码器和 Intel Quick Sync 各用一次 FLV 录制、转存与回放。同一轮转存前后 193 个视频包、359 个音频包的负载一致。用界面按钮完成逐帧移动、查找起音、复制报告及返回暂停状态。另测硬件编码的横竖屏 540p、720p 和 1080p，每种规格分别测试 25 和 30 fps。
- 145.235 秒双路回环复验中，健康路持续接收 3,631 个视频包和 6,806 个音频包。另一路恢复监听后 409 ms 观察到发送状态和文件数据，此数字不代表观众首次解码时间。前两分钟快检的同步绝对偏差 P95 为 0 ms，整段检测在 144 对信号中识别出后段主动加入的 21 次 160 ms 偏差。
- 七项专用测试窗口采集通过，25 和 30 fps 的 400 ms 图层延迟分别核对 10 和 12 帧。另验录制中断修复、媒体切换与循环、双房间隔离及损坏草稿接管、16 路回环、私有 RTMPS、三类角色的固定中文台词与真人接管。默认播放设备只收到静音，监看画面与设备时钟偏差 P95 为 73.79 ms。
- 常规回归 452 项通过、156 项默认跳过。Windows 和两种 Mac 目标静态检查通过。MSI 提取的 11 个文件和节点包内的三个程序与免安装版对应文件一致。本版真实摄像头与麦克风拍手校准、平台账号、双物理节点长播、实装升级、正式签名及原生 Mac 测试仍待验。

### 0.2.90 跨系统复验

[原生任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51937745718) · [Mac 逐帧回放和双向回读](evidence/native-0.2.90.json)

- Apple 芯片和 Intel Mac 各通过五项手动对齐测试。在原生录像回放中，每台均读取 50 帧和 2,000 个波形采样区间，标记的画面和声音位置均为第 144,000 个采样点。两个 Windows 回读任务均通过。两台 Mac 编辑的四场景房间返回后文件摘要相同。
- 两端合成试录帧率分别为 24.15 和 24.90 fps，音画绝对偏差 P95 均为 0 ms。各有 2 和 4 帧处理超过 40 ms，最大值为 375.353 和 83.125 ms。需在发布设备核对。
- [Windows x64 任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51937745718/job/160594191397)于北京时间 20:55 结束。GitHub 标注超出 75 分钟的任务时限，最后仍在执行安装、升级、回退和卸载测试。缺少分步日志，无法确定具体卡在哪一步。此项未通过，整次工作流显示取消。其余五个任务均通过。

## 2026-12-26 · 0.2.89 按房间复用推流目标

[代码 2d53f27](https://github.com/jihuisoftware/orange-streaming/commit/2d53f27255a78af6f957806d8bc3f68df51d431c) · [保存与载入](studio-output.md#在本房间复用推流目标) · [Windows 验证数据](evidence/windows-0.2.89.json) · [问答与停声逐轮数据](evidence/windows-0.2.89-rtmp-dictation.json)

- Windows 独立工作台新增按房间保存一组目标、勾选载入、确认覆盖和删除。默认不保存，重开房间也不自动载入。确认载入前不改变本场目标，载入后需要重新检查。手动修改已有服务器地址会清空相应推流码，完整链接仍同时替换地址和推流码。
- 用临时资料目录验证 Windows DPAPI 读写、房间编号不匹配、损坏文件、重复线路、待拆分地址和确认期间文件被替换。资料备份和还原保留视频规格并排除目标文件。实际保存推流目标前后，分别导出的房间包和场景包逐字节相同。
- 关闭并重建编辑器后载入 16 路目标。独立 FFmpeg 回环接收器按预期画幅解码共 2,969 帧，120 对组合中最短的连续重叠时长为 6.148 秒。另测带签名查询参数与专用 CA 的 RTMPS 目标，确认前连接次数为 0。错误证书未收到应用数据，换回正确证书后重试成功，竖屏接收录像有 192 帧和 358 个 AAC 包，7 对音画标记的绝对偏差 P95 为 0 ms。真实平台观看仍待验证。
- 仅录像排练未向平台发包，恢复推流后观察到 7.155 秒发送进度。外部节目重连前后分别采用 640 × 360、25 fps 与 360 × 640、30 fps，两路转推和录像核对音视频负载。独立的手动重试测试在剩余等待 3.325 秒时发出请求，322 ms 后收到发送状态。
- 固定中文台词分别经过 2D、GLB 和 VRM 角色的预载、后台续接、两次主持交接与打断。独立解码的每种角色六个预期静音区间峰值均为 0。另测 2D 角色 30 轮接管，横竖屏与录像中角色尾音时长 P95 均为 40 ms，背景测试音持续。全零采样送入真实默认播放端点时，监看画面与播放时钟偏差 P95 为 75.83 ms。未验证耳机发声及声学回声。
- 预热本机 gemma4:26b，使用 12 个模型线程。用合成普通话通过工作台 F8 触发 2D、GLB、VRM 各 30 次直接提问和一次审核。松键至节目首音 P95 分别为 2.524、2.752 和 2.525 秒。每个角色的 MP4 和独立 RTMP 接收文件均核对 31 次首音，审核前静音区间的峰值均为 0。
- 按上一音频块有角色声音的打断单独统计，本机停声处理 P95 分别为 52.069、62.532 和 61.927 ms，样本数 30、30 和 29。VRM 另一次取消时上一块没有角色声音，未计入该分位数。录像与接收端在打断后 250 ms 至下一次首音前 200 ms 的检查区间均为静音。合成输入不覆盖物理麦克风、真实观众提问或平台播放器。
- 常规回归 447 项通过、156 项默认跳过。Windows 和两种 Mac 目标通过静态检查。另完成十轮共享音频测试，逐轮验证 96,000 个采样点，无缺口或丢弃。MSI 提取的 11 个文件、节点包的三个程序与免安装版对应文件一致。解码 MSI 内程序生成的横竖屏试录，各有 9 对标记，同步绝对偏差 P95 为 0 ms。
- 沙箱内临时 TLS 身份导入失败，系统语音返回 `0x800455A0`。在沙箱外以相同测试输入复验通过。首次核对安装包时未指定 FFmpeg 路径，补齐后在新目录复验。本版没有实装、签名、真实平台试播、物理采集设备或双节点长播结果。Mac 独立工作台仍按次填写目标，本版原生验证待完成。

### 0.2.89 跨系统复验

[原生任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51932012232) · [分项数据](evidence/native-0.2.89.json)

- Windows x64 托管机通过五项推流目标测试，重新打开后手动载入加密配置。签名 RTMPS 地址在确认前连接数为 0，拒绝错误证书后重试，接收录像核对 192 帧、357 个音频包和 7 对标记。另验录制时阻止升级、卸载、隔离还原和回退后再升级。
- Intel Mac 通过修改服务器清空旧码的共用测试，未测试 Windows 加密存储。Windows 和 Intel Mac 的 720p25 短录平均分别为 25.03 和 24.01 fps，各 9 对标记的绝对音画偏差 P95 为 0 ms。Intel 托管机有 6 帧处理超过 40 ms，峰值 436.673 ms，需要在发布设备复测。Windows 导出的四场景房间经 Intel Mac 修改后在 Windows 成功回读。
- Apple 芯片 Mac 的任务未获分配托管机，在执行任何步骤前取消。对应的 Windows 回读任务因找不到 `mac-aarch64` 产物失败。该架构未取得实测数据，整轮验证未通过。

## 2026-12-26 · 0.2.88 GPU 内存用量与预算

[代码 4722420](https://github.com/jihuisoftware/orange-streaming/commit/4722420d851aaccf70ca9b4165a0522690d9f346) · [GPU 内存段与预算](endurance.md#gpu-内存段与预算) · [Windows 数据](evidence/windows-0.2.88.json)

- 工作台、历史记录、诊断和团队质量导出分别展示 Windows 媒体进程的本地段、非本地段及专用显存。每个进程每分钟只统计一组采样，推流目标数量不影响统计次数。旧客户端沿用原有字段和 CSV。新旧导出均在离线复核中通过，篡改峰值或使同一分钟各路读数不一致的副本被拒绝。
- 先用 D3D11 分配两张 2,048 × 2,048 的离屏纹理。本地段在分配前、使用中、释放后分别读到 1,118,208、39,178,240 和 0 字节。随后用 Intel Quick Sync 硬件编码 720p25，四个分钟区间共 38 次采样，本地段峰值 43.12 MiB，无超预算读数。专用显存实测为 0，非本地段没有可用读数。
- 横竖屏两路本机 RTMP 同时发送 189.404 秒。两个独立接收器各解出 4,743 帧视频，收到 8,891 个 AAC 包，各 189 对标记的绝对同步偏差 P95 为 0 ms。发送端没有记录跳帧、重试或队列溢出。停止后两路各有一次解复用 I/O 提示。
- 两个团队在同一台主机上运行 180.002 秒，每房完成 3 轮切场、打断和本机中文问答。每个进程各取得 35 次 GPU 读数，本地段峰值均为 0。另用本版复核 0.2.87 的留存样本，结果一致。
- 与编译同时进行的首次排期测试中，一路视频仅 11.00 秒，未达到严格超过 11 秒的门槛，具体原因未确定。用成品包从 0.2.87 临时库升级并按原标准复测，两路分别为 13.80 和 15.84 秒。主管进程退出后 12.83 秒解出备用画面，四路均无重复并发发布，健康房间两路分别收到 1,812 和 1,864 个视频包。另一次跨分钟断线的帧间隔为 9.196 秒，恢复监听后 3.058 秒解出首帧。
- 常规回归 442 项通过、156 项默认跳过。Windows 与两个 Apple 目标静态检查通过。另测七项专用窗口采集、16 路回环、外部转推、录像恢复及十轮共享音频。MSI 提取的 11 个文件与节点包的三个程序均和免安装版对应文件一致。真实平台试播、摄像头和麦克风、双物理节点、24 小时长播、正式签名和本版 Mac 原生运行仍待验。

### 0.2.88 跨系统复验

[原生任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51926637144) · [逐平台测试和回读数据](evidence/native-0.2.88.json)

- Windows x64、Apple 芯片 Mac 和 Intel Mac 各通过四项 GPU 资源统计相关测试，覆盖零值和缺失值、过期采样、系统预算与专用显存区分、新旧 CSV 和多路读数一致性。Windows 托管机在排练中取得一次本地段读数。Mac 只验证共用统计和显示逻辑。
- 三端 720p25 合成试录平均帧率依次为 25.04、24.24 和 25.01 fps。各 9 对标记的绝对音画偏差 P95 为 0 ms。两台 Mac 分别有 4 帧和 1 帧处理超过 40 ms，峰值分别为 243.454 和 48.973 ms，发布设备仍需复测。
- Windows 验证了录制中拦截升级与卸载、备份还原和版本回退。Mac 临时卷空间耗尽时双路继续推送，恢复后分别检查 187 和 185 帧录像。两种架构均完成 Windows 导出、Mac 编辑、Windows 重新打开四场景旧房间，修改后的文件摘要相同。

## 2026-12-26 · 0.2.87 双团队循环播出与队列趋势

[代码 d8625ab](https://github.com/jihuisoftware/orange-streaming/commit/d8625ab51ad02c3939bf466bba42298b38c98fa6) · [复验方法](endurance.md#双团队循环播出复验) · [Windows 测量](evidence/windows-0.2.87.json) · [脱敏原始计数及 CSV](evidence/team-0.2.87)

- Windows 免安装版使用一台主机、两个逻辑节点、两个团队、两间房和四个独立回环接收器。四路共同观测 600.005 秒，各房完成 10 轮主备切换、插播、打断、本地中文问答和模拟审核。5 轮交替播报检查另一房间静音，5 轮同时运行。每轮还核对跨团队请求被拒绝和重复提交返回同一指令。
- 独立解码器按横竖屏、房间和主备画面的标识色块核对切换，合计解码 60,046 帧。共同观测期间四路平均帧率在 24.966 至 24.987 fps 之间。每路发布连接数及并发峰值均为 1。发送端未记录重试、跳帧或队列溢出，队列峰值为 2 包。每路在请求下播后读到一条解复用 I/O 提示，未在播出中读到该提示。
- 每房各调用本机 gemma4:26b 10 次。按测试费率独立复算的费用分别为 1,370 和 1,371 分，与临时库一致。两个房间的草稿耗时 P95 分别为 8.128 和 9.133 秒。打断指令发出到观察到连续 400 ms 静音的 P95 分别为 957 和 1,097 ms。两项都包含调度与控制环节，不能代替语音输入至首音或本地角色停声的验收。
- 两个媒体进程各取得 122 次资源读数，均未取得专用显存数据。合成 CSV 另验 46,080 行、16 个目标、两个代次，识别出第 5 路第 0 至 719 分钟的上升段。截短最后一组数据、增加一分钱和在轮次之间增加一条语音计数的测试副本均被拒绝。
- 常规回归 437 项通过、155 项默认跳过。Windows 和两个 Apple 目标静态检查通过。另测 0.2.86 旧库兼容、跨分钟断线、16 路回环、外部转推、录像恢复和安装包提取。主动终止主管进程后 12.88 秒解码出备用画面，单路故障恢复监听后 2.835 秒解码出首帧。
- 复核留存样本时将 `ORANGE_TEST_TEAM_SERVER` 指向本版服务程序，在项目根目录运行 `node tools/test-support/team-endurance-report.mjs docs/evidence/team-0.2.87`。仅保存数字、状态与摘要，无接收音视频、密钥或对话正文。十分钟本机试验不覆盖 24 小时、物理节点隔离、真实平台及本版 Mac 原生验收。

### 0.2.87 跨系统复验

[原生任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51921101320) · [试录、故障与房间回读](evidence/native-0.2.87.json)

- Windows x64、Apple 芯片 Mac 和 Intel Mac 均通过三项队列趋势与采样覆盖测试。结果核对了导出精度、未收尾分钟以及跨目标、缺失分钟或换代时中断上升段的行为。
- 三端 720p25 合成试录平均为 25.05、24.02 和 25.01 fps。各 9 对标记的音画绝对偏差 P95 均为 0 ms。Apple 芯片托管机有 1 帧处理超过 40 ms，峰值 368.389 ms，发布设备上仍要复测。
- Windows 完成录制中阻止升级和卸载、资料恢复、版本回退和再升级。两台 Mac 在临时卷空间耗尽时横竖屏继续发送，恢复后各核对 190 帧录像。两条 Windows 导出、Mac 编辑、Windows 回读路径均核对四场景旧房间，编辑后的房间摘要一致。本轮未做真实设备采集或双物理节点长播。

## 2026-12-26 · 0.2.86 跨分钟视频停顿与恢复

[代码 9bb14fd](https://github.com/jihuisoftware/orange-streaming/commit/9bb14fd87bc534876e9893a0792cd7ffca4eb7d3) · [中控与离线复核](../packaging/windows/team-service.md#检查视频发送停顿) · [故障复验步骤](endurance.md#单个目标跨分钟中断) · [Windows 数据](evidence/windows-0.2.86.json)

- 旧版仅比较同一分钟内的相邻帧，可能漏掉跨分钟停顿。新版在同代次、同一目标、记录连续时比较上一分钟的最后一帧与本分钟首帧。中控单列还没有恢复的等待时长。接管换代、缺失的分钟和未收尾的前一区间均切断计算。
- Windows 节点包和全新临时 PostgreSQL 复验中，主动断开第一路接收器。到下一分钟仍没有视频时，中控记录等待 7.606 秒。恢复后同一份 CSV 在旧版显示最大间隔 89 ms，新版为 9.163 秒，覆盖第 54.734 至 63.897 秒。从启动接收器到首次成功解码为 3.028 秒。独立解码检查了恢复后的 187 帧和健康路的 1,783 帧，健康路视频时间戳每帧增加 40 ms，AAC 包间隔为 21 或 22 ms。
- 旧库兼容复验记录到 9.246 秒的间隔，重新启动接收器后 3.045 秒解出首帧。减去 1 ms 的错误副本被独立脚本拒绝。另用三个 0.2.85 的归档样本核对旧格式。46,080 行合成数据验证 16 路跨两个代次的汇总，未将构造数据计为实际长播。
- 同一分钟内另一次断线记录为 3.124 秒，新旧复核结果一致。模拟 YouTube 评论服务复验了授权更新、限流、断点续读、撤回和人工选答流程。四条不同评论中选答一条，本机模型调用一次。经模拟修改与批准后，接收端语音长度与所选音色参考仅差 1 个采样点。未使用真实频道。
- Windows 原生采集通过七项专用窗口测试。内置和自定义备用方案分别在隐藏窗口后 74 和 73 ms 观察到丢失，横竖屏与本地录像在遮挡检查区间均静音。25 和 30 fps 下的 400 ms 图层延迟分别核对到 10 和 12 帧。仅采集测试程序创建的窗口。
- 两团队四路同机接管测试中，备用画面在 13.11 秒后解码，健康路分别收到 1,796 和 1,848 帧，每路并发发布峰值为 1。常规回归 431 项通过、154 项默认跳过，Windows 和两个 Apple 目标静态检查通过。另测 16 路回环、外部节目重连、录像恢复和安装包提取。真实平台、物理节点耐久、正式签名与本版 Mac 原生运行仍待验。

### 0.2.86 跨系统复验

[原生任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51916254395) · [分项记录](evidence/native-0.2.86.json)

- Windows x64 和 Intel Mac 均通过五项视频间隔回归，覆盖跨分钟等待、代次切换、缺失行、重复读数和过期告警。两端合成 720p25 试录平均为 25.02 和 24.51 fps，分别核对 9 对标记，绝对同步偏差 P95 均为 0 ms。Intel Mac 有 3 帧处理耗时超过 40 ms，峰值 124.048 ms，仍需在发布设备复测。
- Windows 托管机验证了安装、录制中阻止升级与卸载、隔离恢复、回退与再升级。Intel Mac 使用临时卷制造空间耗尽，横竖屏均未重试，恢复录像后核对 187 帧视频。Windows 导出的四场景旧房间经 Intel Mac 原生编辑后在 Windows 成功回读。
- Apple 芯片 Mac 任务多次未获分配托管机，取消前执行步骤数为 0。对应的 Windows 回读任务因缺少 `mac-aarch64` 文件失败。本次没有该架构的运行或场景往返结果，整轮未通过。

## 2026-12-26 · 0.2.85 团队发送质量、逐分钟导出与复核

[代码 9b21bda](https://github.com/jihuisoftware/orange-streaming/commit/9b21bdad08ad4ac2c0476e12d8019b22e172c803) · [升级、导出与复核](../packaging/windows/team-service.md#逐目标发送质量与整场导出) · [Windows 复验数据](evidence/windows-0.2.85.json)

- 团队数据库升级至版本 16。从 0.2.84 的临时库迁移，旧排期保留原计费覆盖。控制台按目标显示发送帧率、帧间隔、队列、跳帧、溢出和重试。执行记录可导出所有代次，桌面保存前校验排期、目标和行数，拒绝覆盖已有文件。
- 早期与编译并行运行时，两条健康线路只收到 699 和 750 帧，未通过每路超过 750 帧的要求。帧时间戳均相隔 40 ms，队列峰值仅 2 包。具体成因未确定。为识别这种情况，另用视频帧实际发送时刻计算帧率和最大间隔。原 31 秒观察窗口随后复测收到 953 和 1,003 帧，未降低门槛。
- 在两团队、两房间、四路本机接收的升级复验中，主管进程退出后 12.93 秒解出备用画面。第一代留下未收尾区间，接管后单独计时。健康房间跨分钟持续发送，独立接收端的 1,796 与 1,847 帧分别和两路归档合计相等。未观测到重试、跳帧、队列溢出或重复发布。专用显存没有读数。
- 权限测试曾在拒绝上传前后出现 HTTP 连接重置。现在对已授权审看成员的小文件拒绝请求限时丢弃正文，并关闭出错的 HTTP/1 上传连接。升级库和全新临时库各复验八次，拒绝上传后跨团队读取均返回未找到。同一节点包在全新库的 31 秒观察窗口收到 954 和 1,004 帧，接管后 12.75 秒解出备用画面。
- Windows 常规回归 426 项通过、154 项默认跳过，Windows 及两个 Apple 目标静态检查通过。另测 16 路回环、录制故障恢复和 10 轮共享音频。MSI 提取的 11 个文件与免安装版一致，节点包内的三个程序也与免安装版一致。正式签名与本版 Mac 原生运行仍待验。
- 合成数据库测试保留第二代 1,441 个有数据的分钟区间及明确的缺口，导出 2,885 行。离线命令另核对 46,080 行生成数据，拒绝删掉最后一分钟的副本。以上均为单机测试或构造数据。两台物理节点、24 小时真实运行及公网观看仍待验。

### 0.2.85 跨系统复验

[六个任务通过](https://github.com/jihuisoftware/orange-streaming/actions/runs/51911259160) · [发送质量测试、原生试录与回读](evidence/native-0.2.85.json)

- Windows、Apple 芯片 Mac 和 Intel Mac 各复核了五项发送质量用例，覆盖合成的整日分钟轮转、无队列丢包但发送变慢、字段和目标校验、资源去重及未测值显示。
- 三端 720p25 短录平均帧率为 25.05、24.43 和 25.01 fps。各 9 对标记的绝对同步偏差 P95 均为 0 ms。两台 Mac 托管机分别有 2 帧和 1 帧处理超过 40 ms，峰值分别为 284.176 和 40.580 ms，发布设备仍需复测。
- Windows 安装、占用拦截、恢复和回退通过。两台 Mac 均完成磁盘写满及恢复。两种架构编辑后回传 Windows 的场景和四场景旧房间摘要一致。

## 2026-12-26 · 0.2.84 角色打断淡出与混播停声核验

[代码 32edb7f](https://github.com/jihuisoftware/orange-streaming/commit/32edb7fe9b9b37d9290dc2491ad24db77fea892b) · [混播复验方法](studio-output.md#混播打断与停声复验) · [逐轮波形指标和接管](evidence/windows-0.2.84-interrupt.json) · [松键提问与停声](evidence/windows-0.2.84-rtmp-dictation.json) · [安装包、问答与团队测试](evidence/windows-0.2.84.json)

- 普通打断和按键提问可将角色音轨最后一个采样在 3 ms 内衰减到零。测试在 25 和 30 fps 下各打断 30 次，监听通路确认 60 次均为 144 点淡出。本机处理耗时 P95 分别为 56.205 和 38.825 ms。每个帧率分别检查录像和回环接收器各 900 个窗口，两条素材测试音持续。真人接管另测 30 次，横竖屏接收端和录像测得角色尾音 P95 均为 40 ms。物理话筒混播仍待验。
- Windows 本机 gemma4:26b 使用 12 个模型线程，输入为合成普通话。工作台 2D、GLB、VRM 各 30 轮直接提问和一次审核。首音 P95 分别为 2.268、2.465、2.240 秒，播放中打断的本机处理 P95 分别为 63.275、62.866、56.878 ms。GLB 有一轮首音 3.551 秒。停声后至下一轮之间的检查窗口在本机录像和回环端均静音。移除最后一轮打断记录的副本被复验脚本拒绝。
- 另经独立媒体进程执行 30 次语音问答，首音 P95 为 2.953 秒，其中一轮 3.122 秒。从控制端收到打断确认到收到节目停声回执的 P95 为 47 ms。生成和合成阶段各取消 10 次，回环解码峰值为零。以上均未测公网播放器缓冲。
- 常规回归 421 项通过、154 项默认跳过。Windows 和两个 Apple 目标的静态检查通过。另验节目单接管和交还、16 路回环、外部转推、录制故障恢复、MSI 提取、节点包与免安装版一致性。两团队四路同机故障演练中，备用画面在 12.68 秒后解码，每路发布并发峰值为 1。真实授权试播、物理多节点耐久、正式签名和本版 Mac 原生测试仍待验。

### 0.2.84 跨系统复验

[六个任务通过](https://github.com/jihuisoftware/orange-streaming/actions/runs/51906432452) · [停声单元测试、原生试录与场景回读数据](evidence/native-0.2.84.json)

- Windows、Apple 芯片 Mac 和 Intel Mac 均通过角色短淡出、模拟麦克风与背景混音连续、停声历史字段三项测试。未使用真实麦克风。
- 三端 720p25 合成短录平均帧率分别为 25.05、24.06、23.94 fps，各 9 对标记的绝对同步偏差 P95 为 0 ms。两台 Mac 托管机分别有 2 帧和 12 帧处理超过 40 ms，峰值分别为 241.174 和 217.948 ms。Mac 持续帧率仍需在目标设备上验证。
- Windows 完成安装、占用拦截、恢复和回退，两种 Mac 架构均完成磁盘写满后的恢复。场景与旧房间在 Mac 编辑后回传 Windows，两条回读路线得到一致的场景与四场景旧房间摘要。

## 2026-12-26 · 0.2.83 授权频道状态与评论选答

[代码 f06b565](https://github.com/jihuisoftware/orange-streaming/commit/f06b56576bd57f6cd5433e2e5b33076d3ad4bd95) · [操作说明](studio-output.md#查询平台开播状态) · [Windows 试播、安装包与回归数据](evidence/windows-0.2.83.json) · [逐轮语音数据](evidence/windows-0.2.83-rtmp-dictation.json)

- YouTube 和 Twitch 的本机模拟服务验证了按需查询。工作台会检查视频或频道归属，令牌刷新后使用新授权。慢查询与限流期间仍能收到撤回。用界面点击复验查询按钮，确认没有新发送进展时不可用，重连后清除旧结果。平台显示直播中不会自动勾选观看端音画正常。
- 首次未预热的 YouTube 模拟选答在 60.015 秒后过期，未获批准。尚未确定等待时间的具体成因。保留原超时限制，新增从预热记录选用模型的入口。用本机 gemma4:26b 预热后重测两种评论源，各撤回一条、修改批准一条。本机录像和独立回环接收器均在批准前静音，批准后解出中文语音。两路真实平台授权和观看仍待验。
- Windows 工作台使用合成普通话模拟按键输入，12 个模型线程。2D、GLB、VRM 各 30 轮松键自动提问，首音 P95 分别为 2.575、2.481、2.457 秒。每种另测一轮人工审核流程，三路分别核对 31 次回环首音。结果仅覆盖本机设备、合成输入和已预热模型。
- 常规回归 418 项通过、152 项默认跳过。Windows 和两个 Apple 目标静态检查通过。免安装版和 MSI 提取的 11 个文件逐一匹配。免安装版 720p25 短录 232 次帧处理有 1 次超过 40 ms，峰值 40.842 ms。两团队、两房间、四路同机复验中，主管进程退出后 13.12 秒解出备用画面，四路并发发布峰值均为 1。多主机 24 小时、真机采集与正式签名仍待验。

### 0.2.83 跨系统复验

[六个任务通过](https://github.com/jihuisoftware/orange-streaming/actions/runs/51901285872) · [频道查询测试、原生试录和场景回读记录](evidence/native-0.2.83.json)

- Windows、Apple 芯片 Mac 和 Intel Mac 均通过四项频道状态测试，覆盖等待聊天室开放、慢查询与限流、界面按钮和重连清除、刷新授权后按需查询。使用本机模拟服务，未连接真实频道。
- 三端 720p25 合成短录平均帧率分别为 25.04、24.05 和 24.92 fps。各 9 对同步标记的绝对偏差 P95 均为 0 ms。两个 Mac 运行机各有 3 帧处理超过 40 ms，峰值分别为 238.589 和 81.317 ms，发布机器仍需复测。
- Windows 安装、占用拦截、恢复和回退通过。两种 Mac 运行机完成磁盘写满后的恢复。编辑并回传场景与旧房间后，两条路线的 Windows 回读摘要一致。

## 2026-12-26 · 0.2.82 双路试播复盘

[代码 83b5246](https://github.com/jihuisoftware/orange-streaming/commit/83b524682598e497d92f473dbf037436963d2b3c) · [Windows 样本、安装包摘要与复验记录](evidence/windows-0.2.82.json) · [使用方法](studio-output.md#试播复盘) · [复验步骤](endurance.md#核对两路同时发送时长)

- 16 个本机接收端均解出各自画幅的节目，120 组同时发送区间中最短为 6.159 秒。另一次双路试播手动停用、恢复竖屏目标，同时发送分成两段，累计 11.250 秒，最长连续 9.184 秒。三次发送连接仍全部待平台核验，受控端记录单列。
- 免安装版设置 300 秒回环测试，墙钟 305.164 秒。根据两路连接的首尾进度复算，单段重叠 305.058 秒。将副本中的最长时长增加 1 毫秒后审计拒绝。每路 7,629 帧、14,302 个音频包，304 对标记的绝对偏差 P95 为 0 ms，未见重试、丢帧或积压丢包。两路均在请求下播后约 9 ms 读到一次解复用 I/O 告警。
- Windows 常规回归 410 项通过、152 项默认跳过。Windows 和两个 Apple 目标静态检查通过。另测单独录像、外部转推、私有 CA、故障恢复、10 轮共享音频、MSI 提取与免安装版 11 个文件逐项比对。两团队四路同机接管后 13.06 秒解码出备用画面，每路并发发送峰值为 1。
- 4 小时边界用构造的时间序列测试。真实账号双平台连续长播和观看端证据、物理设备与多主机、正式签名和本版 Mac 原生运行仍待验。

### 0.2.82 跨系统复验

[六个任务通过](https://github.com/jihuisoftware/orange-streaming/actions/runs/51897399357) · [原生试录、恢复和场景回读数据](evidence/native-0.2.82.json)

- Windows、Apple 芯片 Mac 和 Intel Mac 在只录像排练期间均未向目标发送。重新确认后，竖屏回环连接分别记录到 7.121、7.127 和 7.197 秒的有效发送区间。三端各自的本机转推在下播后 152、94 和 133 ms 内退出，均解码四段接收文件。
- 720p25 合成短录平均帧率依次为 25.06、24.50、25.02 fps，三端各 9 对同步标记的绝对偏差 P95 均为 0 ms。Apple 芯片托管机有 1 帧处理超过 40 ms，峰值 246.192 ms，仍须核对目标设备的持续帧率。
- Windows 完成占用拦截、安装、恢复和回退，两种 Mac 均验证磁盘写满后的恢复。两条 Windows → Mac → Windows 路线在回读时得到一致的场景和四场景旧房间摘要。

## 2026-12-26 · 0.2.81 RTMP 下播收尾与接收端告警计时

[代码](https://github.com/jihuisoftware/orange-streaming/commit/9236b78fc2a426238deaa8b62eb858bce2f423d5) · [Windows 复测数据](evidence/windows-0.2.81.json) · [复验步骤](endurance.md#下播与接收端告警)

- 对照试验中，0.2.80 和 FFmpeg 作为发送端时，分别在请求下播后 9 和 54 ms 读到 FFmpeg 解复用 I/O 告警。0.2.81 四次对照中，Orange 端为下播后 7–11 ms，FFmpeg 端为下播后 66–118 ms。全部进程正常退出，接收文件可解码。日志读到的时间不能确定内部产生错误的时刻，也不能还原上一版没有时间戳的长测告警。
- 工作台正常下播会并行处理尾包并尝试发出 RTMP 结束指令。三进程链路分别验证单路停用、正常结束、上游被强制终止、本机停止转推。接收进程解析到了三次正常结束消息，意外终止遇到连接错误。保留一个不回答握手的发送目标及一个未完成握手的输入，操作员下播至转推进程退出约 51 ms，四段接收录像均解码出画面与声音。
- 免安装版双路回环连续验证 600 秒，横屏和竖屏分别在下播请求后 9.461、9.328 ms 读到一条告警。下播前未读到同类告警。场次记录确认两路都写出结束指令。每路 15,257 帧、28,604 个音频包，609 对标记的绝对偏差 P95 均为 0 ms，未见重试、漏帧或队列溢出。构造下播前告警的副本被审计工具拒绝。
- Windows 常规回归 406 项通过、152 项默认跳过。Windows 和两个 Apple 目标静态检查通过。另测独立录像、16 路回环、私有 CA、外部节目重接及紧急下播。两团队四路同机接管后 12.91 秒解码出备用画面，每路并发发送峰值均为 1。接收端 I/O 提示仍存在，真实平台的结束状态及本版 Mac 原生运行须另验。

### 0.2.81 跨系统复验

[六个任务通过](https://github.com/jihuisoftware/orange-streaming/actions/runs/51892583815) · [原生试录、转推和迁移数据](evidence/native-0.2.81.json)

- Windows、Apple 芯片 Mac 和 Intel Mac 的本机转推测试分别在 178、113、45 ms 内响应操作员下播并退出。三端各解码四段接收文件，未丢失事件。强制终止上游后，Windows 报连接错误，两个 Mac 均读到流结束，三端都能与上游主动结束发布区分。
- 720p25 短录平均帧率依次为 25.04、24.52、24.36 fps，三端各 9 对标记的绝对偏差 P95 为 0 ms。两台 Mac 托管机分别有 3 帧和 13 帧处理超过 40 ms，峰值 169.191 和 124.130 ms，发布硬件仍须另测。
- Windows 测试安装、占用拦截、恢复和回退通过。两个 Mac 架构均完成磁盘写满后的恢复，分别编辑场景与四场景旧房间，回到 Windows 后两条路线的场景和房间摘要一致。

## 2026-12-26 · 0.2.80 媒体进程资源与团队接管记录

[代码](https://github.com/jihuisoftware/orange-streaming/commit/fb08785a36c7fe0d586e28696898c527b205d0dc) · [Windows 数据](evidence/windows-0.2.80.json) · [采样口径与复验](endurance.md#媒体进程资源记录)

- 本地工作台和团队中控可查看媒体进程的内存和分钟平均 CPU。历史按分钟记录采样、缺失、最长间隔、驻留内存和可用的专用显存。超过 15 秒的旧读数暂时隐藏。本机记录可随诊断导出。用 1,442 行构造数据验证历史界面只需读取最近 1,440 行，导出保留全部记录。损坏的资源记录单独标记，不影响其他场次内容。
- Windows x64 免安装版使用合成信号连续验证 600 秒双路 720p25，含前后等待共约 610 秒。11 条进程分钟记录与诊断逐条相符。按单核等效计算，媒体进程和独立进程句柄测得的平均 CPU 分别为 37.0792% 和 37.0794%，内存采样峰值分别为 167,395,328 和 168,751,104 字节。采样时点不同。本次未取得专用显存数据，不推断总显存占用或长期趋势。
- 每路解码 15,256 帧画面及 28,603 个 AAC 包，609 对音画标记的绝对偏差 P95 为 0 ms，无重试、漏帧和队列溢出。两路 FFmpeg 日志各有一条解复用 I/O 错误。日志没有时间戳，未断言发生时刻或具体原因。已分别核对包时钟、完整解码和首尾偏差。
- 用 0.2.79 和 0.2.80 在临时 PostgreSQL 中从版本 14 升级到 15，核对旧排期账单状态。两团队、两房间和四个回环接收端位于同一台主机。接管前后两次执行各自保存有效读数，跨团队访问被拒绝，首张备用画面耗时 12.47 秒，四路各自并发发送峰值为 1。旧版数据不补写资源记录。
- 常规回归 404 项通过，151 项默认跳过。Windows 和两种 Apple 目标静态检查通过。Windows 独立运行模拟摄像头预览断开测试 12 轮，原节目实例均在 175 ms 内收到新画面，最长观测 49.705 ms。Mac 本机脚本改为串行执行单元测试，保留失败判定和 175 ms 约束。Intel Mac、真实摄像头和物理双机 24 小时耐久仍须复验。

### 0.2.80 跨系统复验

[六项构建与回读任务均成功](https://github.com/jihuisoftware/orange-streaming/actions/runs/51887368430) · [原生试录、磁盘压力与场景摘要](evidence/native-0.2.80.json)

- Windows、Apple 芯片和 Intel Mac 的 720p25 合成试录分别为 25.03、24.99 和 25.01 fps。三端各 9 对同步标记，绝对偏差 P95 均为 0 ms。两个 Mac 架构的模拟摄像头测试均通过，保留关闭预览后 175 ms 的检查要求，未使用物理摄像头。
- 两台 Mac 运行机均在 96 MiB 测试卷耗尽时保持双路发送并恢复录像。Windows 完成使用中升级和卸载拦截、回退与再升级。
- Windows 导出的场景与旧房间分别在两个 Mac 架构编辑后回到 Windows。两条路线的场景摘要一致，四场景旧房间修改后摘要也一致。真实设备重绑与正式分发仍待验。

## 2026-12-26 · 0.2.79 共享音频等待时限与超时丢弃

[代码](https://github.com/jihuisoftware/orange-streaming/commit/94bb281b8bebea8f0f2973272db7f74031289c6a) · [Windows 数据](evidence/windows-0.2.79.json) · [共享音频说明](sound-desk.md#短时拥塞与丢弃)

- [0.2.76 Apple 芯片运行机](https://github.com/jihuisoftware/orange-streaming/actions/runs/51876101087/job/160395587244)在初检核对 17,600 点后丢弃 640 点，有 11 次空间等待、1 次超时，最长读取间隔 42.387 ms。三轮追加检查均通过。根据这些计数构造相同的读取间隔与溢出量，无法据此还原原机的全部调度过程。
- 用虚拟时钟向剩余 5,920 点的队列提交 2,400 点。修改前在 40 ms 时限下复现丢弃 640 点。现在单包共用 60 ms 等待期限，若上游拉取已耗时，还要服从原有 160 ms 数据时限。队列仍为 7,680 点。相同用例逐点核对 25,920 点通过，无丢弃。另测一次读取腾出的空间不足，第二次读取及时到达则保留全部数据。持续缺少空间则报告超时并计入实际丢弃的 320 点。
- 自检、预览、播出和场次记录分别显示实测最长等待与超时后丢弃的点数。单包被唤醒多次只计一次等待。共享输入的 15 个测试串行重复 25 轮，共 375 次通过。Windows 免安装版与 MSI 解包后分别执行 30 和 10 轮合成音频检查，每轮核对 96,000 点，无缺口或丢弃。正常负载没有触发空间等待，不能代替原运行机复验。
- 常规回归 398 项通过，151 项默认跳过。Windows 及两个 Mac 目标静态检查通过。另测单路重试、双路录制、上游恢复和三种角色的脚本接管。六次停止观测耗时 50–103 ms。正式设备、真实账号和本版 Mac 原生运行仍待验收。

### 0.2.79 跨系统复验

[构建与迁移任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51883958409) · [完整分项数据](evidence/native-0.2.79.json)

- Windows x64 与 Intel Mac 通过。两台运行机的试录分别为 25.06、24.58 fps，单路重试到重新发送分别为 63、122 ms。上游暂停后均保留原连接。Windows 已验证 0.2.62 安装升级、录制中升级及卸载保护、备份恢复、回退与二次升级。
- Intel Mac 的共享音频初检与三个追加轮次均核对 96,000 点，无丢弃和缺口。初检发生 26 次空间等待，最长 20.871 ms，超时为零。该机完成临时映像写满试验，旧房间与场景也已由 Windows 读回。
- Apple 芯片任务多次未分配到运行机，最终取消。对应的 Windows 回读任务因缺少 `mac-aarch64` 产物失败。该轮不能验证 Apple 芯片下的 640 点丢弃修复，整轮保留失败结论。

## 2026-12-26 · 0.2.78 多路流量、录像空间与实际速率

[代码](https://github.com/jihuisoftware/orange-streaming/commit/829ffef58f96f82091e47ff6fc8063156bd35eea) · [Windows 实测](evidence/windows-0.2.78.json) · [使用说明](studio-output.md#估算上行和录像空间) · [复验步骤](endurance.md#多路容量与发送速率复验)

- 独立工作台和 Windows 原房间在开场检查中估算各目标的媒体总码率、网络上行、流量和一份本地录像的占用。支持手填上游码率、调整时长和比较可用上行。录像按扣除预留后的空间比较，滚动模式计入正在写入的一段。估算不改变个人资料和播出设置。开播后只汇总启用、有新进度且已取得码率的目标。
- 离线检查配置 1 个回环地址、15 个保留的无效域名地址和一份录像，目标视频 2,500 kbps，音频 96 kbps。按 240 分钟估算，媒体合计 41,536 kbps，网络上行 38,940 kbps，流量 70,092,000,000 字节，录像 4,672,800,000 字节。未接通回环端、未写入录像或场次。此处只做计算。
- 另用 16 个本机 FFmpeg 接收器实测横竖屏各 8 路。色条和测试音的同一份状态中，媒体速率合计 4,232 kbps，扣除回环后为 0。停用目标 10 后只统计 15 路，合计 3,965 kbps。所有目标均解码出对应画幅和音频，15 路各 187 帧、停用路 180 帧，只有一份本地录像。16 个目标均保留平台待核验状态。
- 常规回归 393 项通过，151 项默认跳过。Windows 与两种 Mac 目标静态检查通过。MSI、免安装版与节点程序核对一致。十轮合成音频、私有 CA、双路恢复、排练后重新确认及中断录像恢复通过。同机两团队四路切换首张备用画面用时 13.02 秒，健康路连续收到 954 和 1,004 个视频包。真实网络上行、平台试播、物理双机与本版本 Mac 原生运行另验。

## 2026-12-26 · 0.2.77 单路重试与外部节目集中恢复

[代码](https://github.com/jihuisoftware/orange-streaming/commit/1650875e5068371af580a6a149197333bebb172e) · [Windows 实测](evidence/windows-0.2.77.json) · [操作说明](studio-output.md#推流连接与恢复) · [复验步骤](endurance.md#单路立即重试与外部节目自动恢复)

- 独立工作台和 Windows 房间在失败线路下显示自动重试倒计时。连续失败时等待 1、2、4 秒，后续保持 4 秒。点击「立即重试」只跳过该目标当前的一次等待。启动新连接、收到真实媒体、停用、上游更换或重复点击后，旧请求不能断开正在发送的线路。
- 双路测试中，故障路还需等待 3,905 ms 时请求重试，62 ms 后观察到媒体发送进度。健康路保持原连接且漏帧为零。接收端和录像均解码出画面和声音。另在工作台点击按钮，当时还需等待 3,342 ms，311 ms 后收到发送进度，录像保持同一轮，平台观看端仍待核验。
- 复验时发现外部节目暂停后集中补交数据会挤满发送队列。旧候选版本五轮中有三轮重连，分别有 47、44、47 个消息未及时消费。现在只在接流事件密集到达时短暂让出执行时间，不扩大队列或等待某一目标。相同测试连续十轮保留原连接，队列峰值最多 39 个消息，无溢出。停滞期间仍拒绝新增观看记录。
- 自动恢复试验的旧接收器重绑原端口时 Windows 返回 10013。改用固定的回环转发地址和分开的接收端口，故障期间拒绝新会话。中断 60 秒后恢复，3.979 秒观测到重新发送，4.275 秒在仍增长的文件中解出首张测试画面。健康路连续收到 1,858 个视频包和 3,500 个音频包。恢复路从关键帧开始，视频与音频负载都在健康路找到相同内容。
- 常规回归 387 项通过，149 项默认跳过。格式和 Windows、两种 Apple 目标静态检查通过。Windows 免安装版和 MSI 的 11 个文件一致，节点包三个程序也一致。使用临时证书核对 RTMPS 信任范围，错误证书未进入应用会话。同机双团队四路故障接管首张可解码备用画面用时 12.64 秒，各路并发发送峰值为 1。真实平台、物理双机长播和本版 Mac 原生复验仍待完成。

### 0.2.77 跨系统复验

[托管任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51879515871) · [分项数据](evidence/native-0.2.77.json)

- Windows 与 Apple 芯片 Mac 通过。上游停滞后两端均保留原连接，发送队列峰值为 34，无溢出。手动重试到发送进度分别为 62 和 75 ms。Windows 完成从 0.2.62 的安装升级、录制保护、卸载重装、回退和再升级。Apple 芯片运行机通过共享音频检查和临时映像写满复验。
- Intel Mac 的模拟摄像头测试在关闭预览 175 ms 后仍读取到色值 202，预期为 210。该任务失败，未进入应用构建和后续音频实测，整轮按失败记录。两种 Mac 的固定场景和旧房间都已在 Windows 成功回读。0.2.80 为这项测试增加首帧到达时间和采集实例核对，不能据此断言原运行机失败原因。

## 2026-12-26 · 0.2.76 首次混音积压与自检错误

[代码](https://github.com/jihuisoftware/orange-streaming/commit/6b3a054ca0ddf584bb0677c713646fdc2c42c119) · [本机实测](evidence/windows-0.2.76.json) · [共享音频启动与自检](sound-desk.md#共享音频启动与自检)

- 0.2.74 的两个 Mac 任务都曾在节目就绪前失败。旧工作台收到错误消息时只看就绪标记和实例编号，导致不同原因被合并为实例不一致，并丢失进程已发回的计数。现在三个接收阶段共用错误处理，只保留允许的数值和固定提示。新增测试覆盖首包丢弃、未收到实例编号、有效编号不一致以及原始错误和标识的过滤。Mac 脚本在未收到有效音频报告时仍判失败，并继续执行独立的节目录制检查。
- 在可复现的启动压力测试中，首读前已有 7,200 点，又收到 960 点，超过容量 480 点。订阅端最多等候 40 ms，混音取走 1,600 点后，队列剩余 6,560 点。核对全部 8,160 点的顺序、首块重置和等待期间清空后不回放旧音频。未提高缓冲上限。这是独立构造的输入，0.2.74 失败时没有足够读数来证明原因相同。
- Windows 常规回归 383 项通过，147 项默认跳过。Windows 和两种 Apple 目标静态检查通过。免安装版 20 次、MSI 解包后 10 次共享音频复验，每次核对 96,000 点，无缺口和丢弃，最长送达间隔 30.850 ms。正常负载下未触发空间等待，压力分支由构造测试验证。另测仅录排练、录像中断恢复、双路故障隔离及停滞期间拒绝提交观看记录。Mac 原生音频和真实设备须单独验收。

### 0.2.76 跨系统复验

[原生任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51876101087) · [通过与失败数据](evidence/native-0.2.76.json)

- 整轮未通过。Windows、Intel Mac 和 Apple 芯片 Mac 在模拟上游停滞后都从连接 1 切换到连接 2，未满足同连接恢复要求。Windows 安装升级步骤未执行。0.2.77 的本机复现发现发送队列溢出并已调整接流节奏，仍需分别验证原生运行机。
- 三台运行机的开场音源检查、仅录像排练和恢复发送均通过，首次试录平均帧率分别为 25.03、24.79、24.08 fps。两种 Mac 均完成临时映像写满测试。Apple 芯片运行机的音频初检丢弃 640 点。三台机器各自的三轮追加检查均无丢弃或缺口。追加结果不覆盖原失败，0.2.79 另行复验缓冲时限。
- 两条 Windows → Mac → Windows 路径均完整读回场景和旧房间。两台 Mac 修改后的房间摘要相同。

## 2026-12-26 · 0.2.75 多平台观看核验与发送停滞保护

[代码](https://github.com/jihuisoftware/orange-streaming/commit/2a6f63b963ea616a50b97a5823ed4fab7731c2f7) · [Windows 实测](evidence/windows-0.2.75.json) · [操作与复验](studio-output.md#重连后核对观看结果)

- 工具栏分别统计发送进度和人工登记的平台播放结果。多路目标按编号排序，点击核验状态可定位详情。受控收流、旧连接的观察和其他目标的观察都不能使平台核验通过。界面测试在 355 像素宽的工作区点选第 10 个目标，核对了 16 个目标的顺序。旧房间、独立工作台和媒体进程使用同一条发送进度时限。
- 用三个媒体进程模拟上游暂停，保持下游转推连接。发送读数停滞 3,134 ms 后拒绝新增观察，重复请求只返回已保存记录。恢复后同一连接可再登记。最终有两条受控端观察，平台仍待核验。另一项测试让一路两次失去对端反馈，恢复转发后分别在 1,151 和 1,045 ms 解码出画面。健康路和本地录像均有 645 帧。
- 两种模拟聊天室分别撤回一个问题、批准一个回答并撤销授权。本机 gemma4:26b 和中文语音参与，人工批准前两路峰值为 0。YouTube、Twitch 模拟试播批准后，接收端和录像的峰值分别为 14,268、14,238。没有连接真实频道。
- 16 路短测全部在本机解码。另跑 600 秒双路 720p25，本机横竖两端各取得 15,257 帧画面和 28,604 个音频包。各 609 对音画标记的绝对偏差 P95 为 0 ms。两路无重试、漏帧或队列溢出。首分钟后到结束的进程工作集从 143,294,464 变为 143,544,320 字节。更长时段和实际平台仍须复核。
- 同机两个团队、两个房间、四路接收，原监督进程退出后 13.09 秒解码出备用画面，健康路连续收到 953、1,003 个视频包。四路并发发送峰值各为 1。未绑定测试窗口的节点在 9.822 秒接管，只显示备用。真实物理节点仍待验收。
- 常规回归 379 项通过，147 项默认跳过。Windows 及两种 Mac 目标静态检查通过。Windows 免安装版与 MSI 的 11 份文件相同，节点包三个程序相同。十轮合成音频自检无缺口或丢弃。此版本单独验证 Windows，托管原生回归将与后续共享音频修复一起复测。

## 2026-12-26 · 0.2.74 开场声音去向与多路收流

[代码](https://github.com/jihuisoftware/orange-streaming/commit/dfc4af308ed980b70649de8b6b5e4120c1ec1e88) · [Windows 实测](evidence/windows-0.2.74.json) · [声音检查说明](sound-desk.md) · [跨系统构建](https://github.com/jihuisoftware/orange-streaming/actions/runs/51871007235)

- 独立场景和 Windows 旧房间在确认前分别显示推流、录像和监听的开场音源。检查考虑全场静音、推子、路由、媒体音轨、重复素材和当前输出画幅。仅显示形象时仍预载首帧，跳过中文语音检查和主持线程。外部 RTMP 直转保留上游声音。
- 用自带脉冲片段模拟隐藏竖屏视频但保留推流音轨，同时关闭该素材的横屏录像发送。检查阶段未连接目标。两个独立进程收发后，原生解码接收端峰值 4191、录像峰值 0。另测无音轨 MP4、仅展示角色、录制中断恢复和仅录排练后重新确认。用 2D、GLB、VRM 各跑一次脚本和接管，六次停止观测耗时 50–101 毫秒。
- 免安装版媒体进程使用测试图和测试音，交替配置 8 路横屏和 8 路竖屏，轮换四个平台标签及自定义目标。16 个地址全部指向独立的本机 FFmpeg 收流器。约 8.5 秒后发送停止命令，逐个解码 FLV，每路取得 211 帧 H.264 画面和 393 帧 AAC 音频。另测双路故障，健康路连续收到 105 帧，另一路跳过 51 帧后从关键帧恢复。此项只验证本机接收能力，不能用于推断公网带宽、平台权限或长播稳定性。
- 常规回归 376 项通过、146 项默认跳过。Windows 和两个 Apple 目标静态检查通过。最终 MSI 与免安装版的 11 个文件一致，节点包三个程序也逐一相同。安装包解压后执行 720p25 和 1080p30 试录、10 轮音频共享测试。开发机运行中的旧版目录未改动。跨系统原生测试、正式签名、真实设备、双平台四小时试播和物理双机长播单独验收。

### 0.2.74 跨系统音频与房间往返

[Windows 托管任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51871007235/job/160367972555)在安装升级与回退步骤期间失去运行机连接，GitHub 将该任务标为失败。没有足够证据判断安装器本身的结果，未计为通过。自 0.2.77 起将旧版安装包构建与实际升级测试分为两步，便于核对中断位置。

[两种 Mac 的实测数据与失败记录](evidence/macos-0.2.74.json)包含 Windows 导出和回读结果。两台 Mac 均完成开场声音检查，检查阶段连接数为 0，竖屏接收端音频峰值 4,239，横屏录像峰值 0。两端都验证了临时映像写满。固定场景和旧房间经两种 Mac 修改后均可由 Windows 打开，修改后的房间文件摘要相同。

[Intel Mac](https://github.com/jihuisoftware/orange-streaming/actions/runs/51871007235/job/160369280069) 的共享音频初检和第一轮追加检查失败。[Apple 芯片 Mac](https://github.com/jihuisoftware/orange-streaming/actions/runs/51871007235/job/160369280096) 的初检和第一轮追加检查通过，第二轮失败。两台运行机都报告「预览与节目没有共用音频采集实例」。0.2.74 无法从失败报告中分辨是否确实有两个实例。两项任务均按失败保留，后续版本单独复测。

## 2026-12-26 · 0.2.73 Windows 免安装目录与打包隔离

[代码](https://github.com/jihuisoftware/orange-streaming/commit/8d4b7b1f97bfc03bbcd75e9362e905212341b419) · [本机数据](evidence/windows-0.2.73.json) · [托管复验](evidence/native-0.2.73.json) · [打包与验证](release-signing.md#本机打包与版本隔离)

- 0.2.72 打包时发现，开发目录中的桌面程序正在运行，Cargo 可能在主程序链接失败前已经更新部分配套程序。Windows 打包命令现在共用单独的编译目录，执行期间持有同一目标目录的打包锁。免安装版先在临时目录组装和校验，再将整个目录发布为 `target/portable-0.2.73`。
- 开发机保留 0.2.71 的运行窗口。打包前后核对开发目录中的桌面、媒体、角色和团队服务四个程序，内容摘要和最后写入时间均未变化。再次打包同版本被拒绝，既有副本重新校验通过。免安装目录中的 11 个交付文件与 MSI 解包结果逐一相同，节点 ZIP 中的三个程序也与免安装版一致。另测缺失、改动、额外文件、操作中断和离线签名目录校验。未使用正式证书。
- 常规测试 372 项通过，145 项默认跳过。格式检查、Windows 和两种 Mac 目标严格 Clippy 通过。免安装版独立试录平均 25.02 fps，9 个同步脉冲的绝对偏差 P95 为 0 ms。MSI 解包后横竖试录分别解码 253、304 帧，十轮合成音频检查无缺口或丢弃。本机另测仅录像排练、背景场次接回、恢复副本和专用 CA 推流。错误证书未建立 RTMP 应用会话，恢复后竖屏接收 198 帧和 369 个音频包。
- [六项托管任务](https://github.com/jihuisoftware/orange-streaming/actions/runs/51785120077)全部通过。Windows Server 2025 验证免安装版、0.2.62 升级、录制保护、卸载重装、回退与再升级。Intel Mac 和 Apple 芯片 Mac 试录分别为 25.02、24.99 fps，两端均通过临时映像写满、共享音频初检和三轮追加检查。两个架构的固定场景及旧房间均已从 Windows 导入，修改后再由 Windows 打开并核对。
- 使用节点 ZIP 和临时 PostgreSQL，验证两个团队、两间房、四路回环收流。原监督进程退出后 12.84 秒解码出首张备用画面。两路健康接收器分别连续收到 942 和 992 个视频包，四路各自并发发送峰值均为 1。受保护测试窗口失去绑定后，未绑定节点在 9.721 秒接管，只发送静音备用。全部进程位于同一 Windows 主机，不计为跨物理节点 24 小时验收。

## 2026-12-25 · 0.2.72 完整推流地址与独立工作台 RTMPS

[代码](https://github.com/jihuisoftware/orange-streaming/commit/cf97303711c64c832275ca1ce6d02b90aebec622) · [Windows 验收数据](evidence/windows-0.2.72.json) · [目标设置](studio-output.md#确认各路服务器和证书)

- 独立工作台和原有直播房间共用完整地址的遮罩输入、拆分与证书设置。签名参数中的斜线、加号、问号和转义字符原样保留。地址尚未拆分时不能向旧目标推流，取消后保留原配置。独立工作台在确认前列出各路平台、画幅、协议和主机端口。更换主机或端口后必须重新选择专用 CA 或恢复系统信任。
- Windows 解包测试使用本机临时 CA 和带查询串的流名。预检阶段目标连接数为零。服务端使用另一 CA 的证书时，未建立 RTMP 应用会话。换回正确证书后重试一次，建立一个发送连接。原生接收端和独立 FFmpeg 均解码出 720 × 1280 的 194 帧与 361 个 AAC 包，七组音画事件绝对偏差 P95 为 0 ms。脱敏诊断没有流名、签名、主机名和证书原文。另一次多路测试中，错误主机名与错误证书链均未建立应用会话，约 3.05 秒后恢复。
- 根据上轮 Apple 芯片运行机的读数构造 90 ms 送达间隔，原预留在 100 ms 处只能提供 960 个采样点。Mac 30 fps 共享输入现在多预留 20 ms，首次出声可能多等一个节目块。相同构造用例中，混音端连续读出 9,600 点，连同余量核对 14,400 点，无缺块或丢弃。另以 3,840 点预留运行四小时加速时钟模型。未用此模型代替 Mac 原生设备或真实长播验收。
- 常规测试 370 项通过，145 项默认跳过。Windows 和两种 Mac 目标严格 Clippy、格式检查通过。验证本机排练、录像恢复、后台接回、双路切场、外部 RTMP 转推和 25、30 fps 内存监听时钟。十次合成音频检查均核对 96,000 个采样，无缺口或丢弃。
- 检测到旧工作台运行中，使用独立目录完成 Windows 打包，未执行本机安装升级。核对 MSI 11 份文件、节点 ZIP 9 份文件及解包版，横竖试录分别独立解码 252、302 帧。只使用临时测试资料和本机接收端，真实账号授权、观看端与跨设备耐久仍待验证。

### 首轮跨系统复验

[首轮托管检查](https://github.com/jihuisoftware/orange-streaming/actions/runs/51773096154/attempts/1)的 Windows 和 Intel Mac 任务通过。Windows Server 2025 在临时证书测试中只向正确的接收端发送节目，接收 198 帧、369 个音频包。验证了从 0.2.62 升级、回退及再次升级。Intel Mac 试录平均 24.84 fps，首轮和三轮追加音频检查各核对 96,000 点，均无缺口或丢弃。两轮分别等待缓冲空间 15、23 次，均未超时。临时映像写满和固定场景、旧房间往返也已通过。Apple 芯片任务因托管资源不足被取消，缺少其返回文件，首轮整体未通过。[实测数据](evidence/native-0.2.72.json)

[第二次运行](https://github.com/jihuisoftware/orange-streaming/actions/runs/51773096154/attempts/2)分配到 macOS 26.7.3 的 Apple 芯片运行机，完成首轮缺失的检查。试录平均 24.05 fps。共享音频初检和三次追加检查均核对 96,000 点，无缺块和丢弃。最大送达间隔 91.750 ms，等待缓冲空间 46 次，超时零次。两条 Windows → Mac → Windows 路径均已重开修改后的旧房间和场景，房间修改后的文件摘要一致。工作流最终通过。

## 2026-12-24 · 0.2.71 共享音频短时拥塞与恢复

[代码](https://github.com/jihuisoftware/orange-streaming/commit/ca6cf47a4dfa3bfe8b776d44351886c78d17ef3b) · [Windows 验收数据](evidence/windows-0.2.71.json) · [输入统计](sound-desk.md#短时拥塞与丢弃)

- 按 Intel Mac 失败记录的首块读后缓冲 116 ms 和丢弃 160 点，构造六次突发到达。具体包长由测试构造，原现场没有逐包记录。原实现第六次读前丢了 160 个采样。修复后等待一次，没有缺块和丢弃。核对已读与仍在排队的 15,840 个采样，顺序和值完全相符。
- 即将溢出时，单个订阅线程可以暂缓交付已收到的数据包，等待下一次读取，最多等待一次，期限不超过 40 ms。等待期间释放缓冲锁，保留数据原来的到达时间，环形队列仍以 7,680 点为上限。清空后旧数据不能回流。独立测试中，混音端完全停读时按时报告超时并如实计入丢弃的 160 点，其余订阅照常工作。九项订阅测试重复执行 30 轮通过。
- Windows 正常负载下的十轮安装包音频自检，每轮比对 96,000 点，缺口、丢弃、等待和超时均为零。正常负载没有触发等待，等待分支由上面的构造用例验证。25、30 fps 的加速四小时设备时钟模型通过。默认真实播放设备只提交全零静音数据，画面与设备时钟的偏差 P95 为 75.29 ms。
- 临时合成输入在推流与录像之间切换，横竖两个本机接收端各解码 228 帧、425 个音频包。另测设备拒绝、失效和断开时录像继续、私有音轨不混入推流、预览和节目分开监听、录像恢复与重新启用推流。
- 常规测试 367 项通过，144 项默认跳过。Windows、Apple 芯片及 Intel Mac 目标的严格 Clippy 和格式检查通过。Windows MSI 11 个文件和节点包 9 个文件校验通过。横竖试录独立解码 252、302 帧。当前用户下隔离测试从 0.2.70 升至 0.2.71，复验录制中升级和卸载拦截、还原、重装、回退及再升级。测试产品已卸载。安装程序失败时，测试新增固定名称的动作和占用检查状态摘要，不上传完整安装日志。

以上复验没有运行真实摄像头、话筒和公网平台。Mac 的原生运行数据、真实多节点耐久与正式发行另行核对。

### 2026-12-25 跨系统复验

[托管工作流](https://github.com/jihuisoftware/orange-streaming/actions/runs/51765244187)在 Windows 和 Intel Mac 上通过。Windows 从 0.2.62 安装升级、回退和再升级通过。两种 Mac 架构均完成仅录像排练、恢复后收流、临时映像写满、固定场景及旧房间往返。Windows 和 Intel Mac 各三轮追加共享音频检查均通过。

Apple 芯片 Mac 试录为 24.61 fps，音频初检和第一次追加检查通过。第二次追加检查核对到第 4,800 个采样时报告一次缺块，丢弃点数为零。首块读后缓冲 76 ms，最长送达间隔 89.615 ms。没有执行第三次追加检查。这次缺块与此前队列过满丢弃采样的情况分开记录。[实测数据](evidence/native-0.2.71.json)保留本轮失败。

## 2026-12-24 · 0.2.70 试录性能诊断和监听设备启动

[诊断与 Mac 编码改动](https://github.com/jihuisoftware/orange-streaming/commit/5cd4d5ef3d532440ec6db1f917f9e3367976c01b) · [监听修复](https://github.com/jihuisoftware/orange-streaming/commit/1d3ac7ebff2d5f652a21cbc67c7f0e329ecd416b) · [Windows 复验数据](evidence/windows-0.2.70.json)

### 试录与设备时钟

- [本机试录](scene-studio.md#排查试录帧率偏低)新增采样次数、每帧处理时间、处理超时帧数，以及输入和音频、合成和预览、编码和分发三段耗时。按最后一次帧率上报统计，等待下一帧和后台写盘另计。即使未通过，原生检查也会输出已有的数值，缺失项保留为空。七次有效采样、95% 目标帧率和 100 ms 音画绝对偏差 P95 上限均保留。
- Mac 编码器请求 [VideoToolbox 源像素缓冲池](https://developer.apple.com/documentation/videotoolbox/vtcompressionsessiongetpixelbufferpool(_:))。每次取得新缓冲后检查 BGRA 格式、实际宽高、行距和容量，只在请求关键帧时创建强制关键帧参数。共享采样检查增加首块读后缓冲、最高缓冲与最大读取间隔。试录失败不再阻止同包的排练和其他独立检查，但仍阻止正式分发。
- Windows 真实默认播放设备第一次静音复验报「监听数据已过期」。用模拟设备将打开时间延长到 330 ms，原监听流程拒绝了首块。现改为先打开选定的播放设备，再请求当前场次的监听流，收到数据和提交播放前分别检查时间。过期上限仍为 240 ms。模拟测试恢复首块，错误场次、回声冲突和过期数据仍被拒绝。
- 修复后，使用默认播放设备做三轮[静音复验](sound-desk.md#节目监听复验)。画面与设备播放位置偏差 P95 分别为 75.98、74.77、76.15 ms。三轮设备输出峰值都是零。此项验证播放时钟，没有采集麦克风或系统声，也不能证明耳机发声、回声和物理拔插效果。

### Windows 开发包

- 常规测试 361 项通过，144 项默认跳过。两个试录报告专项测试、格式检查、Windows 和两种 Mac 目标严格 Clippy 通过。另测按钮启动和取消试录、仅录像排练、恢复推流、双路切场、音频路由、播放静音以及中断后恢复录像。
- 最终 MSI 解包后，横屏 720p 和竖屏 1080p 平均帧率分别为 25.01 和 30.00 fps。独立解码 252、303 帧。最后一次帧率上报覆盖 234、276 帧，处理峰值为 13.383、20.280 ms，未观测到处理超时。十轮共享音频检查每轮核对 96,000 个采样，无缺口或丢弃，读后缓冲范围 33–96 ms。
- 当前用户下使用临时资料从 0.2.69 升级至 0.2.70，核对录制期间的维护保护、备份还原、重装、回退与再次升级，测试产品已卸载。未签名 MSI 和节点 ZIP 分别核对 11、9 份文件。
- 约 145 秒双路回环中，健康路录得 3,630 个视频包。另一端关闭后重新监听，恢复到首次收到数据耗时 410 ms。人为在第 123 秒后延迟测试音，快速检查与全程检查的音画偏差 P95 分别为 0、160 ms，确认能检出后段偏差。另两次阻断单路传输，恢复到首次解码用时 1,044、1,125 ms。

两项试播均使用合成素材和本机接收端。Windows 未使用真实平台、摄像头或麦克风。两台物理节点、正式安装签名、Mac 设备授权和真人参与的长播仍待验证。

### 首轮跨系统复验

[第一次构建](https://github.com/jihuisoftware/orange-streaming/actions/runs/51399366508)使用监听设备启动修复前的提交。[原生测量](evidence/native-0.2.70.json)显示 Windows 试录平均 25.02 fps。Intel Mac 试录平均 24.81 fps，最近一次帧率上报覆盖 230 帧，17 帧处理超过 40 ms，峰值 78.289 ms。仅录不推、临时映像写满和 Windows 与 Intel Mac 的场景及旧房间往返通过。

Intel Mac 的共享音频自检在核对 8,000 个采样后发现丢弃 160 个采样。首块读后缓冲 116 ms，最高 126 ms，最长读取间隔 34.662 ms，最长送达间隔 60.441 ms。此项未通过，保留失败读数。Apple 芯片任务未获运行机，缺少对应返回文件。

[监听修复后的构建](https://github.com/jihuisoftware/orange-streaming/actions/runs/51409166544)在 Intel Mac 上完成音频自检，核对 96,000 点，缺口和丢弃均为零。试录平均 23.94 fps，12 帧超出单帧预算。Intel Mac 修改的场景与旧房间已在 Windows 重开。Windows 托管机在回退到 0.2.62 后再次升级时返回安装错误 1603，未保留具体失败动作。Apple 芯片任务未分配到运行机。这轮没有整体通过，回退再升级的失败与开发机通过的结果分开记录。

## 2026-12-24 · 0.2.69 仅录像排练与首次开播指南

[代码](https://github.com/jihuisoftware/orange-streaming/commit/48c2d3eb9897ad7354653d0a42250f8233cd71a0) · [Windows 验收数据](evidence/windows-0.2.69.json) · [一页开播指南](../packaging/windows/studio.md#一页开播指南)

### 排练与正式输出

- 「录制与推流」可展开首次开播指南，按顺序检查画面、声音、切场、手动插播和下播。已有目标时点「仅录不推，保留目标」。推流地址和推流码暂存于当前窗口，不进入排练预检或媒体进程。排练结束保持停用。恢复推流设置不会启动输出，必须重新检查并确认。切换模式时清除此前的分段自动删除选择。
- 本机实测用两个独立的回环监听端检查连接。第一个监听端在排练前占用目标端口，直到恢复设置仍未收到连接。重新检查并确认后，媒体程序向第二个房间的本机接流服务发送竖屏节目。接流房间也启用仅录像，另一监听端全程未收到转推。分别检查了两个房间的场次历史。
- 最初接收样本不足四组同步脉冲，无法判断偏差。测试改为等待接收端自己录满 7.4 秒以上，再核对至少五组配对。从 Windows MSI 解包的媒体程序录制横屏排练样片，独立解码 166 帧。恢复目标后录制的横屏节目和接收到的竖屏节目各解码 198 帧、369 个 AAC 包。排练与竖屏收流分别配对 6、7 个同步脉冲，两者绝对偏差 P95 均为 0 ms。

### Windows 开发机

- 常规测试 358 项通过，144 项默认跳过。格式检查、Windows 和两种 Mac 目标的严格 Clippy 通过。检查解包后的 Windows 操作指南与仓库文件一致。打开紧凑布局，采集测试程序自己的 1134 × 905 场景制作窗口，核对预览、指南入口和输出设置。测试使用临时资料，关闭窗口后检查退出码。尚未由首次使用者独立按手册验收。
- 复验独立录像、双路启停、暂停、滚动保留、恢复副本、外部 RTMP 重连、后台接回。使用合成中文音色执行 2D、GLB、VRM 的节目单插播与真人接管，各解码 402、411、406 帧。每个角色的六个静音区间峰值均为零。
- MSI 核对 11 个文件，节点 ZIP 核对 9 个文件，十轮音频自检均无节目缺口或丢弃。Windows 当前用户下验证 0.2.68 升至 0.2.69，录制期间阻止升级和卸载，停止后验证升级、备份、还原、重装、回退与再升级。已卸载测试产品。使用未签名内测包。
- 两个本机房间同时录制和输出四路 RTMP，分别测试常规隔离及草稿损坏后的应急遮挡与结束。另测预载素材，允许切场前不进入节目。未使用的预载在首次观察后 60.528 秒清除。

[本版跨系统复验](https://github.com/jihuisoftware/orange-streaming/actions/runs/51379614617)继续使用 Intel Mac 的 macOS 15，将 Apple 芯片任务改到 [GitHub 提供的 macOS 26 运行机](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)，覆盖另一代系统。上一版两次未获 Apple 芯片运行机的记录见[0.2.68 样本](evidence/native-0.2.68.json)。仍需单独执行真实设备、平台、长播与正式发行验收。

首轮[托管数据](evidence/native-0.2.69.json)中，Windows Server 2025 验证了仅录不推、恢复后一次连接、193 帧竖屏收流和安装升级。Intel Mac 的音频自检通过，Windows 发出的场景和旧房间经 Intel Mac 修改后也成功返回。随后 Intel Mac 的十秒节目试录未达到帧率检查要求。该项要求至少七个有效样本且平均帧率达到目标的 95%，本次日志没有保留具体均值或样本数。后续的 Mac 录像排练和临时磁盘映像检查没有运行。Apple 芯片任务未获运行机，工作流未通过。

[同一提交第二次运行](https://github.com/jihuisoftware/orange-streaming/actions/runs/51379614617/attempts/2)中，Intel Mac 合成试录平均 24.70 fps，九次同步配对，绝对偏差 P95 为 0 ms。仅录像排练未连接暂存的目标，恢复后竖屏接收 192 帧、360 个音频包。独立音频共享自检在核对 3,200 个采样后发现丢弃 160 个采样，未通过。临时满盘检查未运行。Apple 芯片任务仍被取消。两轮结果分开保留，不合并判定为通过。

## 2026-12-23 · Windows 0.2.68 逐次连接核对发送量与观看结果

[代码](https://github.com/jihuisoftware/orange-streaming/commit/c4bd72b57c0554650a6924a4bb0f4c716f304958) · [Windows 样本](evidence/windows-0.2.68.json) · [工作台使用说明](studio-output.md#重连后核对观看结果)

- 新增按场次、目标和发送连接查看首次上报、末次进度、关闭时间和实际发送字节。历史列表显示每个目标最近 200 次连接。汇总与脱敏导出覆盖所有已记录连接。平台播放器与受控接收端各自保留最新结果。观测请求重复提交不会覆盖后来的检查。未发出媒体的连接不计入发送次数。
- 在自动测试中移除中间的连接事件，保留 201 次连接的末次字节数，并重复提交一条旧连接的结束记录。原有统计只计入 72 字节，按连接累计后为 2,082 字节，与逐分钟总量一致。另核对不同目标使用相同连接号码不会串用结果。
- Windows 工作台使用从 MSI 解包的媒体程序。横屏维持一个连接，竖屏停用后重新启用，共两个连接。首次竖屏连接有一条测试程序登记的受控收流记录，第二次连接没有沿用该结果，三个连接的平台观看结果均为待核验。另复验后台接回、录像恢复与外部转推重连。
- 约 145 秒的本机双路试播中，健康路 3,630 个视频包，故障路两次重试。故障路总发送量 4,772,269 字节，健康路 4,786,333 字节，分别与三分钟明细和逐次连接统计一致。第 123 秒后人为将提示音延迟 160 ms，快速检查 P95 为 0 ms，全程检查 P95 为 160 ms，成功检出后段偏差。这是故障检测用例，不能计为整场同步通过。
- 另一次测试两次阻断同一路的流量。恢复转发后分别在 1,123 和 1,107 ms 解码出新画面。健康路连续解码 597 帧。使用临时证书的本机 RTMPS 测试约 3.15 秒恢复，错误的主机名和证书链均未建立应用会话。
- 常规测试 357 项通过、143 项默认跳过，专项测试另计。格式检查及 Windows、两个 Mac 目标严格 Clippy 通过。MSI 11 份文件和节点包 9 份文件校验通过。解包后试录横屏 252 帧、竖屏 302 帧，各九次同步脉冲配对的绝对偏差 P95 为 0 ms。十轮共享音频自检通过。使用隔离资料验证 0.2.67 到 0.2.68 的录制中升级与卸载保护、升级、备份还原、重装、回退和再升级。已卸载测试产品。

[本版原生工作流](https://github.com/jihuisoftware/orange-streaming/actions/runs/51358826001)的 Windows 构建、安装与升级、Intel Mac 应用试录、临时映像写满测试及旧房间与场景往返通过。Apple 芯片任务和一次定向重试均未获得托管运行机，缺少该架构的返回文件，工作流整体未通过。[原生数据](evidence/native-0.2.68.json)只覆盖合成信号与本机接收端，不能证明实体设备、真实平台和双物理节点长播通过。

## 2026-12-23 · Windows 0.2.67 录像切段保护和团队接管

[代码](https://github.com/jihuisoftware/orange-streaming/commit/ae8f8fe106e60d51b828cf95e9775d451cfda8c0) · [Windows 复验数据](evidence/windows-0.2.67.json) · [分段故障复验步骤](endurance.md#mp4-分段收尾失败)

### 录像与恢复

- 复现了新关键帧损坏、旧段迟到的音频包损坏、开启下一段失败时误删更早的完整分段。原实现遇到错误会直接退出，另一个文件里尚未写出的片段也随之丢失。现在会在故障时停止自动删除，对两个文件分别收尾，保留最初的故障原因。测试还覆盖文件头或索引部分写入、暂停和结束录制。
- Windows 测试仅锁住第二段 MP4 的时长字段。旧程序在第二段收尾失败后把第三段也留为未完成。最初的修复写出了第三段的索引，但缺失音轨，Windows 无法打开。改为先交付新段的首个音频包。使用本次 MSI 中的媒体程序再次测试，第二段另存恢复副本并解码 125 帧，原件未变。第三段只有 2 帧和 1 个 AAC 包，原生回放成功。改录竖屏后解码 186 帧。
- 同次横竖两路回环各解码 461 帧，各配对 17 个音画脉冲，绝对偏差 P95 均为 0 ms，无重试、跳帧或积压丢包。另测真实预留保护和六次录制故障注入，后者的两个 FFmpeg 接收端各收到 616 帧。文件锁、预留触发和模拟磁盘满分别测试，不代表 Windows 物理磁盘已写满。

### Windows 工作台与节点

- 常规测试 356 项通过、143 项默认跳过。格式检查、Windows 及两种 Mac 目标的严格 Clippy 通过。专项复查 MP4、FLV、保留规则、强制中止测试进程后的恢复副本、外部 RTMP 传入的 B 帧和 44.1 kHz 立体声。工作台的五项复验包含停录与另录以及异常退出后的恢复，恢复副本解码 50 帧和 91 个音频包。
- 使用测试程序自己的色块窗口完成七项采集复验，另测四种转场。隐藏受保护窗口后，默认备用和循环视频备用分别在 73、110 ms 后被检测到。横竖屏、录像和监听的备用期均确认静音，窗口恢复后需要人工操作才能返回。
- 用合成普通话测试三类主持人的节目单、插播、真人接管和打断。2D、GLB、VRM 分别解码 410、402、403 帧，六个指定静音区间的峰值分别为零。
- 从节点 ZIP 启动团队服务，配合临时 PostgreSQL 做两轮本机演练，覆盖成员撤权、场景切换、旧节点失效、账单复核和两团队四路接管。各轮从原监督进程退出到解码首张备用画面分别为 12.91、12.60 秒。第一轮四路各自的并发发送峰值均为 1，两条健康路各保持一个连接，分别连续收到 941 和 991 个视频包。第二轮加入工作台面板和测试窗口绑定，未绑定逻辑节点接管耗时 9.802 秒，只发送静音备用。以上均在一台 Windows 主机上完成。
- 核对 MSI 11 份文件、节点 ZIP 9 份文件。解包后独立解码横屏 251 帧和竖屏 301 帧，十轮音频自检无缺口或丢弃。隔离资料验证 0.2.66 至 0.2.67 的录制期间升级和卸载保护、停止录制后的升级、备份还原、重装、回退与再升级。已卸载测试产品，内测包未正式签名。

### 上一版跨系统复验

[0.2.66 托管记录](evidence/native-0.2.66.json)中，Windows 实装验证和 Intel Mac 场景、旧房间往返通过。Apple 芯片任务因托管资源不足未获得运行机，缺少返回文件。Intel Mac 完成试录，但创建写满测试映像失败。0.2.67 按 [hdiutil 手册](https://manp.gs/mac/1/hdiutil)改用空白可写 UDIF 映像、无分区表布局，保留系统报错。

### 0.2.67 原生构建与双系统往返

[六项托管检查](https://github.com/jihuisoftware/orange-streaming/actions/runs/51341108251)通过。[运行数据与场景摘要](evidence/native-0.2.67.json)按同一提交核对。以下均使用合成信号和本机接收端。

- [Windows Server 2025](https://github.com/jihuisoftware/orange-streaming/actions/runs/51341108251/job/158612316125) 使用安装包从 0.2.62 升到 0.2.67，验证录制保护、回退和再次升级。MP4 时长字段锁定测试成功恢复 125 帧。横竖屏各解码 461 帧，单独的预留保护测试各解码 411 帧。
- [Apple 芯片](https://github.com/jihuisoftware/orange-streaming/actions/runs/51341108251/job/158615692512)和 [Intel Mac](https://github.com/jihuisoftware/orange-streaming/actions/runs/51341108251/job/158615692557) 都使用 macOS 15.8.3。两端分别创建 96 MiB HFS+ 临时映像，填充文件写到 97,517,568 字节时收到系统 `ENOSPC`。录像线程报告预留保护，换目录后恢复。两端均核对三个完成分段，Apple 芯片横竖各解码 386 帧，Intel 横竖各解码 410 帧，零重试，配对音画绝对偏差 P95 均为 0 ms。测试完成后卸载临时映像。没有写满宿主系统盘。
- 两条 Windows → Mac → Windows 路径均重新打开固定场景与旧房间。核对四个场景、两张图片、一份媒体和一个角色包，比较开场词、文字、竖屏相机裁剪和横屏角色位置。两种 Mac 架构修改后的房间包摘要一致。自定义素材、真实设备绑定、授权平台和正式签名发行仍待验证。

## 2026-12-23 · Windows 0.2.66 推流中换目录和录像故障隔离

[本次代码](https://github.com/jihuisoftware/orange-streaming/commit/undefined)在独立工作台增加停录确认、重新选择录像目录与格式、异步试写和重新开录。确认与场次、录像序号和设置绑定，30 秒后过期。每次重新设置时默认关闭自动删除。[使用步骤](studio-output.md#推流中更换录像目录) · [复验步骤](endurance.md#实际剩余空间与双路收流) · [Windows 记录](evidence/windows-0.2.66.json)

- 在 Windows 临时目录用 32 MiB 文件触发本次录像的预留保护，未写满系统盘。原录像停止，换目录后按竖屏恢复。本机横竖两路接收各解码 411 帧、768 个音频包，连接未变，重试和跳帧均为零。两路各配对 15 个同步脉冲，恢复录像配对 6 个，绝对偏差 P95 均为 0 ms。复查三个已完成分段。
- 双路工作台测试实际点击停录、取消、重新确认、目录检查与开录。另测后台接回、损坏草稿应急下播、预载切场、外部 RTMP 重连和录像恢复。两房间四路回环中关闭一个房间的媒体进程，另一房间连续收到 158 个视频包，故障房间恢复。测试均在同一台主机执行。
- Windows 常规测试 352 项通过，142 项默认跳过，专项测试另计。格式检查、Windows 和两个 Mac 目标的严格 Clippy 通过。Windows 安装包 11 份文件和节点包 9 份文件核对通过。解包后独立解码横竖屏试录 251 和 302 帧。10 轮共享音频自检每轮核对 96,000 个节目采样，未发现缺口或丢弃。
- 当前用户下使用隔离测试资料从 0.2.65 升级至 0.2.66，录制期间升级和卸载均被拦截，录像继续增长。停播后升级、备份还原、卸载重装、回退和再次升级通过，测试产品已卸载。安装包未正式签名。
- 2D、GLB 和 VRM 的中文合成音节目均完成真人接管、返回和打断演练。分别解码 402、404、403 帧，各六个静音区间的峰值均为零。真实话筒、获授权平台、物理双节点和正式发行仍待验。

[本版原生构建与跨系统复验](https://github.com/jihuisoftware/orange-streaming/actions/runs/51331572402)单独核对。以上数据仅来自 Windows 开发机。

## 2026-12-23 · Windows 0.2.65 和 Mac 原生构建验证

[本次代码](https://github.com/jihuisoftware/orange-streaming/commit/b0541cba32598343a1ff7cf14aa180247be370bc)统一了音频自检与场景节目的混音时钟，切换输入时沿用同一时钟。Mac 的合成音频发生器按 [Mach 绝对时间](https://developer.apple.com/library/archive/technotes/tn2169/_index.html)每 10 ms 提交 480 个采样。真实输入和自检共用的音频线程与转发进程采用[系统线程服务质量接口](https://raw.githubusercontent.com/apple-oss-distributions/libpthread/main/include/pthread/qos.h)，系统可拒绝调度请求。Mac 共享输入增加 20 ms 起播预留，仍保留 160 ms 上限。测试继续逐点核对两个输出并要求无缺口。另增加音频送达间隔统计，回放电平表按媒体时间显示最近 200 ms 的峰值，避免连续处理多个画面时覆盖短促提示音。

### 复验中发现和修正的问题

- 0.2.64 已在 Windows 与两种 Mac 架构间完成场景和旧房间往返。同期 [Windows 旧版窗口退出和两端 Mac 音频检查失败](https://github.com/jihuisoftware/orange-streaming/actions/runs/50704670661)。两台 Mac 的混音循环最大迟到分别为 151,398 和 98,428 微秒。
- 首轮 0.2.65 [Intel 模拟摄像头检查超时，Apple 芯片共享音频出现缺口，Windows 安装测试等待预览窗口空闲超时](https://github.com/jihuisoftware/orange-streaming/actions/runs/51243771195)。测试改成先完成套接字监听再连接，正常静态画面持续报告存活，显式中断仍检查旧画面清除。安装演练改成核对测试进程的窗口响应，避免持续绘制期间误判。
- 随后两轮中，[Intel 共享音频](https://github.com/jihuisoftware/orange-streaming/actions/runs/51252609923)和 [Apple 芯片回放短脉冲](https://github.com/jihuisoftware/orange-streaming/actions/runs/51259975048)分别暴露问题。调整后回放检查要求在定位后的初始峰值已经过期时观测到新脉冲，仍须在第 5 秒之前通过。完整记录见[原生运行与往返数据](evidence/native-0.2.65.json)。

### Windows 开发机

- 常规测试 350 项通过，141 项默认跳过。Windows 与 Mac 两种架构的严格 Clippy、格式检查通过。另测 25 和 30 fps、三种缓冲预留量、五种快慢时钟组合的四小时加速模型。两分钟合成脉冲测试每组有 120 次配对，四组音画绝对偏差 P95 最大 414 个采样点（8.625 ms）。
- 在隔离用户资料中从 0.2.64 升级至 0.2.65，复验阻止录制中升级和卸载、停播后升级、备份、还原、卸载重装、回退和再次升级。试验产品已卸载。另测三种角色的普通话节目、真人接管和打断，分别解码 406、402、408 帧，各六个静音检查区间的峰值均为零。应急下播测试首次混用了前序用例的房间历史，改用独立目录后两房间四路回环验证通过。
- 最终开发包核对 11 份安装文件、内嵌检查 DLL 与节点 ZIP 的 9 份文件。MSI 解包后十次音频自检每次核对 96,000 个采样，均无缺口和丢弃。横竖屏试录分别独立解码 252、302 帧，各 9 次配对的绝对偏差 P95 为 0 ms。录像转存前后逐包比对 194 个视频包和 361 个音频包，另重复四次回放定位、重播和释放检查。
- 本机未签名 MSI 的 SHA-256 为 `51510a47539cc306f5ab3a83250852789206f399d3d8b42097ab1b48e514da3d`，节点 ZIP 为 `b8e4a193ad21f38361c962b30c06af5db8caa892dc4e13a0e462ce018a348acf`。位于 `target/installer`。

### Windows 与两种 Mac 架构

[最终原生验证](https://github.com/jihuisoftware/orange-streaming/actions/runs/51296969646)的六个任务全部通过。代码与本机交付包相同，后两次提交仅调整持续集成和样例传递。下表是 GitHub 托管虚拟机上的 720p25 合成节目，没有接入设备或平台。三个环境各有 9 次闪帧与提示音配对，内置检测器报告的音画偏差绝对值 P95 均为 0 ms。

| 环境 | 时长 | 平均帧率 | 预览次数 | 检查范围 |
|---|---:|---:|---:|---|
| [Windows Server 2025 x64](https://github.com/jihuisoftware/orange-streaming/actions/runs/51296969646/job/158462048950) | 10,000 ms | 25.06 | 51 | 全新虚拟机实装、录制期间阻止升级与卸载、资料还原、回退及再次升级 |
| [macOS 15.8.3 Apple 芯片](https://github.com/jihuisoftware/orange-streaming/actions/runs/51296969646/job/158465709218) | 10,090 ms | 24.99 | 44 | 临时签名、应用打包、共享音频、场景和房间编辑、录像回放 |
| [macOS 15.8.3 Intel](https://github.com/jihuisoftware/orange-streaming/actions/runs/51296969646/job/158465708882) | 10,090 ms | 25.01 | 49 | 临时签名、应用打包、共享音频、场景和房间编辑、录像回放 |

Windows 托管测试的旧版基线为 0.2.62。旧版窗口使用经摘要核验的临时 Mesa 软件 OpenGL 库。当前版直接运行，交付包不包含该库。两个 Mac 任务各核对 96,000 个共享音频采样，均无缺口和丢弃。最长送达间隔分别为 85.636 和 83.554 ms。Intel 的最低剩余缓冲仅 10 ms，真实设备负载与长期稳定性仍需验证。

### 场景和旧房间迁移

前两次工作流中，额外的 Apple 芯片编辑任务多次没有分配到机器。现在同一 Mac 运行器执行打包和编辑，两条回传路径各自在 Windows 检查，减少了对第二台 Mac 的依赖。[Apple 芯片回传](https://github.com/jihuisoftware/orange-streaming/actions/runs/51296969646/job/158484304712)和 [Intel 回传](https://github.com/jihuisoftware/orange-streaming/actions/runs/51296969646/job/158484304727)均通过。各自检查三阶段共 24 张预览、4 个场景的旧房间、图片、媒体原件和角色。核对中文开场词与文字修改、横屏角色位置、竖屏裁剪、摄像头占位及音色重新绑定。两种架构返回的场景包摘要一致，房间包摘要也一致。仓库保留数值与测试入口，传递用的公开固定样例由 GitHub 临时保留一天。

下一步需在目标硬件连接摄像头、麦克风和系统声音，继续验证权限、热插拔、回声和长期漂移。双授权平台 4 小时观看、真实评论选答、双物理节点四路 24 小时、正式签名及 Mac 公证仍待验收。

## 2026-12-21 · Windows 0.2.63 内测 · 保护正在播出的安装目录

Windows x64 MSI 新增使用中检查。检查已登记目录与本次目标目录中工作台、媒体进程、角色进程和团队服务的占用情况。有占用或无法核实就停止安装操作，提示结束输出后重试。检查 DLL 随 MSI 内嵌，已纳入组件清单、签名暂存和解包核验。[操作指南](../packaging/windows/studio.md#安装程序提示正在使用) · [范围与复验](release-signing.md#使用中的安装目录)

### 实际安装与录制

当前 Windows 用户，无既有安装。两个未签名内测包分别为 0.2.62 和 0.2.63。使用含中文和空格的临时安装目录与合成用户资料。以下两次操作均由 Windows Installer 实际执行，并在日志核对到 `OrangeInstallGuard busy` 和返回码 1603。安装版本和原媒体进程保持不变。表中三次大小分别在提交安装请求前、收到拒绝后及继续录制期间读取，收尾后另用 FFmpeg 解码和 FFprobe 逐包核对。

| 操作 | 保留的版本 | 录像大小变化（字节） | 视频帧 | 音频包 |
|---|---|---|---:|---:|
| 录制时尝试升级 | 0.2.62 | 33,307 → 53,321 → 87,836 | 64 | 118 |
| 录制时尝试卸载 | 0.2.63 | 33,307 → 46,108 → 80,623 | 58 | 106 |

两份 MP4 都完整解码。以首包为起点，25 fps 图像时间戳的最大偏差为 0，48 kHz AAC 每包 1,024 个采样的最大时间戳偏差小于 0.001 ms。没有连接平台或使用摄像头与音频设备。

停止录制后成功升级。使用安装后的程序备份、验证、拒绝覆盖和还原。卸载重装新版后，另做卸载回退至旧版、再次升级和最终卸载。各阶段核对启动、开始菜单、程序文件、中文开场词、场景素材、独立主持人草稿、角色包和测试用的 DPAPI 身份信息。最终未留下产品注册、安装设置、临时安装目录和快捷方式。另用测试进程副本逐一验证四个文件名。沙箱内系统占用查询不可用，在本机临时目录重测通过。

### 构建与回归

- MSI 执行表检查顺序号为 1399，位于目录解析之后、文件验证和旧版本移除之前。内嵌 DLL 的 140,800 字节与构建输出相同。11 个安装文件与节点 ZIP 中 9 个文件通过核验。离线目录签名流程演练通过，未使用正式证书。解包试录横竖屏独立解码 251、301 帧，分别 9 组音画配对的绝对偏差 P95 均为 0 ms。
- 常规测试 347 项通过，默认跳过 141 项。格式、Windows 及 Mac 双架构相关包严格 Clippy 通过。独立工作台 9 个文件共解码 1,583 帧。预载素材、后台接回、双房间应急遮挡、外部转推、旧房间、原生编码和同机 24 张移交预览通过。
- 本机未签名产物位于 `target/installer`。MSI 的 SHA-256 为 `7f3c865d511a30c79897cf5ecc2c731e869fbde22928170b7eb3bc8add4ca4fb`，节点 ZIP 为 `9e497147e738056392071c3c289bee2ad93d96e14d8ca8cc33efaa58bf503dd6`。检查是安装前的瞬时观察，仍需维护窗口。干净系统实装、正式签名、真实设备与平台、Mac 实机和物理节点耐久仍见[待验清单](release-status.md)。

## 2026-12-21 · Windows 0.2.62 内测 · 提前预载下一场景

独立工作台新增「预载预览素材」和「取消预载」。媒体进程保留一份待切画面，提前完成图文排版、媒体首帧解码与角色准备。预载不会切场、推进新媒体时钟或额外打开采集设备。点击「切到预览」或按 F9 后重新核对场次、场景、采集绑定、备用状态和预载编号，再接入设备并检查角色画面。未使用预载时仍可直接切场。[操作说明与测试命令](studio-output.md#预载下一场景)

### Windows 切场验证

- 预载缺少图片的场景失败，原节目保持不变。另验主动取消、过期请求、备用状态变化、相同编号的迟到结果、预览修改、重新绑定和重复提交。使用测试源完成 60 秒实时时限测试。首次读数还剩 59,769 ms，60,741 ms 后观察到预载释放，场次和录像编号未变，过期切换被拒绝。
- 先在双画幅回环中预载第二场景。当前预览与预载内容不匹配、快捷键被禁用时，按 F9 均未切换。恢复原预览后按 F9，以 600 ms 交叉淡化完成转场，版本只增加一次。30 fps 测试中横竖屏与本机录像均复核了遮挡、恢复和转场，健康推流连接未变，跳帧计数为零。
- 使用内置 2D、GLB、VRM 形象，三次预载请求分别耗时 52、37、129 ms。预载后至少等待 700 ms，节目单保持在起点，没有提前播报。切入后验证角色渲染、后台接回、真人接管、插播和打断。三份录像分别解码 403、397、408 帧，静音检查通过。这些计时来自本机单次请求，不代表平台播放延迟。
- 另验转入后台时释放预载、双房间故障恢复、外部 RTMP 重接、旧房间、滚动录像和 24 张同机移交预览。独立工作台常规回归 9 个文件共解码 1,582 帧。异常中断后恢复 50 帧及 91 个音频包。

### 交付与限制

使用 MSI 解包的媒体进程、打包的图文视频和 2D 角色复验。预载请求耗时 80 ms。待切素材静置至少 1.5 秒后，切换请求在 24 ms 内收到接受回执。独立解码 176 帧视频与 328 个音频包，逐包核对时间戳。第 46 帧进入备用，第 50 帧恢复，第 101 帧切入预载场景，与节目记录的 193,920 个采样一致。重复提交没有第二次切换。时间为本次样本，接受回执与实际切入分别检查。

常规测试通过 345 项，默认跳过 140 项。格式、Windows 及 Mac 双架构相关包严格 Clippy、Mac 脚本语法检查通过。MSI 内 11 个文件、节点 ZIP 内 9 个文件核验通过。解包试录横竖屏分别解码 252、302 帧，每组 9 次配对的音画偏差 P95 均为 0 ms。

未签名产物位于 `target/installer`。MSI 的 SHA-256 为 `2493abc20b428e003552e2060a66efa4363ac5c777854f3ca22fc8add02089f2`，节点 ZIP 为 `0d7af0eda63e7d8e9fc6fb91d580ead72fda1475163180e6e16a1c57ec515f24`。预载不保证设备切换耗时，物理摄像头、发布硬件内存压力、真实平台、Mac 原生和其他[正式验收](release-status.md)仍待验证。

## 2026-12-21 · Windows 0.2.61 内测 · 独立房间的应急遮挡与下播

资料管理新增「管理后台播出」。即使独立房间的草稿无法打开，也能在同一用户下查看已授权的场次、发送进度、录像和采集类型。管理页无需打开草稿或接回节目。操作前重新核对场次、房间、进程持有的锁和本机控制连接。紧急遮挡等待静音备用生效，下播需要二次确认，媒体进程释放场次后再核对结束原因。已接回的原工作台也能识别这次正常下播。[使用与复验](studio-output.md#草稿无法打开时管理后台播出)

### Windows 故障演练

- 两个本机独立房间各开横竖屏两路 RTMP 回环和一份 MP4。使用损坏的第一间测试草稿，从资料管理页执行取消下播、退出管理页、重新打开、遮挡和确认下播。核对草稿字节未改、只有一次转后台记录、未触发接回，管理页未显示控制口令、平台测试码或本机地址。
- 第一间的三份输出各解码 150 帧视频和 279 个音频包，末尾 30 帧为备用画面。以每端去掉四帧后的遮挡区间测量，单声道 48 kHz PCM 峰值均为 0，整段峰值为 4163。第二间三份输出各解码 139 帧视频和 258 个音频包，始终为绿色静音测试源。六份输出逐包核对时间戳，两间各自只有一份完整录像，没有重连或画面串入。
- 外部 RTMP 两轮验证先后使用 640 × 360、25 fps 和 360 × 640、30 fps。录像、两路转推逐包比对负载。接回后管理页没有遮挡按钮。正常下播后，原工作台识别到同一场次已结束，接流端口可重新绑定。
- 另验失效场次、错误房间、备用版本变化、过期或损坏的连接文件和资料还原互斥。常规工作台 9 个文件共解码 1,551 帧。异常中断后恢复 50 帧和 91 个音频包。旧房间、独立后台交接、正常双房间、原生编码及同机 24 张移交预览通过。

### 交付与限制

工作区常规测试通过 342 项，默认跳过 138 项。格式、Windows 及 Mac 双架构严格 Clippy 和 Mac 构建脚本语法检查通过。核对 MSI 内 11 个文件、节点 ZIP 内 9 个文件。解包试录后横竖屏独立解码 252、302 帧，各 9 次音画配对的偏差 P95 均为 0 ms。隔离用户目录中启动资料管理窗口，验证还原中断保护、读取 0.2.60 备份、拒绝覆盖及损坏备份，完成含 4 个场景、媒体和角色的资料往返。

本机未签名产物位于 `target/installer`。MSI 的 SHA-256 为 `5aaaeaf935ea9ffb9ec7d6962033779d6773d4f709ebcbbd5bd28c97035b4706`，节点 ZIP 为 `a8c3e4b483f036342b3c07e3469d53e5347e7206e08ec02701a5ca98ee240af2`。管理页需要可读的本机临时连接文件和可响应的媒体进程。连接文件丢失时不能凭空列表判断已下播。真实设备、授权平台、正式安装升级、物理多节点和 Mac 原生验证仍见[待验清单](release-status.md)。

## 2026-12-21 · Windows 0.2.60 内测 · 关闭独立工作台后继续播出

独立工作台关闭时默认结束本场。使用者可明确授权媒体进程继续采集和输出。重开同一房间会核对草稿锁、场次租约、回环地址和管理凭据，接入原进程。后台保留节目单、录制和推流，断开桌面监听与评论连接。场次记录可追溯交接。临时连接文件使用 Windows 当前用户 DPAPI 保护，不含平台推流码或本场接流码。未选择后台继续时，控制管道意外关闭仍停止输出。[操作、限制与复验](studio-output.md#后台继续和接回)

### Windows 交接验证

- 以 MSI 解包的媒体进程、独立的工作台测试进程及本机 FFmpeg 接收器复验。用界面事件验证未勾选时无法转入后台、取消后再次关闭需要重新确认。原控制进程退出后等待两秒，接回两次，场次、录像编号和 RTMP 连接保持不变。检查横竖屏监看、其他房间无法接入、四条交接记录、诊断脱敏和正常下播后清理临时文件。
- 横屏 1280 × 720 发送和竖屏 720 × 1280 MP4 录像各解码 151 个 H.264 视频包和 281 个 AAC 音频包。两端视频首末包时间差均为 6.000 秒，音频为 5.973 秒。逐包时间戳连续，录像仅一段。外部 RTMP 断开后转入后台再接回，原接流地址和接流码仍有效。横屏 25 帧与竖屏 30 帧的两轮本地录像和各两路转推均逐包核对了原始负载。
- 2D、GLB、VRM 依次在中文商品节目播放时转入后台再接回，角色渲染进程、场次和录像编号不变，节目位置继续前进。接回后复验真人接管、恢复、插播和打断。三段录像分别解码 389、388、386 帧，接管和打断的静音检查均通过。沙箱内系统语音合成失败，使用原生 Windows 合成环境在隔离的测试目录重跑通过。
- 另测两房间四路本机输出、旧房间重连、未授权时控制端退出、临时文件被替换或损坏、遗留场次清理、原生编码及同机 24 张移交预览。独立窗口常规回归的 9 个媒体文件共解码 1,584 帧，意外中断后恢复 50 帧和 91 个音频包。

### 交付与限制

常规测试通过 339 项，默认跳过 136 项。格式与 Windows、Mac 双架构严格 Clippy 通过。MSI 内 11 个文件、节点 ZIP 内 9 个文件核验通过。解包后横竖屏试录分别独立解码 251、302 帧，两组各 9 次配对的音画偏差 P95 均为 0 ms。

本机未签名产物位于 `target/installer`。MSI 的 SHA-256 为 `390f4ff7828f138c239591c9625ac8d51bcc41bbd0adb045e1787b5d32774742`，节点 ZIP 为 `5691b0e791187474eb7603e55d823859e9e26bef58ab18982631e12a5303c78f`。交接试验仅覆盖本机测试媒体与回环，未核验真实设备持续采集、平台观看端、Mac 实机、正式签名安装或跨机长播。[待验清单](release-status.md)

## 2026-12-21 · Windows 0.2.59 内测 · 视频来源统计和中断复盘

摄像头、窗口与显示器图层在预览和节目端分别统计取到的帧、更新率、首次可用时间、中断、恢复、尺寸与采集实例变化。可复制不含画面、窗口标题和设备标识的统计。场次复盘按切入起点和图层取最后一条累计记录。分钟更新不重复相加，频繁切换状态会合并。未结束或缺失数据有提示。[口径与复验](native-capture.md#采集统计与复盘) · [观测明细](evidence/windows-0.2.59-inputs.json)

### Windows 原生窗口验证

Windows 10.0.26300.0 x64，Intel Core Ultra 5 135H。7 项 Windows 采集集成测试均通过。仅采集测试进程创建的指定窗口。以下数值使用本地测试画面和接收器，摄像头未开启。

- 改色、缩放、隐藏、还原、关闭和切场共解码 142 帧连续录像。场次记录分成两段。第二段观察到 9 次尺寸变化、10 次中断和 9 次恢复，最后一次关闭后保持不可用。最长观测中断 609 ms，频繁变化合并 11 次，结束汇总仍包含全部观测次数。调整尺寸也会导致暂时缺帧。
- 整场保护试验分别使用内置暂停画面和自定义静音循环。隐藏至观测遮挡分别为 75、73 ms。两组恢复画面后均保持遮挡，等待手动恢复。对应的横屏、竖屏和本地录像各解码 136、210 帧，遮挡中段音频峰值均为 0。两组诊断均保留开始、中断、恢复与结束，未记录测试窗口类名和备用标题。
- 同一窗口复用到两个图层，其中一路延迟 400 ms。25 和 30 fps 实测分别相差 10、12 帧。两路采集统计一致，丢失来源时同帧停止显示，延迟缓冲未掩盖中断。
- 自动化测试另验静止帧、摄像头模拟中断及更换绑定、旧帧释放、采集统计复制、未知字段过滤和 202 段历史汇总。缺失的结束记录及不可读记录分别标识，不把相同的累计值重复计入。

### 交付与限制

工作区常规测试通过 336 项，默认跳过 135 项。格式及 Windows、Mac 两架构相关包严格 Clippy 通过。MSI 内 11 个文件和节点 ZIP 内 9 个文件核验通过。解包程序横竖屏试录分别独立解码 252、302 帧，各 9 次配对的音画偏差 P95 均为 0 ms。独立工作台另外 9 个文件解码 1,557 帧，意外中断后恢复 50 帧及 91 个音频包。旧房间、外部 RTMP、双房间隔离、原生编码和同机 24 张移交预览回归通过。

本机未签名产物位于 `target/installer`。MSI 的 SHA-256 为 `13ec931a6548f6003971c32aefc42390ebdc1ce3c1d055641ecdce3ee23de378`，节点 ZIP 为 `88f577d8fe34ca874839e4ec9be7c03e2317f31e348e95e3cf413a59ad00acac`。实机摄像头与多屏拔插、物理音频链路、Mac 真机和其他[放行要求](release-status.md)仍待验。

## 2026-12-21 · Windows 0.2.58 内测 · 制作预览和播出中控并排显示

独立工作台的录制与推流设置移到可调宽度的右栏。左侧预览和右侧节目控制可分别滚动。窄编辑区将添加来源合并到一个菜单，画布和图层属性之间可以直接跳转。转场操作移至节目监看下方。调音台和虚拟主持设置可单独移动。顶栏显示有效的发送进度、已停用目标及录像状态，结束确认也在顶栏操作。[使用说明](studio-output.md#工作台布局)

### 窗口、录制与推流

- Windows x64 10.0.26300.0，Intel Core Ultra 5 135H。真实程序分别采集自身的普通输出、较窄窗口、视频播放和模拟混音窗口。较窄窗口截图尺寸为 1,134 × 905，其他三组为 1,402 × 964。视频标记从横坐标 322 移至 602。另用界面自动化在 720 × 530、920 × 630、1,120 × 740 和 1,600 × 900 逻辑尺寸检查预览比例、裁切与分栏，模拟添加色块和推流目标，未启动输出。
- 双路回环使用 30 fps，复验收起输出栏后 F6 遮挡、显式恢复、禁用快捷键时不切场、右栏 F9 淡化以及单路重连。横竖屏首段分别解码 405 和 290 帧，遮挡及恢复的画面变化均在第 104、164 帧。9 个收流或录像文件共解码 1,553 帧。原有房间、外部转推、双房间、模拟时钟监听、编码、意外中断恢复及同机 24 张场景移交预览通过。[测量记录](evidence/windows-0.2.58-studio.json)
- 独立工作台新增录像预留值调节，Windows 可单次选择滚动保留。测试使用专门新建的目录、1 GiB 预留、约 2 秒分段，保留两段。实际录制时确认节目监看、预览和切场操作同时可见，点击结束并取消后仍继续录制。系统按本次规则清理 2 段，保留的两段独立解码得到 50、29 个视频包及 94、51 个音频包，同名后缀的无关文件未改。检查下一次启动配置不继承自动删除设置。
- 复验命令沿用[输出测试环境](studio-output.md)。在新的测试目录中运行 `cargo test --locked -p orange-streaming --bin orange-streaming production::tests::docked_recording_and_rolling_retention -- --ignored --exact --nocapture`。窗口捕获测试可设置 `ORANGE_SCENE_OUTPUT=1` 和 `ORANGE_TEST_STUDIO_COMPACT=1`，另以 `ORANGE_SCENE_MOVIE=1` 验证视频移动。

### 发行与限制

工作区常规测试通过 331 项，默认跳过 135 项。格式与 Windows、Mac 两架构相关包严格 Clippy 通过。MSI 内 11 个文件、节点 ZIP 内 9 个文件均通过校验。解包程序横竖屏试录分别独立解码 251 和 301 帧，各 9 次配对的音画偏差 P95 均为 0 ms。

未签名内测包位于 `target/installer`。本次 MSI 的 SHA-256 为 `6e60d276ae35625488a597696c1d2dc72a1ee1c0dd2c477192d27791e85f2bc3`，节点 ZIP 为 `96c4214b26dd17ff5475585759f71e00d93dacb1c7d4a3fb40cc0130279a5317`。未在实体慢盘或满盘、真实平台和 Mac 原生环境验收。[放行清单](release-status.md)

## 2026-12-21 · Windows 0.2.57 内测 · 图形化资料管理与还原保护

主窗口、独立工作台和 Windows 安装包开始菜单增加资料管理入口。资料管理窗口可独立启动，不先打开用户数据库。新建备份后自动复核。还原需明确核对来源，确认后重新检查同一份清单、素材和暂存内容。已存在的工作目录会整份保留，命令行还原则沿用拒绝已有目标的行为。[操作指南](../packaging/windows/studio.md#备份还原与版本回退) · [复验命令](scene-studio.md#在隔离资料目录复验)

### 隔离验证

- Windows x64 10.0.26300.0，Intel Core Ultra 5 135H。MSI 只读查询验证资料管理快捷方式目标和 `--profile-manager` 参数。实际解包启动资料管理，确认没有初始化空房间。模拟原件已被移至保护目录后按普通方式启动，出现资料管理窗口，原件未被覆盖。测试仅向本次子进程发送关闭请求。
- 用 0.2.56 MSI 解包程序创建测试备份，0.2.57 程序校验并通过命令行恢复。已有工作目录和损坏的备份均被拒绝。单独用 0.2.57 解包程序验证包含四个场景、图片、视频和内置角色包的备份与还原，排除无关日志。
- 图形界面测试在临时目录模拟点击，未勾选时不执行，取消后清除确认，勾选并确认后还原，同时保留原损坏草稿。覆盖资料占用、嵌套目录、清单更换、旧版房间和场次文件锁。模拟目录切换失败会尝试放回原件，目标被占用时保留两份。原件处于保护目录时，普通会话拒绝启动。两个中断位置均验证恢复。
- Windows 上发现自持的旧版文件锁会阻止目录改名。改为切换前核对旧锁并释放这些文件句柄，跨进程资料总锁保持到操作结束。目录改名使用 Windows 的 [MoveFileW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefilew)，Mac 使用要求目标不存在的 `renamex_np`。还原过程涉及多次目录改名，整套操作并非一次原子替换。突然断电、设备故障和 Mac 实机文件系统仍待验证。

### 回归与内测包

工作区常规测试通过 328 项，默认跳过 134 项。格式检查及 Windows、Mac 两架构相关包严格 Clippy 通过。真实双窗口草稿隔离及独立工作台窗口测试通过。MSI 内 11 个文件和节点 ZIP 内 9 个文件通过校验。解包程序横屏与竖屏试录独立解码 251 和 303 帧，各 9 次音画配对偏差 P95 均为 0 ms。另测独立工作台 9 个文件共解码 1,556 帧，意外中止后恢复 50 帧及 91 个音频包。旧房间、转推重连、双房间、编码及同机三轮场景交换共 24 张预览通过。

未签名内测包位于 `target/installer`。本次 MSI 的 SHA-256 为 `145ff65f67d3568d64aca64f303f1e636f1d08e7ccf7da3d6a2e0dd240f572b8`，节点 ZIP 为 `6d11d80919351d41201bca1bbe474be2412d3902cf38dc1f48a9bf99e8d7d6e5`。没有在当前用户下安装卸载或读写真实房间。干净系统升级、签名分发、真实直播和其他[正式验收](release-status.md)仍需复验。

## 2026-12-21 · Windows 0.2.56 内测 · 团队用量、节点接管和账单核对

团队数据库从 13 升级到 14。执行端按本代线路核对目标集合和用量，检查序号、节目帧数、模型请求、各路视频帧、字节、重试及 GPU 采样的累计值。相同读数允许重复上报，异常读数不会覆盖有效检查点。团队中控按当前执行代次读取数据库中已接受的目标用量。团队账单可按节点编号、时间、代次和异常原因追溯。桌面和节点程序均可在本机核对新版 CSV，并按场次复算费用。[升级和使用](../packaging/windows/team-service.md#用量预算和账单) · [复验命令](team-scenes.md#用量异常与接管对账) · [测量数据](evidence/windows-0.2.56-usage.json)

### 临时数据库及故障数据

在 Windows x64 10.0.26300.0、Intel Core Ultra 5 135H 和 PostgreSQL 17.12 上，使用 0.2.55 ZIP 中的实际服务程序创建旧库、排期并取消。升级后旧场次仍保留原有计量状态。另测数据库备份恢复、成员撤权、跨团队读取拒绝、场景与角色版本恢复。没有连接用户业务库。

独立合成用例在临时库登记两个节点，模拟两代读数。尝试提交缺失或被替换的目标、回退计数、同序列改写与已结束代次迟到读数，核对数据库保留有效值。重复写入累计告警后只记录 3 条。中控显示上次有效用量，新一代未继承上一代告警。该合成场次保留观测不完整标记，CSV 共 7 行数据，复算 42 分。

### 实际进程和本机回环

- 同一台 Windows 主机、两个团队、两间房、四路 RTMP 接收器。常规排期四路分别取得 151、151、406、406 个视频包。失联接管用例中，受影响两路重新连接，观测空档均为 8.902 秒。撤销旧租约等待 9.107 秒，新代次首次上报发送用时 0.552 秒，测试记录接管解码用时 10.696 秒。四路同时发送者峰值各为 1。另一房间两路各解码 920 个视频包，最大相邻解码时间戳间隔 40 ms。失联场次保留「观测不完整」。
- 单路故障用例另行执行。健康路发送与接收均为 1,224 帧。断线路发送计数 1,148 帧，接收文件在中断前后分别取得 91 和 1,056 个视频包，比发送端少 1 帧。中断前文件只统计可读包。计费按成功写出计算，网络发送量不能证明接收端完整播放。
- 本机模拟评论采集、桌面选答、真实本机 `gemma4:26b`、中文语音合成及人工批准流程通过。单路故障试验场次记录节目 48.96 秒、目标合计 94.88 秒、模型调用 1 次，冻结费率下为 113 分。该房间本月测试账单合计 5 场、4 个代次、8 行目标、1 场观测不完整、0 条异常拒绝，复算 153 分。实际节点 ZIP 的服务程序复核一致，并拒绝少一行目标或改动费用的样本。

### 交付与限制

工作区常规测试通过 322 项、默认跳过 132 项。格式检查、Windows 及 Mac 两架构相关包严格 Clippy 通过。MSI 解包核对 11 个文件，节点 ZIP 核对 9 个文件及版本 14 标识。MSI 解包程序试录横竖屏分别取得 252 和 303 帧，各 9 次配对的音画偏差 P95 均为 0 ms。独立工作台 9 个文件另解码 1,554 帧，异常中止后恢复 50 帧和 91 个音频包。旧房间、外部转推、双房间隔离及同机三轮场景交换的 24 张预览通过。

本机未签名内测包位于 `target/installer`。本次 MSI 的 SHA-256 为 `cd10984607ded5aa2f584d89992823ba783b04c901008652dcd735273dabbff2`，节点 ZIP 为 `d84441898a28fa2391c40073f8c382721bb6e361acb22572292fec181071428d`。未测真实平台、物理双节点、24 小时耐久或 Mac 原生播出。GPU 采样不可用的场次不作推算。账单核对只检查文件内部一致性。其余仍按[放行清单](release-status.md)验收。

## 2026-12-21 · Windows 0.2.55 内测 · 组件清单与内置署名

桌面主窗口和独立场景制作新增「关于与许可」。可以离线查看角色署名，按名称、版本或许可筛选依赖，展开文本。Windows MSI、节点 ZIP 及 Mac 应用构建按目标分别生成 `components.json` 和 `THIRD-PARTY-NOTICES.txt`。锁定的依赖版本缺少声明且没有对应补充来源、补充文本摘要改变时，打包会报错。[使用说明和复核边界](release-notices.md) · [清单摘要及解包数据](evidence/windows-0.2.55-release-notices.json)

| 目标 | 外部 Cargo 包版本数，含构建工具 | 去重文本 | 界面字体 | 本次验证 |
|---|---:|---:|---:|---|
| Windows x64 安装包 | 309 | 218 | 4 | MSI 实际解包、程序读取及界面模拟 |
| Windows x64 节点包 | 215 | 155 | 0 | ZIP 实际解包和文件清单核对 |
| Mac Apple 芯片 | 287 | 202 | 4 | Windows 交叉生成与静态检查 |
| Mac Intel | 287 | 202 | 4 | Windows 交叉生成与静态检查 |

- Windows 10.0.26300.0 x64，Intel Core Ultra 5 135H。独立脚本比较了四组构建的目标依赖、锁文件摘要、文本引用和内置角色署名。Windows 两个包的清单与独立重建结果逐字节相同。实际 MSI 解包程序通过 `--check-notices`，移除资料文件后被拒绝。在测试界面读取同一份清单，筛选并点击进入 Hack 字体声明，核对署名文本。
- 常规测试通过 317 项，默认跳过 132 项。格式检查及 Windows、Mac 双架构相关包的严格 Clippy 通过。离线签名流程演练复核 MSI 内的清单，并拒绝替换 ZIP 后重写校验文件的样本。未使用正式证书。
- 本次未签名内测包位于 `target/installer`。MSI 内 11 个文件和节点 ZIP 内 9 个文件验证通过。MSI 的 SHA-256 为 `f5208f46e4107ff322fd78670de75b4a569554b653ad994b47405a3f13f58354`，节点 ZIP 为 `f3f62d02e18c1600040c9120e952379dcad86e434fea5dccf99b5bddcbf1b973`。
- 从 MSI 解包程序试录，横屏 252 帧、竖屏 302 帧，各 9 次配对的音画偏差 P95 均为 0 ms。独立工作台 9 个文件另解码 1,552 帧。异常中止后恢复 50 帧画面及 91 个音频包。外部转推重连、双房间、旧房间、编码、同机三轮场景交换和 24 张预览核验通过。
- 清单中 Windows 桌面 1 项、每个 Mac 目标 22 项附标准参考文本或上游复核提示。数量不代表法律审查结果。缺少上游具体声明的条目保留说明，未编造作者或授权条件。真实授权、发行签名、Mac 实机与其余[放行条件](release-status.md)均须单独验收。

## 2026-12-21 · Windows 0.2.54 内测 · 录像回放与 FLV 转存

旧房间「场次记录」与独立工作台「场次与录像」新增内置 MP4 回放。可暂停、继续、前后跳转、拖动定位并重播。打开时默认静音，启用声音后以默认播放设备时钟取画面。发现本房间正在输出时禁用有声回放，离开记录或关闭窗口会释放解码器。回放不进入节目混音。其他房间如采集系统声音，仍应保持静音。[操作、限制及复验命令](studio-output.md#回放已结束场次)

### 原生解码与独立检查

Windows 10.0.26300.0 x64，Intel Core Ultra 5 135H，内置测试图和提示音，无平台目标。使用实际媒体进程录制 FLV，通过场次历史另存 MP4 副本并核对登记、诊断脱敏和原文件不变。FFmpeg 独立解码两份文件，FFprobe 按轨道检查 H.264 和 AAC 各包的摘要及时间戳。193 个视频包和 359 个音频包的载荷分别一致，最大时间戳差为 0 和 667 微秒。另测文件截断失败不留副本、重名保护与无效文件拒绝。[测量记录](evidence/windows-0.2.54-recording-review.json)

在回放工作线程中验证停止推进、连续两次定位取最后一次、恢复、播完、重播和关闭释放。将定位到 5.5 秒的预览画面，与从头按 40 ms 步长解码到不晚于 5.5 秒的最后画面比较，表内误差为 RGBA 字节绝对差的平均值。独立工作台自动化试验还覆盖正在输出时暂停声音以及关闭历史面板取消回放。

| 录像 | 回放尺寸 | 平均误差 | 本机播放时钟 |
|---|---|---:|---|
| FLV 转存 MP4 | 720 × 405 | 0 | 静音计时 |
| 横屏 MP4 | 720 × 405 | 0 | Windows 默认播放设备，输出增益 0 |
| 从本次 MSI 解包程序试录的竖屏 MP4 | 405 × 720 | 0.643 | 静音计时 |

### 回归与交付

- 工作区常规测试通过 313 项，131 项默认跳过。格式检查、Windows 和 Mac 两架构相关包严格 Clippy 通过。Mac 仅做交叉静态检查和构建脚本语法检查。
- 默认未签名内测包位于 `target/installer`。MSI 的 9 个文件和节点 ZIP 的 7 个文件均已复核。解包后横竖屏试录分别独立解码 251 和 302 帧，各 9 次配对的音画偏差 P95 均为 0 ms。独立工作台 9 个文件另解码 1,557 帧，意外中止后恢复 50 帧及 91 个音频包。旧房间重连、外部 RTMP 转推、双房间隔离、原生编码以及同机三轮场景交换的 24 张预览均通过。
- 本次 MSI 的 SHA-256 为 `27552a5f8f62185af5daaefb3ae6ce994a3fd2b225e21685d8b76e72678a2678`，节点 ZIP 为 `e32081347f288ecd061a169313510be8700fd2063c56b766c901ddd79ef3b2af`。
- 回放按 48 kHz 单声道、长边不超过 720 像素预览。未做耳机听感、设备拔插、超长关键帧间隔或 Mac 实机验收。真实频道、签名安装、双系统往返和物理节点长播仍按[放行清单](release-status.md)待验。

## 2026-12-21 · Windows 0.2.53 内测 · Twitch 评论与审核播报

独立工作台在 YouTube Live 之外新增 Twitch，只读本人授权频道的新评论。一个工作台同时连接一个评论源。只看评论无需模型和虚拟形象。读取、人工选答、审稿、撤回和播后追溯复用本场控制。账号授权与连接信息留在评论线程，界面按住才显示短码。工作台不向聊天室发言。[平台操作](../packaging/windows/platforms.md#在独立工作台连接-twitch) · [复验步骤](studio-output.md#受控评论复验)

### 本机验证

- Windows 10.0.26300.0 x64，Intel Core Ultra 5 135H。授权和平台使用本机模拟服务。Twitch 测试实际建立 HTTP 与 WebSocket 连接，检查设备码等待、主动取消、频道不符、令牌轮换、四类订阅、Ping/Pong、迁移、重复和跨频道消息过滤、用户消息清理、单条撤回、清屏、普通掉线重订阅、撤权。另验迟到的清理事件不会撤回较新的留言。YouTube 分页、限流、授权刷新、游标失效及撤权测试通过。
- 分别运行 YouTube 与 Twitch 的模拟评论、2D 主持、本机 `gemma4:26b`、中文合成、MP4 录制与本机 RTMP 收流。每次选答两条，撤回第一条待审问题，批准第二条的修改稿，随后撤销模拟授权。两次都记录同一场内一条持续的发送连接，检查受控接收端的观察、审批状态、问答上下文隔离和脱敏诊断。[独立解码与历史数据](evidence/windows-0.2.53-studio-chat.json)

| 模拟评论源 | 收流视频帧 | MP4 视频帧 | 批准前音频峰值 | 批准后音频峰值 |
|---|---:|---:|---:|---:|
| YouTube | 734 | 734 | 0 | 14,220 |
| Twitch | 334 | 334 | 0 | 14,220 |

两次分别运行。音频按单声道 48 kHz 有符号 16 位 PCM 解码。实测的是试验台上已批准的中文素材回答。没有真实观众参与，也没有对公网推流。

### 交付与边界

- 工作区常规测试通过 309 项，129 项默认跳过。Twitch 的 7 项常规测试包含真实绘制和模拟指针操作，核对授权短码默认隐藏、按下可见、松开隐藏与断开清空。格式检查、Windows 和两个 Mac 架构相关包的严格 Clippy 通过。Mac 仅做交叉静态检查。
- 本机未签名内测产物位于 `target/installer`。MSI 的 9 个文件、节点 ZIP 的 7 个文件校验通过。从 MSI 解包程序试录，横屏 252 帧、竖屏 302 帧，各 9 次配对的音画偏差 P95 均为 0 ms。另验不保留样片、保护已有文件及拒绝缺失媒体进程。工作台 9 个文件独立解码 1,556 帧，中断后恢复 50 帧画面与 91 个音频包。外部转推重连、双房间隔离、旧版进程、音视频编码以及同机三轮场景交换的 24 张预览通过。
- 本轮 MSI 的 SHA-256 为 `cac5ce0e35c3098383c2d258940e34a717035a94adf0d6f619303c1d1c82249d`，节点 ZIP 为 `c3b3795106a07e2a86707b0da73a4d82f8a1d467f20457194da5b8fa344c3ea5`。
- 仍需在实际频道验证应用授权、订阅和恢复、4 小时双平台观看、真实留言回看与平台限制。Twitch 暂未接入团队定时采集。Mac 实机、生产签名、真实设备与物理节点耐久仍按[交付状态](release-status.md)待验。

## 2026-12-21 · Windows 0.2.52 内测 · 发行签名与验包

默认开发命令仍生成未签名的 MSI 和节点 ZIP。发行人员可单独选择 Windows 签名打包、整包验证或 Mac 签名与公证。[步骤、复验和外部依赖](release-signing.md)

### Windows x64 本机验证

- 系统 10.0.26300.0，Intel Core Ultra 5 135H，WiX 4.0.6，Windows SDK 10.0.26100.0。工作区常规测试通过 302 项，默认跳过 128 项。格式检查以及 Windows、Mac 两架构相关包的严格 Clippy 通过。Mac 仅做交叉静态检查。
- 单独运行 `offline_catalog_roundtrip`。用空操作代替签名，按四个 EXE、MSI 和 CAT 的顺序打包。实际解开 MSI 核对四个程序，解压节点包核对 7 个文件，创建并验证 SHA-256 文件目录。替换 ZIP 并重算配套校验值后，原文件目录拒绝该包。Windows 上观察到新 ZIP 可能短暂不可读以及目录改名被拒绝。改为让 Rust 核对包的完整字节流，CAT 只覆盖两份校验文件，暂存与发布目录同级，发布遇到占用时限时重试。
- 另测错误证书指纹格式与缺少时间戳配置，构建均被拒绝。SignTool 对四个未签名程序、未签名 MSI 和测试 CAT 均返回非零。未读取开发者私钥、请求时间戳或使用正式证书。尚无可信签名成功样本。
- 内测 MSI 的 9 个文件和节点 ZIP 的 7 个文件均通过校验。从解包的 MSI 运行 3 次试录，保留模式的横屏与竖屏各独立解码 252 和 302 帧，两组各 9 次音画配对的偏差 P95 均为 0 ms。另验不留片模式、已有文件保护和缺少媒体进程。[试录像素规格与测量值](evidence/windows-0.2.52-programme.json)
- 独立工作台 9 个文件共解码 1,555 帧，意外中止后恢复 50 帧画面及 91 个音频包。外部 RTMP 两轮重连保留原始媒体数据，双房间、模拟设备监听、旧版进程重连、编码、同机三轮场景交换和 24 张预览核验通过。

本机产物在 `target/installer`，供当前版本内测。再次构建时以新生成的校验文件为准。

| 未签名产物 | 本次 SHA-256 |
|---|---|
| OrangeStreaming-0.2.52-x64.msi | `229426166331a379a2f608bed95582739bd8631e323270bc4da1e9d2f8d88d4e` |
| OrangeStreaming-Node-0.2.52-x64.zip | `fd108490f88dfb5530305cb34758ff5b0b64f21e64f5c9bc428c0858fb68bb18` |

### macOS 模拟与未验项

Git Bash 下通过脚本语法检查和 10 条模拟路径，覆盖身份缺失、团队不符、无时间戳、提交失败、公证拒绝、装订失败、票据验证失败、系统评估失败、重新压缩失败与模拟成功。未向 Apple 提交任何内容。正式证书、真实公证、干净环境升级、真实设备及账户、物理节点长播和跨系统往返仍需[逐项验收](release-status.md)。

## 2026-12-21 · Windows 0.2.51 内测 · 中文首音与推理资源

独立工作台可在开播前设置本机模型的 CPU 线程数。重新选择线程数会清除旧预热提示，变更后须重新检查本场。Windows 在按住提问时准备本轮独立的内存识别器，松开后才提供语音样本。无自定义人设、背景和资料的直接问答使用简短首句提示。仅去除生成回答首段开头的部分连续零采样，保留至少 20 ms 前导或全部较短前导。工作台显示传递、首句、合成与播出等待用时。[操作与复验](studio-output.md#调整本机问答速度)

### 工作台按键、录像与 RTMP 回环

Windows x64 10.0.26300，Intel Core Ultra 5 135H，18 个逻辑处理器，已安装 `gemma4:26b`。在受控短测中分别试用 4、6、9、12 个推理线程。本机 12 线程的十题首句平均用时最低，后续测试沿用该值，未改其他机器的默认值。模型服务日志确认实际为 12 线程。

使用十个轮换问题，按住时长取系统合成普通话的时长，按键期间不向识别器提供问题音频。每种角色预热后各做 30 次直接问答和 1 次需审核的问答。下表时间单位为毫秒。分位数按每组的第 15、29 项计算，审批轮次单列。首音计时从松键至本机编码提交。每次问答后很快按键打断，结果不代表长对话或长上下文的性能。

| 角色 | 仅录像首音 P50 / P95 | 录像并推流首音 P50 / P95 | 同时推流的首句生成 P95 | 本机录像与收流各解码帧数 |
| --- | ---: | ---: | ---: | ---: |
| 2D 小橘 | 1728 / 2129 | 1727 / 1995 | 1533 | 3715 |
| GLB 榛果 | 1719 / 2072 | 1792 / 2399 | 1877 | 3765 |
| VRM Seed-san | 1891 / 2943 | 1927 / 2362 | 1834 | 3854 |

以上六组首音 P95 均低于 3 秒。独立解码工具复核了各阶段相加等于本轮总时间、分位数、每轮首音附近的音频峰值和审批前静音。回环试验中三个接收文件共核对 93 次首音，审批前峰值均为零，24 个过期或不匹配请求被拒绝。与 0.2.48 相比，模拟按住时长、推理预算和语音流程均有变化，不能将差值归因于单一优化。[仅录制逐轮记录](evidence/windows-0.2.51-dictation.json) · [同步录制与回环逐轮记录](evidence/windows-0.2.51-rtmp-dictation.json)

### 其他路径和限制

- 独立媒体进程回环测试各 30 轮。2D 文字和语音首音 P95 分别为 2715 和 2649 ms，GLB 分别为 2687 和 **3179 ms**。此处语音组收到完整音频后才开始初始化识别器，GLB 组没有通过 3 秒目标。四组确认打断到旧声音停止的 P95 为 77、52、89、88 ms。另在生成、合成中各取消 10 次，接收端解码 1,619,968 个采样，峰值为零。[计时和取消记录](evidence/windows-0.2.51-dialogue.json)
- 两种识别流程用同一组 30 个合成样本，均返回 30 个非空结果。按需初始化与提前准备的识别 P50 为 195 和 174 ms，P95 为 341 和 345 ms。正常和半音量的字符错误率均为 11.8%，模拟 18 dB 信噪比分别为 27.6% 和 25.0%。建议对商品和数字继续使用转写校对及审批。真实口音、实体麦克风和真实平台仍未验收。
- 默认线程设置下，独立问题隔离、连续追问与清空、评论撤回、商品审批及交接复验通过。固定台词三组录像各解码 363、358、367 帧，指定静音窗口通过。九份工作台输出共解码 1,557 帧，另验证旧房间、双房四路、外部转推、场景交换、窗口自检和录像恢复。
- 工作区默认 299 项通过，127 项忽略。格式、Windows 和两种 Mac 目标严格静态检查、MSI 9 个文件及节点包 7 个文件核对通过。解包试录通过横竖屏解码、临时资料隔离及缺少媒体进程的失败检查。Mac 原生运行、签名安装升级、物理多节点与真实平台长播仍待验。

MSI SHA-256 为 `ebad6846f3c8adb7c5f4648413e16eea7dc85a9c5c083adbe40d0ee3810a87fc`，节点包为 `8586920481b8ccdf7514c4d034712387f62b969feeed5e9c63d8e5a061228a1e`。

## 2026-12-20 · Windows 0.2.50 内测 · 首次使用与本机试录

Windows 的直播间总览增加试录、普通节目制作、角色排练和直播中控入口。独立工作台共用试录面板。用户选择画幅、分辨率、帧率和试录磁盘后，可用彩条和提示音完成约十秒的 MP4 录像、查看实时预览并回读样片。默认不播放声音、不接入采集和网络目标。临时资料与当前房间分开，样片和报告可另存。[使用与复验](scene-studio.md#第一次试录)

### Windows 发布包复验

Windows x64 10.0.26300，Intel Core Ultra 5 135H。本机开发环境用 WiX 从 MSI 提取 9 份文件，和本次发布程序、手册逐个比对。用解包程序在中文及空格路径下运行试录，FFmpeg 独立解码核对保留的样片和同步事件。[结果](evidence/windows-0.2.50-programme.json)

| 试录路径 | 实时预览帧 | 平均节目帧率 | 录像时长 ms | 独立解码 | 绝对偏差 P95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 横屏 720p25 | 51 | 25.03 | 10040 | 252 帧、481280 个音频采样 | 0 ms |
| 竖屏 1080p30 | 51 | 30.06 | 10033 | 302 帧、480256 个音频采样 | 0 ms |
| 只留报告 720p25 | 51 | 25.00 | 10040 | 程序整段回读，未另存样片 | 0 ms |

三次各有 9 对同步事件。预置的隔离草稿不变，未向用户资料添加场次，已有报告未被覆盖，缺少媒体进程时检查失败。初次复验曾将 Windows 自动创建的空缓存目录计为应用写入，改用预置草稿和应用目录清单核对后通过。另用工作台控件完成取消、重试、另存样片与清理，已验证拒绝覆盖同名样片。修正交付状态页上 0.2.48 问答计时样本链接。

工作区默认 296 项通过，126 项忽略。复验旧房间、独立窗口、外部转推、双房四路、场景交换及录像恢复，九份工作台输出共解码 1,563 帧。2D、GLB、VRM 的讲解交接录像分别解码 360、359、367 帧，指定静音区间均通过。格式、Windows 与两种 Mac 目标严格静态检查、Mac 构建脚本语法、MSI 和节点 ZIP 内容核对通过。安装演练与 Mac 打包脚本已接入新检查，本次未执行真实安装升级或 Mac 原生构建。签名发布、真实设备、双平台和物理节点长播仍待验收。

MSI SHA-256 为 `778a5103f2fa53eec105e9981cf5b6ef7bb15e2a6efbd7cf826c011c3754dd88`，节点包为 `829af12c7fc23c935aa1417bcc824302b08ca37cb03e71d9eb5388595ef83c25`。

## 2026-12-20 · Windows 0.2.49 内测 · 独立工作台节目监听

本机节目开始录制或推流后，可在「节目监看」开启监听。默认关闭，开启后接收本场监听列的 PCM 和同一时间线的画面，按播放设备时钟选择缩略图。支持本机音量、静音和提问期间自动暂停监听。进入备用、收起输出、会话失效、切换画幅或设备中断后，需要手动重新开启。Windows 支持选择输出设备，Mac 开发路径使用默认输出。保留原 Windows 房间的监听偏好和重连方式。[使用与复验](sound-desk.md#独立工作台节目监听)

### Windows 本机验证

Windows x64 10.0.26300，Intel Core Ultra 5 135H。测试图附带每秒一次的 1 kHz 脉冲。内存时钟用一块 40 ms 缓冲模拟播放位置，另以默认 WASAPI 端点实际播放全零样本，未采集麦克风和系统声，未改变系统音量。[分段采样和独立解码核对](evidence/windows-0.2.49-monitor.json)

| 本机路径 | 监看画面与播放时钟差 P95 | 本机估计延迟 P95 | 录像解码 | 回环解码 |
| --- | ---: | ---: | ---: | ---: |
| 25 fps，内存时钟，五段中最大值 | 73.27 ms | 52 ms | 289 帧 | 仅录制 |
| 30 fps，内存时钟，五段中最大值 | 69.75 ms | 51 ms | 356 帧 | 竖屏 356 帧 |
| 25 fps，默认设备静音写入，122 次观测 | 75.04 ms | 58 ms | 80 帧 | 仅录制 |

两组内存时钟均验证了初始 40% 音量、提问静音、恢复到 17%、仅关闭监听列和恢复监听列。监听端峰值依次为 1,638、0、696、0、696。独立解码录像和回环文件，各阶段同一测试音的峰值均为 4,119–4,163。另测试错误会话、系统回采冲突、过期包拒绝及解除静音后丢弃旧块。真实耳机发声、设备拔插、声学回声、Mac 实机与平台端时延仍待验。

工作区默认 292 项通过，125 项忽略。复验旧房间、外部转推、双房四路、场景交换、独立窗口与录制恢复。九份工作台输出共解码 1,566 帧。2D、GLB、VRM 的语音交接录像分别解码 364、361、373 帧，指定静音窗口均通过。三个角色各复验一次 F8 直接回答和一次审批播报。格式、Windows 与两种 Mac 目标严格静态检查、Mac 构建脚本语法、MSI 9 个文件和节点包 7 个文件核对通过。未完成真实账号长播、物理多节点、双系统迁移和签名安装升级验收。

MSI SHA-256 为 `abc02a7dcff6bf58f5f02cee1bda073869f3da5dc43c6d1a2bb8d7ab8fe9fcde`，节点包为 `99b3943c2741f6cf155ac29bf7ea211608209493a7742ff006d3d9e9d00200e1`。

## 2026-12-20 · Windows 0.2.48 内测 · 松键自动提问与节目首音计时

默认仍先校对转写。选择本机模型和提问麦克风、清空文字输入后，可以勾选松键自动提问。只在收音开始后收到明确的按键或鼠标释放事件时提交。工作台与媒体进程核对场次、画面版本、角色进程、交接、备用状态、记忆与轮次。单独回答观众问题仍须审核。工作台显示松键到节目首音的用时，需审核的轮次单列，不进入直接播报分位数。[使用与复验](studio-output.md#松键自动提问与计时)

### Windows 本机测试

本机为 Windows x64 10.0.26300，Intel Core Ultra 5 135H，已安装 `gemma4:26b`。以界面事件勾选自动提问，按下并松开 F8。录音设备输入用系统合成的普通话替代，十个问题轮换，经过本机离线识别、真实模型、中文合成和 720p25 录制。每种角色 30 次直接回答，另一次插播中打断并切换到需要审批的观众问题。实际麦克风和平台端延迟未测。

| 角色 | 松键至转写 P95，ms | 松键至节目首音 P50，ms | 首音 P95，ms | 独立解码视频帧 | 审批前静音区间峰值 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 2D 小橘 | 495 | 2868 | 3716 | 2786 | 0 |
| GLB 榛果 | 524 | 3163 | 4044 | 2927 | 0 |
| VRM Seed-san | 549 | 3103 | 4339 | 2968 | 0 |

**三组首音 P95 均超过 3 秒目标。** 独立核对工具在 93 个首音采样点附近均解码到声音，重算的逐轮 P50、P95 与媒体进程一致。初次检查误用场景切入时间作为审核前静音区间起点，已改用角色停声确认的采样位置，重新执行全部轮次。每个角色另验证 8 种过期或不匹配的请求被拒绝。[逐轮数据](evidence/windows-0.2.48-dictation.json)

收起问答面板的动画期间也会关闭自动提交。完成这一界面调整后，再复验 3 种角色各一次直接播报和一次审核播报，独立解码通过。原有手动校对、追问、记忆清空、模拟评论撤回与审核继续通过。固定节目单的 2D、GLB、VRM 交接录像分别解码 368、361、367 帧，各 6 段静音峰值均为零。

工作区默认 288 项通过，123 项忽略。另复验独立双窗口、双房四路、旧房间、外部 RTMP、场景交换与录制恢复。九份工作台输出解码 1,568 帧。格式、Windows 与两种 Mac 目标的严格静态检查、MSI 的 9 个文件和节点包的 7 个文件核对通过。Mac 实机、真实设备与账号、跨机长播和签名安装升级仍待验收。

MSI SHA-256 为 `523b15f0c82cd86d44e9659114a9cb8b0f24122c2c2d41a8880fb7c5a30adbfa`，节点包为 `84c4c9c1a9c894e7d011da59e2b0ac0d6d68abb140c5f37e98a81ca12eb5e4c4`。

## 2026-12-20 · Windows 0.2.47 内测 · 旧房间与独立工作台移交

Windows 原房间可从已保存的 SQLite 快照导出 `.orange-room`。独立工作台支持导入和导出整间房，导入始终创建新房间。保留全部场景与横竖布局、开场词、节目单、商品和知识资料、人设、内置暂停提示及通用视频规格。图片和媒体按内容去重，隐藏图层同样校验。自定义角色原件需勾选。设备、推流目标、口令、录像路径、历史、音色和硬件编码器标识不随设置移交。[操作步骤](scene-studio.md#房间移交)

### Windows 本机验证

- 由临时旧库生成 4 个场景的测试房间。两份场景共用 2 张图和 1 个隐藏视频，另含摄像头占位、内置 2D 角色和 1 份自定义 GLB。初次导出 620,085 字节。更改开场词、文字、竖屏摄像头裁剪和横屏角色位置后导回，包长 620,079 字节。独立解析程序逐项核对原件摘要、去重和修改前后清单，未发现其他字段变化。
- 已验证旧库版本与模拟凭据不变，敏感标记未出现在导出包中。校验损坏、选中后文件替换、文件末尾数据、取消、同名房间、已存在文件和不附角色原件的路径均有测试覆盖。未绑定摄像头时工作台未就绪，原指定音色在明确选择前不能启用主持播报。
- 在测试副本移除未绑定的摄像头，模拟操作者确认本机默认音色。先录测试图，再切入导入的角色场景。独立解码 1080p30 H.264 视频 89 帧、48 kHz AAC 音频 140,288 个采样，前半秒峰值为零，整段峰值 27,296。三次移交步骤均在 Windows x64 完成。[结果](evidence/windows-0.2.47-room.json) · [原生双系统复验方法](scene-studio.md#旧房间移交复验)
- 工作区默认 284 项通过，122 项忽略。另复验 PostgreSQL 团队房间、备份还原、双房四路、外部转推、旧房间重连、窗口、单场景交换、录制恢复和离线听写。九份工作台输出共解码 1,556 帧。2D、GLB、VRM 角色交接录像各解码 369、358、367 帧，每份 6 个静音窗口的峰值均为零。
- 格式、Windows 严格静态检查、两种 Mac 目标静态检查、原生构建脚本语法、MSI 9 个文件和节点包 7 个文件核对通过。Mac 实机、正式签名安装升级、真实设备与平台、物理节点长播仍待验。

MSI SHA-256 为 `5bc48a6e1f641b2037368427dad33fc3d0ba01284d1256904fc1723360156b05`，节点包为 `8e6b919525ac77d8f6d191a309a3d1663d91d69190c3531c40b66f7b89765dbf`。

## 2026-12-20 · Windows 0.2.46 内测 · 双系统共用团队工作台

独立场景制作顶栏可打开团队工作台，沿用房间、角色、场景、排期、中控、评论、节点和账单功能。保留 Windows 原有房间入口。在独立窗口取回节目会新建排练房间，可同时下载按版本校验的主场景、备用画面和素材。副本不启动播出，不启用设备，不替换当前房间。可点击「匹配场景角色」定位同一内容版本的内置或已安装角色。[操作步骤](scene-studio.md#在独立工作台使用团队房间)

### Windows 本机验证

- 用临时 PostgreSQL、两个团队、实际服务进程及桌面测试验证授权读取、只读成员发布拒绝、撤权、并发编辑和数据库备份还原。经本机回环取回主场景 7 层和 1 个媒体文件、备用画面 1 层以及独立角色场景。模拟取消和版本长度错误，均未创建房间。
- 新建副本后共 2 个本机房间，新房间含 3 个场景。备份、校验并还原到空白目录，复核开场词、节目单、角色摘要、场景内容和未启动输出状态。副本的场景草稿和主持草稿均不含测试服务地址或成员口令。[测试方法](team-scenes.md#团队房间取回与还原) · [核对结果](evidence/windows-0.2.46-team.json)
- 工作区默认 279 项通过，120 项忽略。另验证双房四路、旧房间重连、外部转推、独立窗口、场景交换、录制恢复与离线听写。九份工作台输出共解码 1,560 帧，2D、GLB、VRM 角色交接录像分别解码 367、366、378 帧，每份 6 个静音区间均为零。
- 格式、Windows 严格静态检查、两种 Mac 目标静态检查、原生打包脚本语法、MSI 9 个文件和节点包 7 个文件核对通过。Mac 原生团队测试已有可选入口，未在 Mac 运行。旧 Windows 房间迁移、实际设备、账号长播、物理多节点、签名升级和跨系统往返仍待验。

MSI SHA-256 为 `48b9534cc90b344fe744adcb6e6aac580d5a5f69e9cd52d53adbd6c5b1b959db`，节点包为 `634975302eccce8f519104032feb7258d93590bfaaaf8800f172123eb9d20b49`。

## 2026-12-20 · Windows 0.2.45 内测 · 连续追问与观众问题隔离

主持人的连续问答最多保留六轮已播内容。主动清空需确认，当前仍有待审或播报任务、确认后出现新一轮时拒绝旧指令。重复请求只保存内容摘要用于去重。独立工作台可勾选「单独回答观众问题」。工作台和团队评论选答始终使用独立上下文，不能引用其他问题，也不会进入主持人的历史。可使用本场角色设定和匹配的已审核资料，播出前必须批准。[使用与复验](studio-output.md#连续问答与观众选答)

### 本机模型和团队验证

- 关闭连续问答审核，用本机模型查询一件商品的封签词。相同追问分别用作独立提问、连续追问、清空后的新问题。只有连续追问匹配到原商品并答出封签词。独立提问进入待审，批准后记忆轮数不变。待审中清空、过期确认和重复请求均未破坏对话状态，34.04 秒 MP4 完整解码。
- 独立工作台模拟评论两次选答，一条撤回、一条批准。接收端和录像各解码 401 帧，批准前音频峰值均为零，批准后为 14,296。诊断导出排除了测试正文与身份标记。商品语音提问、审核和交接另解码 524 帧，7 段应静音区间峰值为零。2D、GLB、VRM 的固定节目各复验 366 帧。
- 临时 PostgreSQL、同一 Windows 主机上的三个逻辑节点身份、两团队两房间和四个回环接收器参与短测。主控进程丢失后 11.06 秒解码到备用进程首帧。另在计量场次中关闭连续问答审核，模拟 YouTube 评论仍进入待审，收流确认批准前无播报。重复选答仅计一次本机模型调用。健康路 1,152 帧，故障路重连后文件 1,000 帧，节目计时 46,080 ms，按两路发送累计 89,600 ms。测试费率下账单为 108 分。[团队复验](team-scenes.md#团队评论隔离与审核复验)

### 热机响应

缩短主持提示，遇到中文逗号可提前合成完整短语。仍以本机 `gemma4:26b`、合成普通话或文字、回环输出测量。每组 30 轮，单位为毫秒。不同轮次的后台负载与回答内容会变化，不能把所有差值归因于提示调整。[计时明细](evidence/windows-0.2.45-dialogue.json) · [方法](studio-output.md#热机问答和打断延迟)

| 角色与输入 | 首音 P50 | 首音 P95 | 提交到首句开始合成 P95 | 打断 P95 |
| --- | ---: | ---: | ---: | ---: |
| 2D 文字 | 3154 | 4398 | 4119 | 46 |
| 2D 合成语音 | 3274 | 4035 | 3065 | 46 |
| GLB 文字 | 3264 | 4799 | 4409 | 93 |
| GLB 合成语音 | 3723 | 4685 | 3718 | 106 |

四组首音 P95 均低于上轮，仍未达到 3 秒目标。打断 P95 均在 250 ms 内。另在生成和合成中各取消 10 次，独立接收端解码 2,700,288 个采样，峰值为零。

工作区默认 277 项通过，120 项忽略。另复验旧房间、外部 RTMP、双房四路、独立窗口、场景往返、录像恢复。九份工作台输出共解码 1,559 帧。格式、Windows 与两种 Mac 目标严格静态检查、MSI 9 个文件和节点包 7 个文件通过核对。实体麦克风、真实平台、物理多节点长播、签名安装升级及 Mac 原生运行和跨系统迁移仍待验。

MSI SHA-256 为 `1fd6d07abcce2fffa7269dd77f3d0f3bc25c4de99f6b1203c3828a4e042d4718`，节点包为 `7eba4e6053a99d6992d48bf08957de62cdb359ec29e870f77a87a2f28d0d44a8`。

## 2026-12-20 · Windows 0.2.44 内测 · 提问打断和模型预热

独立工作台的本场主持支持在开播前选择、预热本机 Ollama 模型。角色正在讲解、生成或播报时，按住 F8 或按钮可打断角色并暂停节目单。只有收到同一场次、场景、交接和问答轮次的停声确认，且用户仍按住时才打开提问麦克风。已进入人工审核的草稿受保护。等待时松开、超时或切场均不打开设备。[操作与复验](studio-output.md#中文语音提问)

### Windows 本机计时

本机已有模型 `gemma4:26b`。每组预热后做 30 次，单位为毫秒。语音来自系统合成的普通话。首音从提交文字或开始处理完整音频算到本地节目可闻事件，打断从命令确认算到节目端旧轮次停声。测试采用独立角色推流和回环接收器，不含手工校对、设备打开或第三方观看延迟。测试机同期有开发任务，结果用于定位问题。[计时明细](evidence/windows-0.2.44-dialogue.json) · [复验命令](studio-output.md#热机问答和打断延迟)

| 角色与输入 | 首音 P50 | 首音 P95 | 提交到首句开始合成 P95 | 打断 P95 |
| --- | ---: | ---: | ---: | ---: |
| 2D 文字 | 3985 | 5634 | 5276 | 48 |
| 2D 合成语音 | 3748 | 4598 | 3948 | 53 |
| GLB 文字 | 4503 | 5973 | 5615 | 84 |
| GLB 合成语音 | 4751 | 6974 | 6126 | 106 |

四组打断 P95 均在 250 ms 内。首音均未达到 3 秒目标，主要耗时在首句生成。另以 2D 角色在模型生成、语音合成中分别取消 10 次，接收端独立解码 3,244,032 个采样，峰值为 0。尚需优化模型时延，并用实际麦克风、发布机型及实播账号复验。

- 工作台检测到本机模型，预热 11,530 ms。合成商品提问听写 255 ms，校对后提交到待审草稿 5,150 ms。过期请求以及试图打断待审稿的请求均被拒绝。模拟批准、真人接管和交还后，再分别从节目单及插播触发提问打断。独立解码录像 515 帧，7 段静音峰值均为零。
- 2D、GLB、VRM 固定节目单分别解码 363、355、368 帧，每份 6 段静音峰值均为零。快速读取停声回执后，测试端观察到上述 4 份录像对应的 8 次提问打断用时 51–102 ms，含 50 ms 轮询间隔。该测试直发工作台按键对应命令，按键与提前松开另有单元测试。
- 默认 274 项通过，119 项忽略，另按顶层用例去重通过 20 项专项检查。九份工作台输出解码 1,554 帧，验证了双房四路、外部转推、独立窗口、旧房间、场景往返和中断录像恢复。格式、Windows 严格静态检查、两种 Mac 目标静态检查、MSI 9 个文件和节点包 7 个文件核对通过。未在 Mac 实机运行，未完成签名安装、跨机长播和双系统迁移验收。

MSI SHA-256 为 `a483217d9651dbd0f4ccb8ae6afc4c7c7287c4907dd16a414392085bd5a8581a`，节点包为 `f2e2d297c14fd0c6b8e4aca2f4f39c9a167de7e109ca770009ba24bd87a29b67`。

## 2026-12-20 · Windows 0.2.43 内测 · 独立工作台中文语音提问

启用虚拟主持并让角色出现在节目中后，可在本机模型问答区选择提问麦克风。按住按钮或 F8 收音，松开后本机转写，显式填入后才能作为问题提交。每次最多收音 30 秒，原始音频只留在内存。语音任务在失焦、取消、接管、遮挡、切场或离开本轮问答时失效。提问与播出音轨分别控制。Mac 接入 Speech.framework 的本机中文识别和授权检查，系统不支持本机识别时保留文字输入。[操作与复验](studio-output.md#中文语音提问)

### Windows 本机验证

- 用系统合成的 114,000 个采样验证简体中文离线识别，301 ms 得到「今天天气很好」。另一条合成问题用时 233 ms，得到「请问这个杯子是什么颜色」。单元测试另外核对了按键松开、取消、迟到文本丢弃、手动替换问题和采集中断。未打开实体麦克风。
- 测试模拟操作者补上「试播杯」商品名，交给本机已有的 `gemma4:26b`。模型草稿包含橙色和已审核资料引用。测试模拟编辑与批准后播报，再打断并交还角色。独立解码本机 MP4 共 1,112 帧，五个应静音的检查区间峰值为零。两次交接回执分别为 23 和 13 ms。测试用本机服务已退出。
- 本次临时启动的模型服务记录到一次完整聊天请求耗时 33.74 秒。以上听写和回执分别计时，不能作为从语音结束到节目首音频的 P95 证据。预热、多轮负载和真实输入仍需按单独的延迟门槛验收。
- 另以 2D 小橘、GLB 榛果和 VRM Seed-san 测试固定节目单、插播、交接及暂停位置。三份录像各解码 236、235、242 帧，指定静音检查均通过。

工作区默认通过 271 项，默认忽略 118 项，按顶层用例去重另通过 18 项专项检查。双房四路、外部转推、独立窗口、旧房间和场景交换继续通过。九份默认场景输出解码 1,558 帧。Windows 格式与严格静态检查、两种 Mac 目标静态检查、MSI 9 个文件及节点包 7 个文件核对通过。Mac 授权、拒绝、无本地语言资源时的行为和实际听写仍需原生验证。

MSI SHA-256 为 `a3f42b38e90b2f9ae576091d13bd7f63b36a052d96a79f93c97f1c62024e6b5f`，节点包为 `21b8fc525fb8dc9b7fb607aa8fb192c8e6c0599be86bf37beafc0987d0ff9c91`。

## 2026-12-20 · Windows 0.2.42 内测 · 独立工作台多房间

新增本机房间目录、重命名、切换确认、新窗口打开、并行运行状态与单房视频规格保存。1 号房沿用原有独立草稿和主持人文件。其他房间按编号分开，改名不改变路径。共用素材库，按房间查询历史。切换前核对目标草稿与独占锁，目标损坏或已被其他窗口打开时保留当前房间。设备绑定、推流码和本次输出状态不复制到新房间。[操作与复验](scene-studio.md#本机多房间)

### Windows x64 实测

两份独立工作台配置各自驱动一个发布版媒体进程，每间房输出 720p25 横竖屏并写本地 MP4。两个房间同时运行时只遮挡第一间，再结束第一间并核验第二间持续输出。对四个本机 FFmpeg 接收文件和两份录像分别检查分辨率、逐包时间戳、解码画面与声音。

| 复验 | 每份文件的视频帧 | 每份文件的 AAC 包 | 遮挡帧数 | PCM 绝对峰值 |
|---|---:|---:|---:|---:|
| 1 号房，测试图与提示音 | 149 | 277 | 41 | 4,163 |
| 2 号房，共享图片与静音 | 141 | 262 | 0 | 0 |

两间历史分别只有本房场次，按错误房间编号读取被拒绝。另启动两个真实工作台窗口，确认各自持有不同的草稿锁，关闭首个窗口后第二间仍运行。用发布版备份、校验并还原临时资料，核对了房间目录、第二间的草稿和全部 17 张场次表，包含两场、四个目标和两条录像索引。备份不含外部录像本体。

工作区默认通过 266 项，默认忽略 117 项，另按顶层用例去重通过 15 项专项检查。独立场景默认路径九份输出解码 1,563 帧，外部接流、旧房间控制、场景交换、Windows 格式及严格静态检查、两种 Mac 目标静态检查通过。已核对 MSI 9 个文件及节点包 7 个文件。MSI SHA-256 为 `436f452a39efe08f0e75ff5a0d00f3f664754d3350b61cf81813204789efba5b`，节点包为 `12c02d0d845f2a74136d5b7bc06815a346468dd611c9b895d29c4ce024534370`。

以上为同一用户下的单机短测。真实平台、物理双节点与团队 24 小时耐久、Mac 实机运行和跨系统资料验证尚待完成。

## 2026-12-20 · Windows 0.2.41 内测 · 独立工作台接收外部 RTMP

独立工作台可在本机场景和外部转推之间选择。本机接收器使用动态回环端口和单场接流码。外部模式不传入草稿、设备、混音、形象、备用画面和本机编码设置。工作台显示上游连接次数、音视频包、关键帧和停顿，转推和本地录制可分别控制。[接流与复验](studio-output.md#外部-rtmp-接流) · [离正式发行还差什么](release-status.md)

Windows 打包复验使用同一场次、两个 FFmpeg 本机接收器和一份分段 MP4 录制。拒绝错误接流码和并发第二个上游。断开横屏信号后原端口继续等待，使用同一接流码重新发送竖屏信号，生成第二段录像。

| 输入规格 | 输入视频 / AAC 包 | 本地录像视频 / AAC 包 | 每个接收端视频 / AAC 包 |
|---|---:|---:|---:|
| 640×360，25 fps | 125 / 236 | 125 / 235 | 100 / 188 |
| 360×640，30 fps | 150 / 236 | 150 / 235 | 120 / 188 |

逐包比较每段输出与上游相应连续区间的压缩数据摘要，检查时间戳、首个关键帧和分辨率。六份文件均可独立解码。转推连接建立后从下一个关键帧开始，两轮均少了开头约一秒。录制每段比输入少一个 AAC 包。核对了本场结束后端口释放、两份录像登记和诊断中无接流码、管理口令、推流码及回环地址。

工作区默认通过 261 项，默认忽略 115 项，另按顶层用例去重通过 13 项专项检查。普通场景路径的九份输出解码 1,562 帧，旧房间、独立窗口和场景交换通过。Windows 格式和严格静态检查、两个 Mac 目标静态检查、MSI 9 个文件和节点包 7 个文件核验通过。Mac 已接入同一回环测试入口，尚未原生执行。

MSI SHA-256 为 `0ba2d6545d32dd3eb9ee441bd594ae021618907215ed1104a7fab1ab766d474a`，节点包为 `b34af82c91071ccd2c1dae549328e67550ebe954e2f1d4c4be1816bdb3a8e112`。

## 2026-12-20 · Windows 0.2.40 内测 · 备用视频故障与播出中更换

本机房间与独立工作台在遮挡期间可重新选择备用场景或使用内置暂停画面。每场限一个备用预载任务。准备结果与原场次和备用版本绑定，预载失败保留原画面。新副本从头播放，所有画幅在节目帧边界切换。替换不恢复声音，也不能解除来源中断保护。备用解码器报错时回退到内置暂停画面。解码队列持续缺块时，上一帧最多保留约 500 ms 的备用节目时间。[操作指南](../packaging/windows/studio.md#遮挡期间更换备用画面) · [复验方法](studio-output.md#备用视频读取失败与恢复)

### Windows x64 文件故障实测

使用本机两个 RTMP 接收器和 MP4 录像，540p25。通过 Windows 字节范围锁阻止读取独立临时目录中的三秒 MP4，文件内容不变。预读内容用完、下一轮重新读取失败时，节目切回内置暂停画面。再次加载仍被锁定的视频被拒绝。切到蓝色暂停卡后，旧版恢复请求和包含角色的备用场景被拒绝。解除文件锁后重新选择原视频，检查首帧和后续变色，再改用内置画面并手动恢复。

第二轮从上锁到控制端观测到回退为 2,173 ms，包含剩余预读内容播放时间。三份文件各有 253 帧视频和 472 个 AAC 包，时间戳连续。以下为每一阶段的起始帧，按零起始编号。

| 开始遮挡 | 读取失败回退 | 蓝色暂停卡 | 视频重新播放 | 主动选择内置画面 | 恢复主节目 |
|---:|---:|---:|---:|---:|---:|
| 30 | 105 | 127 | 150 | 197 | 219 |

三个输出的解码画面在相同帧切换，整个遮挡区间没有出现主画面。除进出点各五帧外，备用段 PCM 绝对峰值均为零，恢复后重新检测到 500 Hz 主节目音乐。另用独立工作台录制 152 帧，初选图片在第 41 帧出现，第 77 帧改为绿色暂停卡，第 112 帧恢复主画面。重开房间中控后验证了切回内置画面和拒绝过期恢复确认。

打包复验中三份文件各有 254 帧视频和 474 个 AAC 包，切换帧号与上表一致。从上锁到观测为 2,178 ms。核对了重载后的视频首帧与变色，备用中段峰值为零。软件测试另覆盖解码队列超时、旧任务失效、并发预载限制、受保护来源仍丢失时拒绝恢复，以及切换后旧确认失效。没有模拟整机掉电、物理磁盘拔除或永久挂起的驱动。

工作区默认通过 259 项，默认忽略 114 项。另按顶层用例去重通过 22 项专项检查，含 9 项媒体互通、独立工作台 6 项、旧房间 3 项、编码器、场景交换、窗口和 MSI 核对。默认路径的九份文件解码 1,562 帧。Windows 格式和严格静态检查、两种 Mac 目标静态检查、MSI 9 个文件与节点包 7 个文件核验通过。真实平台、设备长播、物理多节点和 Mac 实机仍待验。

MSI SHA-256 为 `59b35f9a499b73ba86c854f156d51ebefa041a01e1dd0876ea5cc2ab8ac6d3e4`，节点包为 `77c479495f157416384eced6072c227645e9c720e4d04fedc2a0f7a6288121b0`。

## 2026-12-20 · Windows 0.2.39 内测 · 自定义静音备用场景

从独立工作台或本机房间选取已保存场景，使用当时的副本。禁止采集与角色图层，移除纯音频，视频静音循环。媒体进程单独校验并预载，主画面和备用使用各自的播放时钟。自定义备用在 F6、受保护来源中断与整屏角色渲染故障时生效。无法取得备用媒体画面时保留内置暂停画面。独立窗口在受保护来源缺失或正在切场时禁用恢复确认。[使用说明](../packaging/windows/studio.md#自定义静音备用场景) · [复验方法](studio-output.md#备用场景验证)

### Windows x64 专用窗口验证

只有竖屏绑定受保护的测试窗口。隐藏后检查横屏接收、竖屏接收、本地竖屏 MP4 及监听。备用视频长三秒，含 1 kHz 声音和变色图案。解码后核对红、绿、再次变红，确认视频循环。恢复原窗口后仍保持备用，在遮挡期间切换主场景。缺失来源时的恢复请求和旧场景版本的确认均被拒绝。下表帧号从零起算，恢复帧为重新播出主场景的第一帧。

| 540p30 双路回环 | 隐藏到中控观测 | 进入备用帧 | 恢复帧 | 各文件视频帧 / AAC 包 | 备用中段 PCM 绝对峰值 |
|---|---:|---:|---:|---:|---:|
| 首轮 | 73 ms | 42 | 171 | 210 / 326 | 0 |
| 加入诊断类型核对后 | 37 ms | 41 | 172 | 212 / 329 | 0 |
| 打包复验 | 37 ms | 41 | 170 | 210 / 326 | 0 |

每轮三份文件的切换位置一致，音视频时间戳连续，均检查了 103 个静音监听块。原节目音乐在恢复后重新出现。隐藏到观测的时间包含控制端轮询，不能代表平台播放端延迟。

### 其他验证

- 独立工作台选择图片后旧检查失效，重新检查再录制。123 帧中第 41–81 帧为备用图片，按帧核对进出点。缺失图片在预检被拒绝。Windows 房间在启用自定义备用后重开控制端，读回实际备用状态并手动恢复。
- 终止专用测试角色子进程并验证自动重启，录像中连续 66 帧为指定备用卡。手动遮挡、真人接管和全局静音状态均保留。另测内置暂停画面、中文节目单暂停、过期命令拒绝和转场期间关闭原窗口。
- 打包后再次验证图片与角色重启。独立录像共 129 帧，第 41–88 帧为图片备用。角色中断后连续 65 帧为指定备用卡，真人接管和全局静音保留。备用素材失效时的状态变化有单元测试覆盖，运行中真实解码器损坏仍待验证。真实摄像头及显示器断开、平台观看、长播、物理多节点和 Mac 实机仍待验。

工作区默认通过 255 项，默认忽略 113 项。另按顶层用例去重通过 21 项专项检查，包括 8 项媒体互通、独立工作台 6 项、旧房间 3 项、编码器、场景交换、工作台窗口与 MSI 核对。默认备用路径的九份收流及录像解码 1,554 帧。Windows 格式与严格静态检查、两种 Mac 目标静态检查、安装包 9 个文件和节点包 7 个文件核验通过。

MSI SHA-256 为 `ae895304e0486e71bf6a153aead56e28b54a0c8cba9736defa1add829fd59b26`，节点包为 `7a8cc1ea7f065998bd3af677b6f462acf8a04f3396ab3c8a6de41e4ea2d52665`。

## 2026-12-20 · Windows 0.2.38 内测 · 播出中切换音频输入

独立工作台可把调音台预览的实体设备接入本场，Windows 房间可在节目混音区选择新设备。需核对原有音量和发送去向后确认。媒体进程按当前场次及混音版本接收操作。新输入收齐新鲜音频和预留量后，才在节目块边界替换对应一路。等待最长 8 秒。失败、超时和取消保留原输入。更换系统声音与建立节目监听互斥。选择只用于本场，诊断不写设备名或标识。[操作与测试步骤](sound-desk.md#播出中切换输入)

### Windows 本机试验

测试程序从独立采集进程订阅合成计数信号，分别代替麦克风与系统回环。设定两个输入增益均为 30%，推流只用麦克风，录像只用系统声音。横竖两个 RTMP 接收器和一份本地 MP4 全程运行。测试通过提前设置候选输入的截止时间模拟超时，没有停用原设备。以下为打包复验在各操作生效后 200–800 ms 内的解码 PCM 绝对峰值。

| 节目时间 | 操作 | 横屏 | 竖屏 | 录像 |
|---|---|---:|---:|---:|
| 2.00 s | 接入麦克风 | 9,957 | 9,957 | 0 |
| 3.12 s | 再接入系统声音 | 9,892 | 9,892 | 9,941 |
| 4.24 s | 切换系统声音超时 | 8,917 | 8,917 | 9,871 |
| 5.36 s | 只断开麦克风 | 0 | 0 | 9,985 |
| 6.52 s | 断开全部输入 | 0 | 0 | 0 |
| 7.76 s | 重新接入麦克风 | 9,960 | 9,960 | 0 |

两个接收端各收到 223 帧视频和 416 个 AAC 包，时间戳连续，未重连。单段录像解码 223 帧。另用发布程序和不存在的 Windows 端点，验证跨场次、过期版本和监听冲突的操作被拒绝，设备打开失败不停止录像。该段解出 82 帧视频及 151 个音频包。五轮发布程序音频自检均通过连续 96,000 个采样、替换、取消、拒绝旧版本和单路断开检查。

工作区默认通过 250 项，默认忽略 110 项，另按顶层用例去重通过 18 项专项检查。已验证中文语音和素材分轨、独立工作台九份收流及录像共 1,559 帧、旧房间控制、场景交换和窗口退出。Windows 格式与严格静态检查、两个 Mac 目标的静态检查、MSI 9 个文件和节点包 7 个文件核对通过。

MSI SHA-256 为 `80dd5882e6172cc963a86526dc15b38316c46cb8c8f907d8fb45266b31cd00d9`，节点包为 `e21a24dcc59d982ee871f7962017a239ba3f4a8fdbdfe26deb05ef410a492dd7`。以上没有访问实体音频设备。真实拔插、权限撤销、监听回声、平台长播与 Mac 实机仍待验。

## 2026-12-20 · Windows 0.2.37 内测 · 音频输入时钟校正

麦克风和系统回环在转换到 48 kHz 后各自观察缓冲余量，按节目时钟微调读取速度。预览与后台分别校正，独立混音路由按插值位置屏蔽重开前采集的声音。设备启动、清空或断流后重新建立参考值。工作台显示缓冲时长和当前校正量，本地场次按节目分钟保留完整块比例、缓冲范围、校正峰值及累计计数。断开时和最后不足一分钟的部分也会写入。诊断不写入设备名称、采集实例号或原始音频。[使用与复验](sound-desk.md#音频输入时钟)

### 合成信号与队列模型

Windows x64 发布程序运行五次 `--check-audio`。每轮共享进程检查中，节目端推流和录像各 96,000 点连续，监听无声。预览故意停读，丢弃 17,760–18,720 个旧采样，断开和重新接入均未中断节目。已有报告拒绝覆盖。

每轮另按两种帧率加速混音，每种各两分钟。模拟设备以 480 点分包，回调时间波动不超过 4 ms。每个脉冲与模拟时间轴上的预定时刻配对，共 480 组，没有丢失。下表为编码前的测量，五次结果一致。

| 节目帧率 | 模拟设备速率 | 脉冲数 | 绝对偏差 P95 | 最大绝对偏差 | 末次偏差 |
|---|---:|---:|---:|---:|---:|
| 25 fps | 48,048 Hz | 120 | 8.00 ms | 8.25 ms | +1.77 ms |
| 25 fps | 47,952 Hz | 120 | 8.23 ms | 8.52 ms | −1.88 ms |
| 30 fps | 48,048 Hz | 120 | 8.75 ms | 8.98 ms | +3.02 ms |
| 30 fps | 47,952 Hz | 120 | 8.60 ms | 8.90 ms | −2.90 ms |

四小时队列模型覆盖 25/30 fps、两种缓冲预留和 −1,000、−250、0、+250、+1,000 ppm 共 20 组。逐个节目块推进模拟计数，未发生缓冲溢出或缺块。读取后最少剩 465 点，最多剩 3,199 点。累计调整量与预设漂移的差值绝对值最多 110 点。相同输入下模拟固定读取步长时，16 组非零偏差在第 21–378 秒内触及容量或缺块边界。此项只验证计数和缓冲行为。

### 回归与交付

- 首轮断流回归发现补静音时已取走重置标记。现保留标记至首个完整输入块，复验断开、重新缓冲、恢复和权限撤销。新增跨分钟、尾段与设备标识脱敏检查。
- 调音台三份 WAV 核对 45 个频率读数、静音和 200 ms 延迟。中文合成在沙箱中返回 0x800455A0，使用同一测试程序在本机重跑通过。独立接收和解码验证中文角色语音在推流、录制和本地监听之间切换。独立工作台九份文件共解码 1,563 帧，另从中断副本恢复 50 个视频帧与 91 个音频包。
- 工作区默认通过 246 项，默认忽略 108 项，另按顶层用例去重通过 18 项专项检查。格式、Windows 严格静态检查、两个 Mac 架构目标静态检查、独立窗口、三份场景包与 24 张预览、MSI 9 个文件和节点包 7 个文件通过核对。实际声卡、拔插与回声、设备长播、平台播放及 Mac 实机仍待验。

MSI SHA-256 为 `4c69e4ae879ae9e69a19d32f3810ee9d8b2a8ada4e757b4a834adeca860c41b8`，节点包为 `2821ce55fd6bda144cb4b898d8d6c812b9813daa54e4a2dabc937859d10b4c81`。

## 2026-12-20 · Windows 0.2.36 内测 · 单画幅硬件编码中断与恢复

使用硬件编码时，每个画幅单独持有编码器，最多处理一帧。节目线程给全部画幅共用 55 ms 等待时间。超时后舍弃迟到的数据，报错后在原线程重新打开同一设备。恢复时先输出视频配置和当前节目关键帧，故障画幅录像另起一段。工作台和旧房间中控显示中断次数、跳过帧数和恢复耗时，场次与脱敏诊断保留画幅及故障类型。[复验方法](endurance.md#单个画幅编码中断)

### 画幅隔离

Windows x64，Intel Arc Graphics，Quick Sync H.264，540p25，两个独立 FFmpeg 回环接收器。先在测试进程中让竖屏编码线程暂停 480 ms，期间请求紧急备用。退出备用后模拟编码调用失败，实际销毁并重新打开竖屏硬件编码器。改录横屏后再让竖屏暂停 480 ms。发布程序没有故障注入入口。

| 测量项 | 首轮三次故障 | 打包复验 |
|---|---:|---:|
| 发现中断到提交恢复关键帧，依次计时 | 480、396、480 ms | 477、400、463 ms |
| 横屏连续视频帧 / AAC 包 | 292 / 545 | 291 / 543 |
| 竖屏收到 / 跳过的视频帧 | 256 / 36 | 256 / 35 |
| 竖屏三段录像的帧数 | 62、57、37 | 62、57、36 |
| 后续横屏单段录像的帧数 | 92 | 91 |

两轮均核对了横屏音视频时间戳、零重连、竖屏三处中断后的关键帧、紧急备用回执和解码画面。第一次恢复后的前十帧没有重新出现过期色条。四段录像全部可解码。统计不包含故障发现之前的等待、网络与平台播放耗时。这是硬件实编配合模拟故障，尚未测试显卡重置、驱动永久挂起或多画幅同时失效。

### 正常发送与回归

- 720p25 硬件双路回环持续发送至少 125 秒，每路解出 3,368 个视频帧、6,313 个 AAC 包。134 组提示音与闪帧的绝对偏差 P95 均为 0 ms，未观察到漏帧、重连或前后段偏差变化。
- 独立工作台用硬件与系统默认分别复验九份输出，解码视频共 1,553 帧和 1,562 帧。两次中断录像副本各恢复 50 个视频帧和 91 个音频包。另测写入停顿、低空间和部分写入失败，两路各解出 616 个连续视频帧，写入停顿 3,500 ms。
- 工作区默认通过 241 项，默认忽略 106 项。Windows 格式、严格静态检查与两种 Mac 架构目标静态检查通过。已核对本地窗口、旧房间、场景交换、编码、MSI 内 9 个文件及节点包 7 个文件。其他显卡、真实平台观看、正式签名、物理多节点长播与 Mac 实机仍待验。

MSI SHA-256 为 `1606b6d617990f23fda29ccdf7f7957c4409bba4c4ece7e7afbbcefb9294a149`，节点包为 `c186fe7f626d32bc18e65b3b758452cabc0dd390c8b3e499a03e3afece7b4faa`。

## 2026-12-20 · Windows 0.2.35 内测 · H.264 硬件编码

本机房间和独立工作台可读取 Windows Media Foundation 的硬件编码器。保持系统默认和既有软件编码器标识。显式选择只匹配当前设备，缺失时停止开播检查。检查阶段按实际画幅同时试编码，在全部画幅建立后再核对连续四帧。[操作说明](../packaging/windows/studio.md) · [硬件复验](studio-output.md#windows-硬件编码) · [双路持续发送](endurance.md#持续发送)

### 实机与测量

Windows x64 构建 26300，Intel Arc Graphics，驱动 32.0.101.8991。选择 Intel Quick Sync Video H.264 Encoder MFT。媒体程序 SHA-256 为 `43504453c1aa17c76d320ab127a3b642f14d29a0e12ee5c0c22d2e709e65f777`。

- 该驱动在收到输入前没有提供序列头。程序先用独立黑帧读取 SPS/PPS，处理格式变更并清空预热输出，再请求首个节目关键帧。初次测试发现发送结束时尚有一帧排队，改为每个节目时刻等到对应画面后再发送音频。缓冲多帧才能返回的设备无法通过当前低延迟检查。
- 540p、720p、1080p 分别按 25 与 30 fps 同时编码横竖屏，各输入三秒节目内容。六组共 990 帧，逐帧核对时间戳。25 fps 每路 75 帧，关键帧序号为 0、12、37、62。30 fps 每路 90 帧，关键帧序号为 0、15、45、75。此项核对编码数据，不用于判定实时容量。
- 独立解码三份硬件录像，540×960 25 fps、1280×720 30 fps、1080×1920 30 fps 各有 63、76、76 帧。末尾音视频包时间戳相差 27、47、47 ms。另验证系统软件编码器三组规格以及无效标识拒绝开播。
- 工作台分别使用硬件和默认编码，各核验九份收流与录像，解码视频分别为 1,563 和 1,565 帧。检查 30 fps 横竖屏同时发送、静音备用、恢复、淡化、竖屏停用再启用和改录竖屏。两组本机录像各取得 6 对音画事件，绝对偏差 P95 为 0 ms。中断恢复各另解码 50 帧视频和 91 个音频包。

双路测试使用本机色条、闪帧和提示音，横竖屏各有一个回环 RTMP 接收器。每轮要求稳定发送至少 125 秒，包含连接和采样余量的实际测试窗口约 135 秒。独立解码两路并检查逐包时钟，均无重试、漏帧或积压丢包。下表中各路数据在同一轮相同。

| 轮次 | 每路视频帧 | 每路音频包 | 每路音画事件 | 绝对偏差 P95 | 前后段偏差变化 | 进程工作集采样峰值 |
|---|---:|---:|---:|---:|---:|---:|
| 首轮 | 3,369 | 6,314 | 134 | 0 ms | 0 ms | 207.5 MiB |
| 增加实际节目配置核对后 | 3,368 | 6,313 | 134 | 0 ms | 0 ms | 207.8 MiB |

工作区默认通过 239 项，忽略 105 项。另按顶层用例去重通过 16 项专项检查。Windows 格式和严格静态检查、两种 Mac 架构目标静态检查、独立窗口启动退出、场景交换、旧房间控制、MSI 9 个文件与节点包 7 个文件核对通过。MSI SHA-256 为 `edc41d95fc0359616bb7a83125945c99575955fc19ae468b17d376bc1b514214`，节点包为 `7659fb9039ce430e855a5cffc8554f5e54bcff0651eb1f5d7c970bda6db532d3`。

本次没有测量显存或硬件实际利用率。其他厂商编码器、驱动变更、真实平台与采集设备长播、物理多节点和 Mac 实机仍待验。

## 2026-12-20 · Windows 0.2.34 内测 · 用户资料还原与安装回退

本机私有备份包含房间、独立工作台、已导入的素材和已安装角色。程序按固定目录读取，按文件内容和角色包摘要核对清单。SQLite 使用快照纳入已提交的 WAL 数据。工作台和本机场次占用资料时阻止备份，禁止直接覆盖已有目录。还原先写入临时目录，校验数据库、场景、节目单和素材后再移入目标位置。凭据保持原用户的 DPAPI 密文。请仅使用自己的备份，场景跨机交换仍使用场景包。[操作与限制](../packaging/windows/studio.md#备份还原与版本回退)

### 实测结果

- 当前 Windows 用户，独立合成资料，安装路径含中文和空格。首次测试发现未使用过转推的新房间还没有身份记录，改为在测试资料中预置一对 DPAPI 加密的模拟凭据。随后实际安装 0.2.33，升级至 0.2.34，用已安装的程序备份、校验、拒绝覆盖、移开原件并还原。卸载重装 0.2.34 后再次卸载，安装 0.2.33，最后再升级至 0.2.34。核对各版本安装文件、开始菜单、桌面打开与退出、中文开场词、两套场景与素材、主持人节目单、角色包及身份密文和解密结果。最后卸载，未留下产品注册、安装设置或快捷方式。
- 使用本轮独立工作台实际生成的场次库，另行还原至空白测试目录，用 Node SQLite 只读逐行对照全部 17 张表。包括 5 个场次、63 条事件、7 条本地录像索引和 1 条恢复副本记录。外部录像文件不随备份复制。
- 工作区默认通过 239 项，默认忽略 104 项。另按顶层用例去重通过 13 项专项检查，含独立输出与恢复 5 项、旧房间 3 项、编码器、场景交换、工作台窗口、MSI 内容和实际安装各 1 项。场景交换核对 3 份包及 24 张预览，九份输出共解码 1,555 帧，另从中断副本解出 50 帧视频和 91 帧音频。Windows 格式与严格静态检查、两种 Mac 架构目标静态检查通过。

### 复验

在没有现存安装的测试机上，准备两版 MSI 及对应的 `.msi.sha256`，核对来源与摘要。下面的专项测试会真实注册和卸载当前用户产品，不重启系统。使用隔离的模拟资料，不需要平台账号。

```powershell
$env:ORANGE_TEST_MSI_PREVIOUS = (Resolve-Path target/installer/OrangeStreaming-0.2.33-x64.msi).Path
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.34-x64.msi).Path
$env:ORANGE_TEST_PER_USER_INSTALL = '1'
cargo test --locked -p xtask --test windows_msi per_user_install_upgrade_and_reinstall -- --ignored --exact --nocapture --test-threads=1
```

本次 MSI 内 9 个文件及节点包内 7 个文件核验通过。MSI SHA-256 为 `f00ae27317c98dec5cbaa62994739fa0abd7c1a4488cce1d5e281d229736d6ee`，节点包 SHA-256 为 `e115b505cadd4ac0aab084421914bb83cec046734a62fefa0af8409f1488bde1`。

开发机回退只覆盖以上相邻版本和模拟资料。尚未验证正式签名、干净系统安装、真实平台及设备长播、跨物理节点故障恢复或 Mac 实机与双系统交换。

## 2026-12-20 · Windows 0.2.33 内测 · 推流反馈与单路网络恢复

工作台、房间中控和团队中控新增建立连接、等待关键帧、对端探测与往返时间读数。场次历史和诊断可追溯初始故障原因及最后一次成功连接的耗时。每次新连接独立确认探测能力。收到匹配回复后，连续至少 8 秒没有新的探测回复或前进的数据确认才按反馈超时重连。未回复的目标只尝试四次探测，继续依靠断开、读写错误、超时或队列积压发现故障。[使用说明](studio-output.md#推流连接与恢复) · [本机复验](endurance.md#连接未断开但不再传输)

本机画幅按需请求新的关键帧，短时间内的多个请求合并。只有真正的关键帧可作为新连接起点。外部 RTMP 转推等待上游关键帧。待发包积压超过 1.5 秒时关闭该路旧连接，不追发整段积压。

### Windows 本机实测

两次运行均保持套接字打开，同时中断第二路的双向转发。每轮检测到重试后恢复转发，再独立解码接收文件。检测耗时与恢复耗时分别计量。

| 运行与轮次 | 开始丢包至检出 | 恢复转发至重新发送 | 恢复转发至解出画面 | 等待关键帧 |
|---|---:|---:|---:|---:|
| 第一次 · 1 | 9,913 ms | 1,048 ms | 1,111 ms | 3 ms |
| 第一次 · 2 | 9,225 ms | 1,048 ms | 1,106 ms | 20 ms |
| 打包复验 · 1 | 9,901 ms | 1,045 ms | 1,093 ms | 17 ms |
| 打包复验 · 2 | 9,228 ms | 1,048 ms | 1,109 ms | 3 ms |

- 首次验证历史时，测试把最新记录和最早故障配对，出现 31 ms 与 2 ms 不一致。修正测试的读取顺序后，以上两次均逐条匹配故障类型、连接与关键帧耗时，核对诊断中没有测试服务器地址与推流码。
- 打包复验的健康路未重连或漏帧，与单份本机录像各解码 645 帧，保持 40 ms 间隔。发生故障的接收端三段分别解码 27、45、45 帧。旧协议数据缺少新增统计字段时仍能读取。
- 另用横竖两路实测 145 秒。在第 57 秒终止竖屏接收器，约第 63 秒恢复监听，1,418 ms 后观察到新数据。健康横屏连续收到 3,627 帧。第 123 秒后测试主动增加 160 ms 音频延迟，144 组音画事件无缺失，前两分钟的绝对偏差 P95 均为 0 ms，最后 25 组为 160 ms。
- 本机 RTMPS 拒绝不匹配的主机名与证书链，恢复正确证书后 3.155 秒观察到重新发送。健康加密线路收到 591 个视频包、1,105 个音频包。30 fps 单独校准的横竖屏各 1,857 帧，音画绝对偏差 P95 为 0.042 ms。独立工作台的九份收流和录像共解码 1,584 帧，恢复副本另解码 50 帧视频及 91 帧音频。

### 构建与待验

工作区默认通过 236 项，默认忽略 104 项。按顶层用例去重另通过 19 项专项检查，包含网络与媒体互通 7 项、独立输出与恢复 5 项、旧房间控制 3 项、编码器、场景交换、工作台窗口和 MSI 核对各 1 项。工作区格式、相关 Windows 软件包及两种 Mac 架构目标的严格静态检查通过。

- `OrangeStreaming-0.2.33-x64.msi` 只读核对 9 个文件，SHA-256 为 `52a58c81451f37f648d90fb2d4b40d34acd6a27ecdd05104c55b33f188e95fc4`。
- `OrangeStreaming-Node-0.2.33-x64.zip` 核对 7 个文件，SHA-256 为 `7a88f10d3f976adc7c2ef14fdb07c0f6270c3a0ae774f31f489645f4c1f2fe29`。
- 本机发布构建的媒体程序 SHA-256 为 `c9ef6a17247f0eaea8c41a2467e0e4c0cead3094cbdc9fb7426748c02fc15de3`。

使用本机回环与合成节目。以上读数无法证明实际运营商网络或平台播放器的恢复时间。真实平台、长期运行与 Mac 原生行为仍需实测，Windows 包未签名且未安装升级。

## 2026-12-20 · Windows 0.2.32 内测 · 团队发送租约和接管计时

新版执行端与媒体程序协商 6 秒的发送许可。计时从发起数据库续约前开始，媒体进程同时检查本机时间与单调时钟。即使写入曾受阻，恢复写入时也必须有有效许可。数据库版本 13 从最近有效授权起保留 9 秒独占期。未协商的旧代次保留原有 30 秒失联判断。续约和结束操作同时核对节点、执行进程及代次。团队服务也能在全部执行端失联后回收房间与目标。[部署](../packaging/windows/team-service.md#发送租约和故障接管) · [复验](team-scenes.md#接管计时与隔离检查)

### Windows 同机接管演练

两轮分别使用 4 路 RTMP 和 2 路 RTMP 加 2 路本机 RTMPS 网关，均为两个团队、两个房间、四个独立接收端。每轮停止第一个团队的主监督进程，第二个团队继续播出。混合协议轮使用解压后的 0.2.32 节点包。上一版纯 RTMP 同类演练从终止监督进程至解码首个备用横屏画面用时 31.99 秒。本轮得到以下两次测量。

| 指标 | RTMP | RTMP 与 RTMPS |
|---|---:|---:|
| 最后授权至数据库判定失联 | 9.250 秒 | 9.198 秒 |
| 判定失联至新代次首次上报发送 | 0.497 秒 | 0.497 秒 |
| 故障目标横屏、竖屏的连接空档 | 9.173、9.173 秒 | 11.037、8.992 秒 |
| 停止原进程至首个可解码备用横屏画面 | 11.10 秒 | 12.87 秒 |
| 每路同时存在的连接峰值 | 1 | 1 |
| 健康团队两路连续视频包 | 946、946 | 926、1,001 |

- 本机转发器同时接受多个连接并计数。故障两路各有两个先后连接，健康两路各一个。混合协议轮在本机 TLS 网关解密后计数。逐包核对健康输出时间戳，未缩短故障后至少 31 秒的健康路观察时间。数据库、转发器与解码测试使用不同的计时起点。以上结果不能代表真实平台或物理双机。
- 另用受控色块窗口测试采集节点退出。两次观测到无本机授权的节点开始发送静音备用，用时 9.754、9.988 秒。两次均拒绝提前恢复主场景。
- 同时停止测试团队的全部执行进程，单独验证服务端清理。两轮分别在最后授权后 10.071 和 9.685 秒释放一个房间及两个目标。测试核对了预览和控制状态清除、旧协议宽限期及停止已中断排期的结果。
- 保持控制管道打开，停止有效续约并输入乱序和超长许可。受管媒体进程在有效期限后 64 ms 退出。接收端解出 154 个连续视频帧及 292,864 个音频采样点。
- 从 0.2.31 临时 PostgreSQL 17 数据库升级，旧排期计费覆盖保留。团队隔离、撤权、恢复旧库、节点重新加入、备用画面静音及计量验证通过。普通工作台 9 份收流和录像共解码 1,597 帧，中断录像另恢复 50 帧视频及 91 帧音频。

### 构建与待验

工作区默认通过 231 项，默认忽略 103 项。另按顶层用例去重通过 14 项专项检查，包括数据库与四路调度、媒体进程过期退出、MSI 核对、工作台窗口各 1 项，独立输出与录像恢复 5 项，旧房间控制 3 项，编码器及场景交换各 1 项。工作区格式、相关 Windows 软件包及两种 Mac 处理器目标严格静态检查通过。

- `OrangeStreaming-0.2.32-x64.msi` 只读核对 9 个文件，SHA-256 为 `216c9c7f8884c70d7c20b2964c362ebd245dafcf071a3c44714e6341b527f235`。
- `OrangeStreaming-Node-0.2.32-x64.zip` 核对 7 个文件，SHA-256 为 `729a6601880d1057cd771a6127bd8b4fe002958005c84c30a125f6ed9475bcd7`。

Windows 包未签名，未安装升级。Mac 原生运行、物理双机与跨主机时钟异常、真实设备、授权平台长播及观看端恢复仍待实测。

## 2026-12-20 · Windows 0.2.31 内测 · 团队播出节点的本机采集授权

在受信任节点前台运行 `orange-team-server.exe playout 线路文件 --bind-scene 场景摘要`，逐层选择来源并在终端确认。授权仅在本进程中有效，绑定线路与场景版本。服务按团队、房间、线路、场景摘要及节点心跳检查可用性。缺少匹配的在线授权时拒绝新的采集场景预约。已预约的节目在执行时优先分配给有授权的节点，未授权的替代节点只能播出备用内容。[部署与复验](team-scenes.md)

### Windows 与 PostgreSQL 实测

- 使用 0.2.30 节点包建立版本 11 的临时 PostgreSQL 17 数据库和已取消排期，升级至 0.2.31 的版本 12。验证历史账单覆盖状态、团队隔离、版本冲突、角色降级、撤权和备份恢复。核对场景传输时旧协议进程仍被拒绝。
- 在同机两台无授权逻辑节点旁增加第三台受控测试节点。它用测试专用选择器绑定自己创建的色块窗口。未绑定时不能直接选用该主场景，采集模板也不能用作备用。服务端、媒体和角色程序使用解压后的节点包，授权节点的调度进程使用同版测试二进制。真实前台终端选设备和输入确认文字尚未人工验收。
- 首轮测试，绑定节点退出约 31.5 秒后观察到未授权节点发送备用。节点包复验中，横屏和竖屏各解出 211 帧。均以静音备用起播，第 58 帧经确认切到主画面，第 106 帧因窗口隐藏自动遮挡并静音。提前恢复请求被拒绝，窗口重新可见后仍保留备用，二次确认后第 163 帧恢复。帧号从零起算。稳定段跳过两端各 200 ms 后检查节目提示音与备用静音。
- 结束唯一的授权测试进程后，约 31.28 秒观察到另一节点开始发送，未授权节点两路各解出 70 帧，均为静音备用，无法原地恢复主场景。此时长包括租约等待和重新连接。
- 独立的两团队四路接管演练中，故障团队的替代画面在约 31.99 秒后解码。另一团队两路各连续收到 1,071 个视频包。另核对排期停止、单路重连和用量记录。
- 普通工作台 9 份录像与收流文件共解码 1,584 帧，恢复副本另有 50 帧视频和 91 帧音频。同机往返核对 3 个场景包和 24 张预览。

### 构建与待验

工作区默认通过 229 项，默认忽略 102 项。另按顶层测试用例去重通过 19 项专项检查，包括数据库与调度集成、原生窗口 6 项、独立输出与中断恢复 5 项、旧房间控制 3 项、编码器、场景交换、工作台窗口和 MSI 只读核验各 1 项。工作区格式、Windows 相关包与两种 Mac 架构目标严格静态检查通过。

- `OrangeStreaming-0.2.31-x64.msi` 只读核对 9 个文件，SHA-256 为 `5e383fe387f9832326971bf75e9ebffad78051d69db75a3293d7128f92add12f`。
- `OrangeStreaming-Node-0.2.31-x64.zip` 核对 7 个文件，SHA-256 为 `13034249c334bd23ee8c3a2f56c5f7525de465a952e4c10fa787463f145b2ca9`。

上述测试仅使用本机回环与自建窗口。实体摄像头、显示器、现场操作员授权、真实平台、物理双机接管及持续运行仍待验收。Windows 构建未签名，本轮未安装升级。Mac 未在原生环境运行。

## 2026-12-20 · Windows 0.2.30 内测 · 评论选答与观看核验

独立工作台可为每个推流目标选择平台，按连接登记实际观看结果。YouTube 评论使用与团队采集器共用的只读客户端，独立工作台可单独连接已授权频道。新增昵称与正文筛选、去重、过期清理、撤回与禁言处理。运营人员选择问题后，本机模型生成待审稿，人工批准后才播报。历史面板显示最近 200 条选答，脱敏诊断记录每次选择、连接、审批时间和最后处理状态。[操作](../packaging/windows/platforms.md#独立工作台的观看核验与评论) · [复验](studio-output.md#受控评论复验)

### Windows 实测

- 本机 HTTP 测试服务分别模拟频道所有权不符、令牌过期、请求限流、分页游标丢失和撤销授权。拒绝非所属视频时未调用聊天接口。临时授权文件完成 Windows 用户加密保存、读取和拒绝覆盖测试。首次重放测试发现同一页先收到再被移除的消息也计入接收总数，现先处理删除与禁言，避免该页的无效评论挤掉待选项。
- 在测试场次中关闭普通手动提问的审核要求，评论问答仍然必须审核。用本机 `gemma4:26b` 回答虚构试播杯的问题。第一条在审核期间被聊天室撤回并取消。第二条经模拟编辑后批准，使用 Windows 中文合成音色播出。之后模拟授权失效，推流保持原连接，发送端未报告漏帧。
- 受控接收端在线时解码 1,439 帧并登记核验。结束后独立解码本机 RTMP 收流与 MP4 各 1,451 帧。两份文件在获准播报的音频起点前留出 250 ms 后检测到的 PCM 峰值均为 0，获准播报后均为 14,310。历史与诊断都能区分两次选答，第一条已取消且无批准时间，第二条已批准并完成本机播报。诊断未发现测试用的昵称、评论正文、消息编号、授权值、视频编号、模型稿、推流码或服务器地址。
- 普通双路、录像与素材测试的 9 份文件共解码 1,592 帧。中断恢复另解码 50 帧视频和 91 帧音频。验证了原房间重接与开播检查、独立窗口正常退出以及同机三个场景包和 24 张预览。

### 构建与待验

工作区默认通过 226 项，默认忽略 101 项。按用例另外通过 15 项专项测试，包含授权文件、评论重试、选答播报各 1 项，独立输出与中断恢复 5 项，旧房间 3 项，编码器、工作台窗口、场景交换及安装包只读核对各 1 项。格式和相关包的严格 Clippy 检查通过。

- `OrangeStreaming-0.2.30-x64.msi` 核对 9 个文件，SHA-256 为 `f602d26c90a744ac3728e55b934c4455a8a8d136d3a75375f07f689c929be474`。
- `OrangeStreaming-Node-0.2.30-x64.zip` 核对 7 个文件，SHA-256 为 `c85fd5c54097ec25b56f4b425ce40028049065d9e3a103c59d44e5c416728096`。

本轮未访问真实平台账号。待验项目包括频道授权与真实评论、平台观看端、实体音视频设备、团队服务端的真实频道联调和双机长播。Windows 包未签名，未安装升级。Apple 芯片与 Intel Mac 两种目标完成静态检查，未在 Mac 运行。

## 2026-12-20 · Windows 0.2.29 内测 · 独立工作台虚拟主持与真人接管

基础录制、推流和纯画面形象仍可直接使用。工作台可选择「本场启用主持」，即使在无角色场景开场也可以为后续切场预载一个角色版本。独立草稿保存主持设置、开场词、节目单、商品和知识，开播配置只包含已审核资料和所选版本的人设与音色。可暂停、继续、跳段、打断、人工插播或向本机模型提问。默认先审后播。F7 单向请求真人接管，不会打开麦克风或改变路由。交还角色需点击按钮。[使用说明](../packaging/windows/studio.md#独立窗口中的虚拟主持) · [测试与独立解码](studio-output.md#主持与真人接管复验)

### Windows 实测

| 场景 | 录制解码 | 首次讲解、续播、插播的 PCM 峰值 | 两次接管的媒体进程确认耗时 |
|---|---:|---|---|
| 小橘 2D | 236 帧 | 26,592 / 14,226 / 19,324 | 27 / 34 ms |
| 榛果 GLB | 235 帧 | 26,566 / 14,222 / 19,268 | 31 / 21 ms |
| Seed-san VRM | 243 帧 | 26,734 / 14,214 / 19,283 | 33 / 29 ms |
| 小橘与本机模型 | 700 帧 | 26,566 / 14,226 / 19,332 | 16 / 19 ms |

- 四份 720p、25 fps 录像逐包核对视频时间，解码 H.264 和 AAC。检查出场前、两次接管期间、交还后保留手动暂停的静音窗口。模型用例还核对了等待审核时的静音。17 个窗口的 PCM 峰值均为零。每份录像在六个时间点核对商品标题与字幕区域。
- 本机 `gemma4:26b` 根据已审核的虚构试播杯资料回答颜色问题。测试确认回答包含「橙」并带资料引用，模拟修改文案后批准播放，再用 F7 打断。交还后原插播没有重播。未接入实际观众或平台账号。
- 初次自动化运行在受限环境下无法调用 Windows 语音合成，后续在本机使用已安装的中文音色完成。首次模型测试发现暂停提示先于最后一块编码确认，前后位置相差 1,920 点。修正后先显示「正在暂停」，收到编码回执后再显示「已暂停」。加入确定性回归，修正后的模型用例和三种形象各复验两轮。
- 原有程序另连续接管 30 次，两路本地 RTMP 与录像各解码 955 帧，保持背景音。媒体进程交接确认 P95 为 53 ms，控制端为 58 ms。按请求前最后观测的节目时标测得角色语音残留 P95 为 40 ms，不能据此推断平台观看延迟。
- 普通直播九份文件共解码 1,602 帧。中断恢复另解码 50 帧视频和 91 帧音频。场景交换同机核对 3 份场景包与 24 张预览。

### 构建与待验

工作区默认通过 223 项，默认忽略 98 项。另按用例去重通过 23 项专项测试，涵盖 9 项原有主持与节目互通、2 项独立主持、5 项独立输出及中断恢复、3 项旧房间控制、编码器、场景交换、工作台窗口及 MSI 核对各 1 项。格式和相关包严格 Clippy 通过。

- `OrangeStreaming-0.2.29-x64.msi` 只读核对 9 个文件，SHA-256 为 `4fd8288928879f3d4a863bef92f53fd580287b45d4a5128e59742abb431f4d0f`。
- `OrangeStreaming-Node-0.2.29-x64.zip` 核对 7 个文件，SHA-256 为 `9b89b24e7452b564a9f9a3e3d4c9b8edecea1e7ccc8039bd94ba8294aa003f2b`。

两种 Mac 处理器目标通过静态检查。新增 Mac 中文音色枚举和可选主持复验，未在真机运行。Windows 包未签名且本轮未安装升级。实际麦克风、用户设备、平台互动与观看、多机长播及双系统迁移仍需验收。

## 2026-12-20 · Windows 0.2.28 内测 · 独立场次、录像恢复与现场控制

独立窗口新增「场次与录像」，可按名称、日期或编号查找最近 100 场，核对录像分段和发送质量，另存恢复副本并导出脱敏 JSONL。旧房间和独立工作台分别使用各自的历史目录。输出面板展示三路混音峰值、录像空间、写入积压、帧率和漏帧。F6 请求遮挡并静音，恢复需再次确认。F9 切入就绪的预览，支持 120–2,000 毫秒转场。[操作和复验](studio-output.md)

### Windows 实测

- 用临时目录中的测试节目启动独立媒体进程，确认正在录制时无法恢复文件。强制结束该测试进程后，工作台把场次标为 `worker_lost`，保留分段未完成状态。恢复操作重建 MP4 索引，副本重新出现在原场次。原件逐字节未变。独立 FFmpeg 解码得到 50 帧 25 fps H.264 和 91 帧 AAC。此次原件缺少完整索引，尾部无须裁剪。另有截断音视频包的专项测试。
- 工作台和旧房间使用相同房间号和场次编号的隔离测试通过。导出未包含测试标题、正文、主机名、目标原名、推流码或录像路径。已有文件原样保留。独立工作台窗口启动、画面检查与正常退出通过。
- 模拟工作台按键并核对实际两路 RTMP 收流与横屏录像。收起面板时按 F6，三份文件都从序号 105 进入备用，稳定段音频峰值为零，序号 164 恢复。在禁用切场快捷键时按 F9 未改变场景，重新启用后按 F9，三份文件均在序号 227 检出淡化，240 完成。序号从零起算，帧率为 30 fps。
- 九份收流和录像文件合计解码 1,597 帧，另计上述恢复副本。五对监看和收流图的 RGB 平均绝对差为 2.25–4.84。三轮共享音频自检、同机交换的 3 份场景包与 24 张预览均通过。

### 构建与待验

Windows 工作区默认通过 218 项，默认忽略 96 项。另按用例去重通过 29 项专项测试，包含 17 项录像、路由、备用和转场互通，4 项独立输出，1 项中断恢复，3 项原房间，以及工作台窗口、场景交换、编码器和安装包检查各 1 项。工作区格式和相关程序的严格 Clippy 检查通过。

- `OrangeStreaming-0.2.28-x64.msi` 只读核对 9 个文件，SHA-256 为 `c79e27d421cb784dd0b9dfe864883e4f673cf2491bdbc6002fbbf278e3b95b52`。
- `OrangeStreaming-Node-0.2.28-x64.zip` 核对 7 个文件，SHA-256 为 `b6c3a1861b6d1485f1b7779c6020938ddfd9f7e6cf491ad72a785120f6adb6f8`。

Windows 包未签名，未执行安装升级。两种 Mac 处理器目标通过严格静态检查。Mac 的在写文件保护、恢复登记与现场控制尚未在原生系统执行。真实设备、平台试播、断电恢复、长播与双系统迁移仍待验收。

## 2026-12-20 · Windows 0.2.27 内测 · 预览与节目共享音频

独立调音台和节目按房间、输入类型及所选设备复用音频采集进程。每个订阅有独立的读位置与缓冲。切换回正常音量时丢弃在途旧数据。输出面板标识共享、采集状态和重连次数，分别提供「断开预览音频」和「断开播出音频输入」。[操作与复验](sound-desk.md) · [打包版本的十轮自检记录](evidence/windows-0.2.27-audio.json)

### 实测结果

- 初版合成自检偶发重接到不同实例。改为到达通知并给共享输入留出一整块采样余量后，先连续通过 10 轮。打包后再次核对两个程序的文件摘要，另执行 10 轮，每轮耗时 2.693–3.183 秒。脚本最后还确认了程序拒绝覆盖已有报告。
- 预览停读 400 ms，预览队列丢弃 17,760–20,640 个旧采样点。清空后先静音，重新读到连续数据。断开预览 700 ms 后接回原采集实例。后台混音以 30 fps 处理 60 块，推流与录制通路各有 96,000 个连续采样点，监听全程为零。节目解除输入后下一块静音，预览仍收到新的合成采样，退出后端点释放。此项未写入声音文件或连接网络。
- 模拟采集服务退出的测试最初超时。修正预置模拟源在首个客户端重试前提前退出的问题后，两个读取端都先清空旧音频，随后连接到同一新实例，分别记录 1 次重连。还验证了慢订阅隔离、设备与房间隔离、消息长度限制和不可恢复的授权错误。
- 独立三路 WAV 验证了 45 项频率测量、静音与 200 ms 延迟。另用合成节目完成两路本机 RTMP 与文件回放。共 9 份文件、1,516 帧。横屏、竖屏和本地录像均在序号 104 遮挡、156 恢复、205 出现淡化变化。五对节目监看与收流画面的 RGB 平均绝对差为 2.25–4.84。窗口共享自检 5 次通过。同机核对 3 个场景包、24 张预览图。

### 构建与待验

工作区默认 214 项通过、95 项忽略。另通过 53 项专项用例，包含媒体互通 36 项、Windows 原生窗口 6 项、旧房间 3 项、独立输出 4 项及编码、工作台窗口、场景交换、MSI 只读核对各 1 项。初次界面测试仍查找旧按钮名，更新名称与自检入口断言后重跑工作区通过。格式与相关包严格 Clippy 通过。

- `OrangeStreaming-0.2.27-x64.msi` 核对 9 个文件，SHA-256 为 `42a66ff6ca5add758d9d5a350d24c1e84dec0df6c83d501023e43cb68d2f724d`。
- `OrangeStreaming-Node-0.2.27-x64.zip` 核对 7 个文件，SHA-256 为 `8f3d02e35c6ff0511b2c9b16aaf2fc5826f622cf56fc2efbe5b7c33e60945895`。

Windows 包未签名，未安装升级。Mac 开发版增加工作台应用声音排除，无法识别工作台时停止系统声音采集。两种 Mac 处理器目标通过静态检查，未在 Mac 上链接或运行。实体设备、监听回声、插拔、权限撤销、授权平台、长播、多机接管及双系统迁移仍需实测。

## 2026-12-20 · Windows 0.2.26 内测 · 节目监看与窗口采集恢复

从独立编辑器的输出面板可以查看媒体进程的编码前画面，分别监看横屏和竖屏。编辑时的草稿和正在播出的节目分开显示。切场、切换画幅、进入备用或画面过期后，等待匹配的新图。收起面板会停止请求监看图。参见[操作与复验](studio-output.md)和[五组收流对照及窗口自检报告](evidence/windows-0.2.26-monitor.html)。报告为独立 HTML，可下载后离线打开。

### Windows 实测

| 项目 | 结果 |
|---|---|
| 共享采集 | 用最终版桌面程序执行 5 次[窗口采集自检](native-capture.md)。每次预览断开 715–716 ms，后台都观察到 3 次标记位置变化。重接时实例一致，窗口从 727 × 447 放大至 1002 × 614，最后释放成功。每轮 2.124–2.433 秒。 |
| 隐藏与还原 | 初次回归有一次还原后等不到预期颜色，原用例单独复跑 3 次均通过。修订后隐藏时释放旧会话和帧池，还原时核对原窗口、重读尺寸并重建会话。增强用例每次隐藏和还原 3 轮，包含隐藏时改色与缩放，核对录像对应帧。单独连跑 5 次及整组 6 项窗口测试均通过，整组中的还原录像连续解出 186 帧。 |
| 监看与收流 | 用 48 kHz 节目时钟匹配 30 fps 本机 RTMP 收流。横屏、竖屏、备用、恢复、淡化完成对应帧序号 90、102、108、168、222。缩放到监看图尺寸后，RGB 分量平均绝对差依次为 2.77、4.84、3.25、2.25、2.26，量程 0–255。该值不衡量传输延迟。 |
| 双路与本地录像 | 横屏收流 398 帧，竖屏收流 268 帧，单独重连后 98 帧。横屏和后续竖屏录像分别 301、68 帧。首次两路收流与横屏录像都在序号 104 遮挡、155 恢复、205 开始出现淡化变化，备用段去掉两端各 200 ms 后音频峰值为零。帧号从 0 起算。 |
| 独立录像与退出 | 暂停前后两份 MP4 各 166、70 帧，首段 6 组音画配对绝对偏差 P95 为 0 ms。控制端断开后正常收尾 56 帧，角色与素材合成 84 帧。独立编辑器另行启动并正常关闭。同机三目录往返验证 3 份场景包与 24 张预览图。 |

原始证据在 `target/interop/capture-release-0226-1797729379304`。其中 `output/output.html` 可回放 9 份文件，共解码 1,509 帧。`output/verified.json` 记录原件摘要，`output/monitor.json` 记录监看比对，`exchange/exchange.html` 可查看场景往返。模拟页面元素检查了 9 份回放的选择、9 次事件跳转、5 对监看图切换和 5 条自检记录，未人工验收浏览器播放。窗口测试进程号 19264，媒体互通进程号 4880。

### 构建与待验

Windows 默认通过 208 项，默认忽略 95 项。另按用例去重通过 53 项专项检查，包括媒体互通 36 项、原生窗口 6 项、旧房间 3 项、独立输出 4 项、编码器、独立窗口、场景交换和 MSI 只读核验各 1 项。上述重复测试和窗口自检不另计。工作区格式及相关包严格 Clippy 通过。

- `target/installer/OrangeStreaming-0.2.26-x64.msi` 核对 9 个文件，SHA-256 为 `ec1b35611b31086a179f0d95d5171803e1b7392c198281a627ee187cd4458d3b`。
- `target/installer/OrangeStreaming-Node-0.2.26-x64.zip` 核对 7 个文件，SHA-256 为 `b5c9cf7abfe63d36fecf34afb3b8b65323c500673912123b2b7072882cb23cfc`。

Windows 通过命名管道、Mac 开发版通过用户私有 Unix 域套接字接入同一视频采集订阅逻辑。Apple 芯片与 Intel Mac 目标均通过相关包和适用测试的严格静态检查，未在原生系统链接或运行。Mac 端权限、套接字和设备共享测试、双系统迁移仍待实测。音频采集另行管理。Windows 包未签名，未安装或升级。本轮使用自建窗口与本机合成信号，实体设备、授权平台试播、持续长播和物理双机接管仍待验收。

## 2026-12-20 · Windows 0.2.25 内测 · 独立窗口录像与多路推流

独立编辑器现在可以在没有角色、语音、OBS 或平台账号的情况下录制本地场景。支持 MP4、FLV、分段与暂停，最多 16 个 RTMP 或 RTMPS 目标，可为各目标选择横屏或竖屏。检查和正式启动分开执行，切换前会核对场景、设备、目标和设置。编辑器与旧房间分别保存历史、共同锁定本机推流目标。关闭独立编辑器会结束其输出。原直播间仍按原有方式允许后台运行。[输出操作与复验](studio-output.md)

### 验证结果

工作区默认通过 205 项，默认忽略 95 项。另按用例去重通过 53 项专项检查，包括 36 项媒体互通、6 项原生窗口采集、3 项原房间控制、4 项独立输出和编码器、独立工作台窗口、场景交换、MSI 只读核验各 1 项。Windows 工作区格式与相关包严格 Clippy 检查通过。已安装的 Apple 芯片和 Intel Mac Rust 目标均对媒体进程、桌面、角色、节目、采集及场次库执行了包含适用测试的严格静态检查。

| 本机测试 | 实际结果 |
|---|---|
| 单独录像 | 25 fps、720p 测试色条与提示音，没有网络目标。暂停与继续得到两份可播放 MP4，分别解出 165、70 帧。首段 6 组音画配对的绝对偏差 P95 为 0 ms。 |
| 30 fps 双路与录制 | 横屏收到 367 帧。竖屏第一次收到 228 帧，单路停用后重连收到 97 帧。横屏连接号保持 1，竖屏由 2 变为 3。期间停止本地横屏录像后另录竖屏，两份 MP4 分别解出 278、67 帧。 |
| 备用与切换 | 横屏、首路竖屏和本机横屏录像在从零开始的第 81 帧同时遮挡，第 132 帧恢复。避开前后各 200 毫秒后静音区 PCM 峰值为零。三份文件在序号 173 都检测到交叉淡化中的颜色变化，完成回执为序号 186。 |
| 失去控制端 | 只断开独立编辑器控制管道，不发送结束命令。媒体进程正常退出并生成可解码的 54 帧分段 MP4。此测试不覆盖断电或强制结束媒体进程。 |
| 素材与形象 | 从独立素材目录加载中文、图片和循环视频，叠加小橘透明图层，录制 84 帧。另验证四个内置角色在场景包往返中的横竖屏画面。 |
| Mac 适配 | 媒体进程使用 VideoToolbox 输出 H.264，AudioToolbox 输出 AAC，接入本地语音接口与独立历史目录。打包脚本增加媒体程序、编码器检查、本机录像、素材合成、控制端断开与可选双路回环。两种 Mac 架构均未在原生系统链接运行，尚未签名、公证或完成实机验收。 |

最终证据目录为 `target/interop/studio-release-0225-1797726399399`。九份文件共解码 1,410 帧，核对 H.264 视频包时间、首个关键帧、AAC 音频、尺寸及画面内容。接收器在断开时各报告一条 I/O 提示，均正常退出并通过独立文件解码。原日志一并保留，可对照[四小时回环记录](endurance-windows.md)。`output.html` 含本地回放，`verified.json` 记录原件摘要，`studio.png`、`host.png` 和 `switches.png` 分别为实际工作台、角色与切换对照图。用模拟页面元素核对九个文件选择和九次跳转，未人工验收浏览器播放。媒体互通和原生窗口专项进程号分别为 24964、10284。

### 构建与待验

- `target/installer/OrangeStreaming-0.2.25-x64.msi`，SHA-256 为 `2b56db308f122f60c4fce11b7ed5092b0ec24dbe19fc393e193877c042ff9246`。
- `target/installer/OrangeStreaming-Node-0.2.25-x64.zip`，SHA-256 为 `0e4201e5019f35921b8ae9c9ffab576fe78fd79ce1960fed48af6ccabe02b108`。

安装包与节点包均未签名，分别核对 9 个和 7 个文件，未执行安装升级。未连接用户平台账号或实际音视频设备。真实设备、授权平台、双系统往返和物理双机耐久仍需实测。Mac 的跨进程摄像头共享、房间与团队工作台尚未完成。

## 2026-12-20 · Windows 0.2.24 内测 · 独立调音台、试录与 Mac 音频输入

独立编辑器新增调音台。麦克风、系统声音与素材使用同一套节目混音和三路路由实现，可调整增益、静音、延迟、降噪、说话压低背景和限幅。默认不打开设备，真实输入需单独选择并连接。试听需要另行开启，新输入默认不送入监听。支持最多 10 秒的录制列试录，保存在内存中，明确保存后才写入新 WAV。独立窗口的设置不会改变在播房间。[操作与复验](sound-desk.md)

### 验证结果

工作区默认测试 202 项通过，默认忽略 91 项。另按用例去重通过 48 项专项检查，含媒体互通 36 项、原生窗口采集 6 项、旧房间控制 3 项、独立窗口、场景交换及 MSI 只读核验各 1 项。Windows 工作区格式及相关包严格 Clippy 检查通过。Mac 两种架构均通过 Rust 静态检查。

| 核对项 | 记录 |
|---|---|
| 调音台界面 | Windows x64 发布程序在临时目录启动双测试音模式，捕获 1402 × 964 的测试窗口。两个输入峰值约 −18.1 dBFS，合并约 −12.5 dBFS，监听为静音。采集线程释放后窗口正常退出。模拟点击另验证切场断开、保留未保存试录、丢弃和断开全部。 |
| 分路与延迟 | 合成 440 Hz、660 Hz、880 Hz 分别模拟麦克风、系统声、素材。三路 WAV 各有 480,000 个 48 kHz 单声道采样点，时长 10 秒，16 位 PCM。独立读取 WAV 后检查 45 个频率振幅，4–6 秒全静音，6 秒处麦克风延迟 9,600 点。检测并修复新测试音首次启用时多屏蔽 40 ms 的问题。三份文件均经 FFprobe 和 FFmpeg 严格解码检查。 |
| 静音与故障 | 验证旧设备回调隔离、时间戳跳变清队列、非有限值处理、积压限制、同一回环设备的播放保护。试录不会覆盖已有文件。UI 卡顿时超出追赶范围的时间段补静音，记录补入块数。 |
| Mac 开发路径 | AVFoundation 接入显式选择的麦克风，ScreenCaptureKit 只订阅系统音频并请求排除本进程。开发包加入麦克风和音频说明，构建脚本保存本机合成信号演练文件。只检查了编译、脚本语法和描述文件，没有在 Mac 实际申请授权、录音、运行或打包。 |
| 原有场景 | Windows 三阶段场景交换再次核对三份包与 24 张横竖屏预览。窗口隐藏与恢复、角色混播、场景转场、独立录像和双路回环回归通过。 |

证据在 `target/interop/mixing-0224-1797722100375`。其中 `studio.png` 为实际窗口，`mixer.html` 可切换三条合成信号文件和五个时间段，`stream.wav`、`recording.wav` 和 `monitor.wav` 为原始演练音频，`result.json` 与 `verified.json` 为混音结果与独立复查。使用模拟页面元素核对 15 种选择组合与对应波形，未做浏览器人工试听。场景对照页为 `exchange/exchange.html`。媒体互通、原生采集专项进程号分别为 13288 和 25072。

### 构建与待验

- `target/installer/OrangeStreaming-0.2.24-x64.msi`，SHA-256 为 `e656303a81aa576ef749044fec211b8ee8fe93d2b5c629237b86fde91e4df653`。
- `target/installer/OrangeStreaming-Node-0.2.24-x64.zip`，SHA-256 为 `22b73b14b8cc000726893999015496ab073cccd600b3861334cd930db246debe`。

安装包与节点包均未签名，分别核对 9 个与 7 个文件，未执行安装升级。测试未开启实体麦克风、扬声器或系统音频回采。设备授权、噪声、回声与延迟、默认输出更换和热插拔仍需两端实测。Mac 原生视频编码、录像和直播、真实账号试播与物理双机长播仍待完成。

## 2026-12-20 · Windows 0.2.23 内测 · 窗口采集自检和 Mac 视频来源

独立编辑器新增「窗口采集自检」。用单独的色条窗口检查颜色、运动、放大后的画面和资源释放，报告只保存测量结果。用户可在来源列表返回前取消操作。切换场景、换选图层或锁定图层均会放弃旧选择。解除全部预览绑定会清空当前编辑器里所有场景的本机来源，包括隐藏与锁定的图层。撤销和重做不会恢复已解除的绑定。正在播出的场景仍需单独切换或停止。[采集操作、权限和实机验收](native-capture.md)

### 验证结果

工作区默认测试 194 项通过，默认忽略 91 项。另按用例去重通过 48 项专项检查，含媒体互通 36 项、系统窗口采集 6 项、原有房间控制 3 项、独立制作窗口 1 项、场景交换 1 项、MSI 只读核验 1 项。最终工作台程序另执行 5 轮内置窗口自检。已核对格式、相关包严格 Clippy 及已跟踪差异。

| 核对项 | 实测或检查范围 |
|---|---|
| Windows 内置窗口自检 | Windows x64 26H2，Intel Core Ultra 5 135H。五轮均从 727 × 447 放大至 1002 × 614，放大前后各观察 6 个标记位置，移动距离分别为 145 和 200–202 像素。耗时 1,227–1,310 ms，采集均释放、进程退出码为 0。耗时从测试窗口初始化起算至取得结果，另检查关闭状态。 |
| 窗口与媒体回归 | 发布程序在隔离配置下打开 MP4，原生窗口 1402 × 964。橙色标记从横坐标 354 移至 663，工作台退出码为 0。另核对窗口隐藏、恢复、缩放、延迟保护、共享采集、转场中关闭和抠像。 |
| 选择与撤销 | 人工构造尚未返回的扫描请求，模拟 Esc、换选、锁定和删除图层，确认迟到结果无法更新绑定。用不启用设备的隐藏图层验证单独解绑、全部解绑与历史恢复。 |
| 跨电脑模板 | Windows 三个临时目录完成发送、编辑和回读，核对 3 份场景包和 24 张图片，编辑后与回读后摘要一致。另检查 Mac 窗口标识不会写入场景，窗口不可绑定为显示器。 |
| Mac 开发路径 | ScreenCaptureKit 窗口与显示器、AVFoundation 摄像头和共享预览接口已接入。两种 Mac 处理器目标的 Rust 代码及测试均通过严格静态检查。Windows 上测试了 BGRA 行跨度、尺寸限制、相机取帧节奏、旧回调隔离和静止画面刷新。Mac 原生权限、画面、缩放、断开恢复及完整直播尚未实测。 |

证据目录为 `target/interop/capture-0223-1797719963533`。最终程序的报告为 `final-1.json` 至 `final-5.json`，`studio.png` 是另行采集的测试工作台图，`exchange/exchange.html` 可对照四个角色的横竖屏预览。原生窗口和媒体专项测试的本机进程号为 27604 和 28776，相关证据保留在 `target/interop` 内。自检没有访问用户窗口、显示器或真实摄像头。

### 构建与待验

- `target/installer/OrangeStreaming-0.2.23-x64.msi`，SHA-256 为 `8ec080e34c6a219dabc7721bb79090bdfc019de99e5a56e1f3167313cc3b9204`。
- `target/installer/OrangeStreaming-Node-0.2.23-x64.zip`，SHA-256 为 `0ab9266ae1aa8c800c3519fd9b0433f96ea32505396b4e1968341c44a1732d95`。

MSI 只读核验 9 个文件，节点包核对 7 个文件。均未签名，未执行安装或升级。Mac 开发包暂以 14.0 为最低构建目标，已检查脚本语法和应用描述文件。Apple 芯片使用已安装的 Rust 目标，Intel 使用与工具链清单 SHA-256 一致的独立标准库检查。尚未在 Mac 上原生链接运行。系统音频、麦克风、实际开播、双系统交换、真实平台与物理双机耐久仍需推进。

## 2026-12-20 · 四小时本机双路基线完成

0.2.17 独立副本完成四小时横竖屏持续发送，测试进程正常退出。每路 360,196 个视频帧和 675,365 个 AAC 包通过时间戳与全程解码核验。两路分别识别 14,407 组同步信号，绝对偏差 P95 与首尾变化均为 0 ms。重试、跳帧和积压丢包均为零。工作集峰值 152.55 MiB。记录到 8 次节目帧率低于 24 fps，最低 19.36 fps。停止时两个接收器各有一次 I/O 告警，FFmpeg 对照测试也复现了该提示。已保留原始日志。

这是单机测试色条与提示音的受控结果。0.2.22 的短播、真实授权平台的四小时试播、双机四路 24 小时耐久分开记录。[硬件、测量、异常和复验](endurance-windows.md)

## 2026-12-20 · Windows 0.2.22 内测 · 本地媒体、素材试听与 Mac 解码适配

独立场景制作可预览 MP4、导入 WAV、MP3、M4A 并选择是否试听素材。试听默认关闭，只混合勾选「送入监听」的素材。切换场景或替换文件会停止试听。Windows 直播房间的预览保持静音。在独立编辑器底部可以检测本软件生成的测试信号录像，支持快检、完整分析和取消。[使用与复验](native-media.md)

### 验证结果

工作区默认测试通过 183 项，默认忽略 91 项。另按用例去重通过 48 项专项检查，其中媒体互通 36 项、窗口采集 6 项、桌面控制 3 项、MSI 只读检查 1 项、独立工作台原生窗口 1 项、双路 180 秒回环 1 项。Apple 芯片目标对桌面、角色程序、节目、采集和角色库执行了包含测试代码的严格 Clippy 检查。Windows 相关包严格检查、格式检查通过。

| 验证 | 观测结果 |
|---|---|
| 系统文件解码 | Windows 实际解码项目生成的 H.264/AAC 色条视频。核对 320 × 180 画面和提示音，在 1.36 秒处暂停 11 个节目时钟刻度，位置和画面保持，声音为零，恢复后前进一步，重新播放位置归零。 |
| 音画检测 | 18.56 秒校准片有 17 组有效配对。6 组同步，6 组声音晚 200 ms，5 组声音早 200 ms。偏差由测试素材事先设置。短片检测与取消测试均通过。 |
| 音轨与监听 | 44.1 kHz 双声道 MP3、M4A 转换为 48 kHz 单声道，取一秒样本均能检测到 440 Hz 和 660 Hz。复核 WAV 循环接缝、暂停、路由隔离、换文件停止、积压清除和重复重绘。接收试听数据的是内存队列，未开启物理设备。 |
| 工作台实际画面 | 临时配置打开带 MP4 的场景，独立窗口 1402 × 964。连续五轮捕获到色条，橙色标记移动 280–336 像素。每轮采集线程均已结束，工作台进程正常退出。 |
| 0.2.22 短播 | 两个本机 RTMP 接收端各解出 4,753 帧和 8,909 个音频包。每路 189 组配对，绝对偏差 P95 和前后段变化均为 0 ms，重试、跳帧和积压丢包均为零。目标时长 180 秒，含启动和采样边界的观测时长 190.1 秒。 |
| Mac 开发路径 | AVFoundation、AVAudioEngine 与跨平台时钟和音画检测已接入。旋转、镜像、行填充和边界用例在 Windows 验证纯 Rust 转换逻辑。Mac 打包脚本将调用本机验证并保存四份解码报告。尚未原生链接、解码、试听、安装或开播。 |

本地证据目录为 `target/interop/native-media-0222-1797716633730`。其中 `media.html` 内嵌校准片，附 `sync.json`、`movie.json`、`stereo.mp3.json`、`stereo.m4a.json`。已核对内嵌文件与测试原件一致，使用模拟页面元素验证 17 个时间跳转，未做浏览器人工播放验收。子目录 `window-83bae40af7ef49238d64a19088b86892` 保存五轮窗口图和运行日志。短播证据在 `target/interop/sync-soak-26760-1797717528604`。

### 构建与待验

- `target/installer/OrangeStreaming-0.2.22-x64.msi`，SHA-256 为 `f012048a386e3d91956d8bf94c3a7dafb1e3dbe2934c5a2e67da4c5cd8ee5752`。
- `target/installer/OrangeStreaming-Node-0.2.22-x64.zip`，SHA-256 为 `249a3f10dd69f5d1ccd448c4faa4d2995c702e88dce4000c3d5c2c9c5a884472`。

MSI 只读核对 9 个文件，节点包核对 7 个文件。两份构建均未签名，未执行安装升级。仍需验证真实设备和平台、跨物理机 24 小时隔离、Mac 原生构建与双系统场景交换。

## 2026-12-20 · Windows 0.2.21 内测 · 独立场景制作与 Mac 构建准备

Windows 工作台顶栏新增「独立场景制作」。宽窗口并排显示预览与图层属性，窄窗口上下排列。草稿与素材使用独立目录，修改时先验证再原子替换，重复打开、无效清单与损坏草稿不会覆盖原文件。普通直播房间与独立制作窗口共用场景编辑器。缺少设备绑定、角色或可播放预览时可以导出模板，导出仍须核验全部原始素材。开播仍需要就绪检查。[操作、构建与复验](scene-studio.md)

### 验证结果

工作区默认测试通过 175 项，默认忽略 91 项。另按用例去重通过 48 项专项检查，包括媒体互通 36 项、Windows 窗口采集 6 项、旧房间桌面控制 3 项、MSI 只读检查 1 项、工作台原生窗口 1 项、场景交换 1 项。多轮演练不重复计数。格式、相关包严格 Clippy 和已跟踪差异检查通过。

| 验证 | 观测结果 |
|---|---|
| 独立草稿 | 模拟真实控件点击创建场景、添加摄像头、开启来源保护、设置 200 ms 延迟，关闭后重读仍须绑定来源，模板导出入口可见。损坏媒体会阻止导出，已有文件不会被覆盖。 |
| 场景包交换 | Windows x64 三个独立临时目录。九个图层包括图片、中文、隐藏视频、带 120 ms 延迟的逻辑摄像头和 2D 形象。更改字幕、竖屏摄像头裁剪、横屏形象位置后回读，图层与预期相同。编辑后和回读后包的 SHA-256 均为 `f5d4b3df94f7cf49b6fd4310e2e14eee3a55f29efe593b53d62c6ddbf147bd0f`。摄像头仅为占位，未采集真机；隐藏视频按原始文件核对。 |
| 角色预览 | 每一阶段从独立角色进程获取小橘、赤栗、榛果、Seed-san 的透明图层，分别合成 1280 × 720、720 × 1280 图像。复核 Seed-san 的署名实际改变图像。对照页包含全部 24 份画面，模拟页面元素校验 24 种选择组合。未做浏览器人工验收。 |
| 实际窗口 | 本机原 OpenGL 工作台内部帧正常，但通过系统采集只能取得空白窗口。独立窗口改用 Direct3D 12，保留手动 OpenGL 备用。原有直播间显示方式未改。实测取得 1402 × 964 工作台窗口、中文与测试色条。 |
| 关闭采集 | 测试进程曾三次出现 `GraphicsCapture.dll_unloaded` 访问冲突。单独等待视频线程结束仍复现。加入事件注销、退出等待和保留系统图形采集模块后，先用测试进程连续通过五轮，再对最终 MSI 对应的发布文件连续通过五轮。每轮采集线程均正常退出，工作台退出码均为 0。另验证窗口隐藏与恢复、转场中关闭、预览与直播共享、抠像和延迟保护。仍需更多驱动和系统版本验证。 |
| macOS | 已分离房间、语音、凭据与系统采集的 Windows 依赖。独立编辑器、Metal 后端、角色进程、节目、采集接口与角色库在 `aarch64-apple-darwin` 目标通过全目标严格 Clippy 静态检查。开发打包脚本通过 shell 语法检查，应用描述文件已解析。尚未在 Mac 原生链接、签名、运行或交换场景。 |

证据目录为 `target/interop/exchange-0221-1797713906235`。其中 `final/exchange.html` 可对照发送、编辑和回读三阶段，`final/verify` 保存回读包、八张图与清单。`window-2fbf435acd7646f9824fe3a4fcf9a9ba` 保存最终工作台五次采集的 PNG 与测试日志。媒体互通和原生采集分别使用本机测试进程 22184、26284，收流证据保存在 `target/interop` 对应编号的目录中。

### 构建与待验

- `target/installer/OrangeStreaming-0.2.21-x64.msi`，SHA-256 为 `e855655aa34bd5adf3127ae200a50564cd96d4dfc8f283d5ef2c37281405f968`。
- `target/installer/OrangeStreaming-Node-0.2.21-x64.zip`，SHA-256 为 `ebe41c04b7ab389915f492a41d828bb82637bdbb9e38858671106b2373dffc07`。

两份构建均未签名。MSI 只读核对 9 个文件，节点包核对 7 个文件，未执行安装升级。Mac 版缺少设备采集、视频解码、系统音频、编码输出与完整直播间等能力。实机双系统迁移、真实账号试播及双机 24 小时隔离仍待验。

05:23:53 的 0.2.17 独立四小时回环基线采样已覆盖约 11,810 秒。两路累计重试、漏发和积压丢包均为零。2,361 个双路采样窗口中有 8 个节目帧率低于 24 fps，最低 19.36 fps，集中在构建期间。仍需收流端全程解码和音画偏差验证，未计为长播通过。

## 2026-12-20 · Windows 0.2.20 内测 · 团队直播中切换备用、接管与恢复

团队直播中控支持从普通场景或含角色的场景切到预载静音备用。未配置备用时可使用内置暂停画面。主场景在后台继续播放，恢复前须再次确认。切换停止当前语音，备用时拒绝角色插播。接管后由运营确认是否恢复，避免重放上一代的开场词和节目单。[操作和复验方法](team-scenes.md)

### 验证结果

默认测试通过 171 项，默认忽略 89 项。按用例去重后另通过 63 项专项检查，覆盖 36 项媒体、6 项窗口采集、3 项本机桌面控制、12 项中文播报与节目单、1 项 MSI 核验和 1 项 PostgreSQL 综合测试及其调用的 4 项工作台检查。场景测试使用从交付 ZIP 解压的服务、媒体与角色程序，在独立 PostgreSQL 17 临时库验证 0.2.19 到 0.2.20 的版本 10 → 11 迁移。未操作已有用户数据库。

| 本机回环演练 | 横竖屏各自解码结果 |
|---|---|
| 普通场景 | 各 177 帧，帧序号 67 切到绿色静音备用，114 恢复。无默认角色。 |
| 强制终止主节点 | 31.769 秒后控制端观察到下一代发送。新连接先播静音备用，序号 78 恢复，各 171 帧。旧节点操作被拒。第一代计量只记录最后检查点的 169 帧，比实际收到的少 8 帧，第二代 171 帧。 |
| 透明角色 | 各 231 帧，序号 68 进入备用，114 恢复。避开切换两侧各 200 毫秒，备用段解码 PCM 绝对峰值不超过 2。备用期间插播被拒，恢复后可听到新发中文播报。 |
| 未选备用 | 各 159 帧，序号 43 切到内置暂停画面，89 恢复。只读账号无权切换。 |
| 故意损坏主包 | 各 93 帧，全程为静音备用。主场景不可恢复，需要修复后重新排期。 |
| 原有角色排期 | 两团队两房间四个回环接收端。健康房间两路各收到 1,043 个连续视频包，故障侧 32.65 秒后解出接管首帧。 |

帧序号从 0 开始。两路均为 25 fps，1280 × 720 和 720 × 1280。7 次人工切换的媒体回执与两路实际画面相符，切换前后连接编号未变，时间戳连续。节点接令到提交目标画面耗时 14–53 毫秒。进程故障接管另计，平台播放端延迟待测。重复回执和过期控制、代次、撤权、旧节点隔离均已复核。

证据在 `target/interop/team-scenes-1797710985-27364`，含 `result.json`、10 份 FLV、横屏对照图 `host-switches.png` 和内嵌十路回放素材的 `switches.html`。已核对重封装后的分辨率和帧数，并用模拟页面元素检查五组案例、两种方向及 14 个跳转，未做浏览器人工播放验收。原有排期证据在 `target/interop/schedule-1797711090-21552`。

### 构建与待验

- `target/installer/OrangeStreaming-0.2.20-x64.msi`，SHA-256 为 `b85c986905981b99a5d8356a65691d19b834cb445629a4b8a5f17088ffaa0e8e`。
- `target/installer/OrangeStreaming-Node-0.2.20-x64.zip`，SHA-256 为 `5ed4b2a06f03467d66ad614cafbfbb63f0db082b60289c3df8e7aebdb0222bbd`。

两份构建均未签名，MSI 只读核对 9 个文件，节点 ZIP 核对 7 个文件。尚未执行安装和覆盖升级。04:18:32 检查时，0.2.17 独立副本的四小时双路基线采样覆盖 7,888 秒，两路未观察到重试或漏发。仍在运行，不能算作新版本或真实平台长播通过。真实采集设备和平台、两台物理机、24 小时隔离及 macOS 迁移仍待验。

## 2026-12-20 · Windows 0.2.19 内测 · 团队场景库、排期与播出节点包

工作台可以发布及下载场景包，为房间选择主场景和静音备用场景。提交排期后锁定两份摘要，后续修改房间不会改写已提交的节目。普通线路可以省略默认角色，普通场景不会继承房间开场词和主持节目单。角色混播要求版本匹配。没有在线且协议兼容的节点时不能提交场景排期。含活动采集源的场景目前可作为模板下载，远端节点不能直接接管工作台的设备。[交付规则与复验](team-scenes.md) · [节点快速部署](../packaging/windows/node-quickstart.md)

### 验证结果

工作区默认测试通过 169 项，默认忽略 89 项。另运行 63 项专项检查，包含 36 项媒体与校准、12 项中文语音与节目单、6 项窗口采集、3 项本机桌面控制、1 项 MSI 只读核验、1 项 PostgreSQL 综合测试及其调用的 4 项工作台检查。相同用例多轮复验不重复计数。工作区格式、相关包严格 Clippy 和已跟踪文件差异检查通过。

| 验证 | 观测结果 |
|---|---|
| 升级与权限 | 从 0.2.18 服务创建旧库并迁移至版本 10。此前的已取消排期保留原账单覆盖状态。对两个独立团队核对发布与下载权限、跨团队拒绝、撤权、幂等发布、旧房间版本冲突和备份还原。约 1.44 MB 的场景跨越数据库分块，下载和恢复后均核对摘要。 |
| 工作台传输 | 原生工作台客户端校验所选副本后改变原文件，发布仍使用确认时的副本。只读成员下载内置示例后逐字节一致，已有同名文件不会被覆盖。 |
| 从 ZIP 启动节点 | 直接解压节点 ZIP 并复核 7 个文件，使用其中的服务和媒体进程运行。未配置默认角色的线路成功播出小橘场景，横竖屏各解码 162 帧。房间在排期之后切回整屏模式，原场次保持原场景。数据库拒绝不支持场景的旧协议节点领取任务。 |
| 跨进程接管 | 主进程退出后 30.871 秒，控制端观测到下一执行代次重新发送。两路各解码 140 帧静音备用，两个画幅的主场景和备用预览均前进，旧代次预览失效。两次计量分别记录 159 和 140 帧。第一代强制中断造成最后一次计量与收流相差 3 帧，保留为部分计量。 |
| 透明角色与故障回退 | 角色版本不匹配时拒绝排期。选择匹配版本后，两路各解出 174 帧带中文开场声音的透明角色场景。损坏临时库中的主包后，执行端在第一代直接发送指定的静音备用画面，两路各 94 帧。 |
| 原有排期回归 | 两团队、两房间、四个受控接收端。当一个角色播出进程退出时，健康房间两路分别收到 1,082 个连续视频包，测试端在 32.09 秒后解出备用首帧。排空、接管预览、角色版本和用量账单一并复验。 |

ZIP 实测证据位于 `target/interop/team-scenes-1797709314-3240`，含 `result.json`、八份 FLV 收流文件、主场景和混播角色的对照图及横屏 MP4。旧版排期回归位于 `target/interop/schedule-1797708990-13512`。本次为一台机器上的独立节点进程和回环接收器。跨物理机、广域网、大文件上限、真实账号与 24 小时隔离验收仍待验证。

### 构建

- `target/installer/OrangeStreaming-0.2.19-x64.msi`，SHA-256 为 `2f596992164cf3472af1ac0e748b49c71e1cc9e54552f1ddea8cd8dcf8023762`。
- `target/installer/OrangeStreaming-Node-0.2.19-x64.zip`，SHA-256 为 `b7f448df03abec77bf5a8e1f09b5d32cd76f035b7367c2985e3ad64e84c9afd1`。

两份构建均未签名。MSI 已只读核对 9 个文件，未执行安装或覆盖升级。使用 `cargo xtask package-node` 生成独立节点 ZIP，含三个程序、服务部署说明、节点说明、示例线路和校验清单。数据库升级检测使用一次性测试库。未操作用户已有数据库。0.2.17 独立副本的 4 小时双路测试仍在执行，03:43:41 核对运行句柄时采样已覆盖约 5,798 秒，两路均未观察到重试或漏发，尚未完成全程核验。

## 2026-12-20 · Windows 0.2.18 内测 · 录像空间、故障隔离与重录

工作台支持配置磁盘预留值、显示待写包数和字节数、最慢写入时间及预计可录时长。录像失败后，可改用另一个可写目录继续本场录制。一次失败任务可以在后台收尾。录制编号可阻止旧的中控操作误停新录像。场次历史与脱敏诊断分别保留每次尝试的结果。[操作说明](../packaging/windows/studio.md) · [故障测试步骤](endurance.md) · [边界和时序](scenes.md)

### 验证结果

默认测试通过 168 项，默认忽略 89 项。另行执行其中 60 项专项验证，含 35 项媒体与校准回归、12 项中文语音与节目单、6 项窗口采集、3 项桌面与进程联调，以及安装包只读核对、跨分钟断线、存储故障注入和 Windows 文件锁各 1 项，均通过。格式、七个相关包的严格 Clippy 与已跟踪文件差异检查通过。

**存储故障注入**　优化构建的测试二进制使用本机节目时钟、真实 H.264 和 AAC 编码、两个 127.0.0.1 接收端及临时房间。只有测试代码可模拟写入停顿、低空间读数和部分写入后返回磁盘已满。发布程序不含这些注入入口。

| 用例 | 观测 |
|---|---|
| 慢写入与换目录 | 注入 3,500 ms 停顿，采样时已等待 2,041 ms，队列 146 包。最终达到 192 包上限，数据量峰值仅 91,682 字节。相同目录重启被拒绝，换目录后在原任务收尾期间成功开始录制。另用大包验证 16 MiB 字节上限。 |
| 预留值触发 | 设置 64 MiB，注入 48 MiB 剩余空间。收尾时保留已有两段，没有因为滚动规则清理前段。发布版预检另用超过本机可用容量的 1 TiB 预留值验证拒绝开播。 |
| 部分写入与恢复 | MP4、FLV 分别写入半个待写块后收到磁盘已满错误。恢复副本分别解出 12、17 帧。原文件字节未变化。 |
| 隔离与恢复 | 同一场节目先后启动六次录制，最后一次执行三轮暂停与恢复。横、竖屏网络文件分别连续解出 616 帧，均无重试、漏帧或积压丢包。13 个完整分段全部独立解码。 |

本机证据为 `target/interop/storage-17776-1797705674612` 下的 `report.html`、`result.json`、`diagnostics.jsonl`、`wide.flv`、`tall.flv` 和各段录像。预检结果位于 `target/interop/preflight-13816-1797706051962/checks.json`。

**发布版系统写入错误**　Windows 文件锁测试只锁定本次创建的临时录制文件。两种容器均报告写入失败，恢复的 MP4 和 FLV 分别解出 43 和 44 帧。重录产生 44 帧，旧停录命令被拒绝。健康网络端连续解出 194 帧，零重试。证据目录为 `target/interop/recording-locked-26736-1797706363485`。另在 `target/interop/sync-timeline-26232-1797705993232` 重跑 145 秒的跨分钟断线测试，健康路收到 3,628 帧视频。

### 安装包与待验项

安装包 `target/installer/OrangeStreaming-0.2.18-x64.msi` 的 SHA-256 为 `674b64b1ea229cc33aeeb47ca9db2fb310fe947c094db52430b3faeaab3264e5`。已复算校验值并只读核对 9 个包内文件，未签名、未实装。实际整盘写满、突然拔盘、断电、真实账号、摄像头与音频设备、独立节点耐久及 macOS 迁移仍待验收。

0.2.17 独立副本的 4 小时本地双路基线仍在运行。北京时间 02:53:22 的最近采样覆盖 2,781 秒，横竖屏均无重试、漏帧或积压丢包。只记录为阶段观测，未完成全程和收流文件核验。

## 2026-12-20 · Windows 0.2.17 内测 · 分钟质量、连接故障和长录像检测

「场次记录」按目标显示每分钟码率、帧率、队列峰值、漏帧、积压丢包与连接中断。多次重试按一次故障记录，区分初次连接失败和已开始播出后的中断。恢复以重新发送媒体数据为准。脱敏诊断可导出全部已保存的分钟与故障记录。

单文件 MP4 同步检测新增完整文件模式，最多检查 24 小时。可选中某一分钟查看具体闪帧和提示音，也能定位没有有效配对事件的分钟。默认快检仍只看前 120 秒。[操作指南](../packaging/windows/studio.md) · [质量统计口径](scenes.md) · [耐久测试与复验步骤](endurance.md)

### 验证结果

工作区默认测试通过 167 项，默认忽略 87 项。另行执行 59 项专项验证，含 35 项媒体与校准回归、6 项窗口采集、12 项中文语音与节目单、3 项桌面与进程联调、1 项安装包只读核对、1 项跨分钟断线测试和 1 项短时持续发送测试。重复试验不重复计数。格式、七个相关包的严格 Clippy 与已跟踪文件差异检查通过。以模拟事件验证了 24 小时、1440 个分钟窗口与后段漂移，未计作真实时间耐久验证。

| 场景 | 结果 | 本机证据 |
|---|---|---|
| 发布版双路回环与断线 | 720p25 运行 145.178 秒，竖屏接收进程在第 57 秒附近停止。两次重试合并为一次中断，发送侧从第 57.182 秒到第 64.038 秒共 6.856 秒。重新监听后 1.217 秒观测到接收文件出现媒体数据，事后完整解码 2,029 帧视频和 3,802 包音频。该时间不是平台播放器恢复时间。 | `target/interop/sync-timeline-30980-1797704132545` 下的 `report.html`、`diagnostics.jsonl`、`after.flv` |
| 健康路与资源 | 同次横屏接收 3,629 帧视频、6,802 包音频，时间戳连续，零重试、漏帧和积压丢包。媒体进程工作集峰值约 139.18 MiB，平均单核等效 CPU 44.28%。未测显存。 | 同目录 `healthy.flv`、`metrics.jsonl`、`result.json` |
| 故意在后段增加声音延迟 | 第 123 秒后增加 160 ms 延迟。前两分钟快检 P95 为 0 ms，完整文件 P95 为 160 ms。三分钟内分别配对 59、60、25 次，第三分钟检测到 21 次偏差超出 100 ms。独立解码核对了事件。该样本用来验证异常检测。 | 同目录 `programme.mp4`、`sync.json` |
| 持续发送工具短测 | 请求 15 秒，含等待与余量实测 18.023 秒。两路分别从关键帧开始，各解出 451 帧视频、843 包音频和 17 个同步事件。 | `target/interop/sync-soak-15896-1797704363105` |

### 4 小时本机双路基线

北京时间 2026-12-20 02:06:59 使用独立副本启动，计划持续 14,400 秒，结束后还需完整解码。证据目录为 `target/interop/soak-0217-3429de54249f4a8baebd66685aaa8b4e/sync-soak-13828-1797703619144`。02:20:20 检查时进程仍在运行，最新指标覆盖 800 秒，双路重试、漏发和积压丢包均为 0。此时没有完整结果，不能记作通过。媒体进程副本 SHA-256 为 `b1392d7db7f7b6c5a3bec26e5dc8fcda31595776a3bb1dc1391bb629834e115a`。

### 构建与限制

安装包 `target/installer/OrangeStreaming-0.2.17-x64.msi`，SHA-256 为 `2d51052866a904728fe7b920a4a6ee1ccda675648e43f337e2349902c5675418`。已复算安装包校验值并只读核对 9 个包内文件，未签名、未实装。安装包构建重新编译后的发布版媒体进程 SHA-256 为 `b4e487d51ef0b75f9dd949b1e569808c494c9a266600ba9cb32afc1b6efc6e63`。上表使用重新构建后的版本，4 小时基线使用单独保留的先前构建。两次构建证据分开记录。

本机测试未使用实际账号、实体音视频设备或多节点。真实双平台 4 小时、双团队双节点四路 24 小时、硬件资源、安装升级和 macOS 迁移仍待验收。

## 2026-12-20 · Windows 0.2.16 内测 · 采集画面延迟与测试信号同步检测

摄像头、窗口、显示器图层可以分别增加 0–1000 ms 画面延迟。预览与节目独立缓冲，横竖屏共用同一节目采样点。在「场次记录」中可以分析本软件的全屏测试信号 MP4，查看每次提示音与白条闪现的偏差、绝对偏差 P95、前后变化和缺失提示，复制不含路径的检测数据。检测可以取消。[使用步骤](../packaging/windows/studio.md) · [计时和缓冲规则](scenes.md)

### 验证结果

工作区默认测试通过 163 项，默认忽略 85 项。另行执行其中 57 项专项验证，包含 35 项媒体与校准回归、6 项窗口采集、12 项中文语音与节目单、3 项桌面与进程联调和 1 项安装包只读核对，均通过。七个相关包的严格 Clippy、格式与已跟踪文件差异检查通过。

| 场景 | 实测结果 | 证据 |
|---|---|---|
| 已知音画偏差 | 两次录制中依次设置同步、声音晚 200 ms、声音早 200 ms。两种帧率各识别 19 个闪帧和 19 次提示音，去掉边界后各配对 17 次，分别测出 0、+200、−200 ms，独立 FFmpeg 解码与原生结果之差小于 6 ms。全段中位数为 0，绝对偏差 P95 为 200 ms，符合主动加入的偏差。 | `target/interop/sync-reference-13284-1797702254471` 下的 `25.mp4`、`30.mp4` 及同名 JSON |
| 同一窗口的两个图层 | 一个图层直接显示，另一个延后 400 ms。25 fps 录像中第 19、29 帧变绿，30 fps 录像中第 23、35 帧变绿。分别相差 10、12 帧，均为 19,200 个音频采样。 | `target/interop/sync-window-5136-1797702250792` 下的 `25.mp4`、`30.mp4` 及同名 JSON |
| 备用与来源丢失 | 25 fps 第 41 帧进入备用，58 帧恢复。30 fps 第 49 帧进入备用，70 帧恢复。恢复时直接显示新红色画面，没有重播之前的绿色帧。窗口关闭后，25 fps 录像的两个图层均在第 89 帧显示占位，30 fps 录像的两层均在第 92 帧显示占位。帧号从 0 开始。 | 同上 |
| 未加入偏差的回环基准 | 横竖屏 720p30 分别接收 1,859 帧视频和 2,902 包 AAC。每路对照 60 次音画事件，实测绝对偏差 P95 为 0.042 ms，首尾差 0 ms。这是本地测试信号短测。 | `target/interop/profiles-13284-1797702403915/minute.json` |

本机离线报告 `target/interop/OrangeSync-0.2.16.html` 内嵌四份录像和测量结果。两档帧率切换、正负偏差点位跳转、窗口片段跳转均通过脚本检查，内嵌录像与原文件逐字节相同。未在浏览器内人工验收播放。

首次窗口回归中，缩放后出现一次共享采集中断，原先只返回通用错误，无法确认当次具体系统错误。改为先尝试读取排队中的首帧，发生纹理尺寸不匹配时丢弃错误画面，等待新帧，并在原系统对象上复核尺寸。采集进程只传递预定义故障码，避免把设备信息写入诊断。修改后两轮 6 项 Windows 测试窗口联调都通过。未验证其他应用窗口、物理摄像头、显示器拔插和长播稳定性。

### 构建与复验

安装包 `target/installer/OrangeStreaming-0.2.16-x64.msi`，SHA-256 为 `68fc68c008ec468e5d8163ffe758f060e4b1bae0878c8ad2c23b473533a5dae8`。已复算校验值，并只读核对 9 个包内文件。未签名、未实装。以下命令需要 Windows 交互桌面及 FFmpeg、FFprobe，窗口测试只采集测试进程创建的色块窗口。

```powershell
cargo test --workspace --locked
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.16-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-media-worker --test interop -- calibration:: capture:: --ignored --nocapture --test-threads=1
```

同步检测最多覆盖选定 MP4 的前 120 秒，1 秒周期只能可靠区分小于半秒的净偏差。实体摄像头与麦克风的端到端时差、监听、平台侧延迟、长播漂移、安装升级和 macOS 迁移仍需独立验收。

## 2026-12-20 · Windows 0.2.15 内测 · 图层效果和内置绿幕示例

进入「直播中控 → 场景制作」，点击「添加绿幕示例」即可预览并编辑[小橘直播间](../assets/templates/OrangeLive.md)。示例随桌面程序提供，也可[单独下载场景包](../assets/templates/OrangeLive.orange-scene)。它使用项目自有的三秒预录动画，摄像头、麦克风、平台账号和 AI 均非必需。

新增绿幕及蓝幕抠像、边缘柔化、去溢色、亮度、对比度、饱和度、黑白、水平镜像、上下翻转、直角旋转、圆角和内边框。各画幅可以单独设置或复制效果，支持撤销和重做。预览、录像和推流使用同一套场景合成实现。[操作指南](../packaging/windows/studio.md) · [处理顺序与兼容性](scenes.md)

### 验证结果

工作区默认测试通过 155 项，默认忽略 83 项。另运行其中的 55 项，含 34 项媒体回归、5 项 Windows 窗口采集、12 项中文语音与节目单、3 项桌面与进程联调和 1 项安装包只读核验，均通过。格式、七个相关包的严格 Clippy 和已跟踪文件差异检查通过。

| 用例 | 结果 | 可复查内容 |
|---|---|---|
| 示例导入与迁移 | 用内置角色小橘生成 480×480、30 fps、三秒无声绿幕 MP4，打包两张图片、视频、图文和效果。导入独立的素材库后移除测试源目录，验证两个画幅的首帧和循环。与内置文件的 SHA-256 一致。 | `target/interop/effects-516-1797700440089` 下的 `OrangeLive.orange-scene`、`source.mp4` 和两张 `preview-*.png` |
| 横竖屏与录像 | 1280×720 与 720×1280 两个本机 RTMP 接收端和横屏 MP4 各解出 153 帧，时长约 5.1 秒。逐帧检查时间间隔、前景、星标镜像位置、绿幕残留像素阈值、圆角与替换背景。无效圆角参数被拒绝，场景版本不变。 | 同目录的 `landscape.flv`、`portrait.flv`、`OrangeLive.mp4`、`outputs.png` 和 `result.json` |
| 共享窗口隔离 | 仅采集测试进程自己的色块窗口。预览先抠除绿色，节目仍显示绿色。确认切场后从第 67,200 采样开始，录像显示蓝色背景与白边。关闭窗口后，第 96,000 采样观测到中性占位，亮度和边框不再作用于占位图。 | `target/interop/standby-window-key-12788-1797700730442` 下的 `window.flv` 和 `result.json` |
| 工作台和公共内核 | 模拟点击添加示例、预览、追加、撤销、复制和重置。检查旧场景序列化、无效参数、裁剪与 16 种旋转翻转组合、主体半透明边缘、蓝幕与绿幕、缓存更新、三种分辨率的横竖屏边框，以及共享帧不被修改。 | `apps/desktop/src/relay/scenes/tests.rs` 和 `crates/program/src/scene/effects.rs` |

### 回归中修复的问题

第一轮示例测试中，素材文件首个视频显示时间戳为零，但 Windows 原生读取器的前两个节目帧没有显示小橘。修复后，无音轨 MP4 的视频时钟按首个可解码画面对齐，每次重新打开或循环采用同一规则。带音轨的素材继续保留音画相对时差。示例的首帧与循环边界均已纳入解码核验。

首次窗口测试把 14 px 的边框缩小十倍后测色，两个采样行都混入背景色。复验改为直接截取原分辨率边框内部 8×8 像素区域，逐通道检查白色，并验证窗口关闭后这块区域也恢复为中性占位。五项窗口测试已全部重跑。

### 构建与复验

安装包 `target/installer/OrangeStreaming-0.2.15-x64.msi` 的 SHA-256 为 `db468d038a6c80d735fa0eeb27a9f479a3de4967c42896d4fc0230ed7b000d45`。已复算校验值并只读核对 9 个包内文件，未签名、未实装。内置场景包 SHA-256 为 `3ce6a25004d47ff905f7942661cfad8c3bef938b396deae143abc61825ffecc3`。以下复验需要 Windows 交互桌面、系统中文字体、FFmpeg 与 FFprobe。FFmpeg 只用于生成测试素材与独立收流解码。

```powershell
cargo test --workspace --locked
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.15-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-media-worker --test interop -- effects:: capture:: --ignored --nocapture --test-threads=1
```

绿幕视频与色块窗口使用可控颜色。真实摄像头、蓝绿幕光照不均、头发与半透明衣物边缘、复杂场景长播、真实平台观看端、系统安装升级及 macOS 迁移仍待验收。

## 2026-12-20 · Windows 0.2.14 内测 · 预览与后台共用视频采集

同一房间内，工作台预览和后台节目可同时订阅一个采集进程。Windows 版复用现有媒体程序，无需安装额外服务。窗口、显示器和摄像头彩色视频流按所选来源区分。图层裁剪、位置、尺寸和摄像头取帧上限分别设置。中控用「与预览共用采集」标出同一个采集实例。[操作步骤](../packaging/windows/studio.md) · [生命周期和故障边界](scenes.md)

### 验证结果

工作区默认测试 147 项通过、默认忽略 81 项。另行执行其中的 53 项专项检查，含 4 项 Windows 窗口采集、33 项媒体回归、12 项中文语音与节目单、3 项工作台控制和 1 项安装包只读验证，全部通过。格式、七个相关包的严格 Clippy 与已跟踪文件差异检查通过。新增验证覆盖来源和房间隔离、拒绝重复采集进程、身份校验失败不打开设备、模拟摄像头共用、采集停顿、慢订阅者隔离和最后一个订阅者离开后的退出。下表中的真实窗口均为测试进程创建的色块窗口。摄像头用例注入模拟画面，未打开实体摄像头。

| 验证 | 观测结果 | 本机证据 |
|---|---|---|
| 工作台采集接口与发布版媒体进程跨进程共享 | 先预览全屏，再用同一测试窗口准备画中画。关闭两个预览订阅 600 ms，后台无采集异常。重新订阅、正式切场后，前后采集实例编号一致。停止媒体进程 550 ms 后，保留的预览仍有画面。按 25 fps 逐帧检查 MP4，前 29 帧保持全屏，自 55,680 采样开始的 23 帧为画中画。 | `target/interop/standby-shared-window-20332-1797698917853` 下的 `shared.mp4`、`frames.png`、`result.json`、`diagnostics.jsonl` |
| 慢预览与画面停顿 | 一端不读取图像，另一端连续取得 30 张 1920×1080 模拟画面。三次重复用时 266.64、281.51、259.07 ms，最慢单次拉取 15.41 ms。另用模拟摄像头同时订阅 640 px / 15 fps 上限和 1280 px / 30 fps 上限，核对两种尺寸、实例一致、160 ms 停顿后突发更新、过期画面清理与恢复。 | 同目录 `shared-regression.txt` 与 `crates/capture/src/shared.rs` 测试 |
| 窗口中断保护 | 仅竖屏使用受保护窗口。隐藏指令到控制端观测为 76 ms。两路回环收流和 MP4 均有 135 帧视频、208 包 AAC，按零起始索引第 42 帧进入备用、95 帧恢复。排除两端各 5 帧后，备用区音频峰值为 0。监听连续检查 28 块静音。 | `target/interop/standby-window-20332-1797698902574` |
| 窗口缩放与切场 | 未开启保护时，反复缩放、隐藏、恢复和关闭后，录像连续解出 248 帧。交叉淡化中关闭受保护的原窗口，转场结束后等待人工确认，共 44 帧备用画面。 | `target/interop/window-20332-1797698914697.flv` 和 `target/interop/standby-dissolve-20332-1797698897687` |
| 原有无角色节目时钟 | 720p30 横竖屏回环测试信号各收到 1,860 帧视频和 2,904 包 AAC，检查 60 次独立音画事件。此项独立验证节目时钟，未接入物理采集设备。 | `target/interop/profiles-25724-1797699040551` |

### 构建与复验

安装包 `target/installer/OrangeStreaming-0.2.14-x64.msi`，SHA-256 为 `64155034273a85835e769293af7b37cba1f83529f8cee6a00cbb017a457e7fc5`。已复算安装包哈希并只读核对 9 个包内文件，未签名、未实装。窗口验证需 Windows 交互桌面、FFmpeg 和 FFprobe，仅采集专门创建的测试窗口。

```powershell
cargo test --workspace --locked
cargo test --locked -p orange-capture -- shared:: --nocapture --test-threads=1
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.14-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-media-worker --test interop -- capture:: --ignored --nocapture --test-threads=1
```

模拟压力测试未计入摄像头取帧和编码成本，不能外推实际设备帧率。工作台侧的共享测试直接调用预览接口，未手动操作完整桌面窗口。仍需真实摄像头与显示器拔插、物理音频端点与监听回声、4K 动态来源、平台账号、长播、安装升级及 macOS 迁移验收。

## 2026-12-20 · Windows 0.2.13 内测 · 指定采集来源中断保护

在场景制作中可以为关键摄像头、窗口或显示器图层勾选「来源中断时整场切备用并静音」。缺帧时所有输出画幅使用房间备用画面，推流、录像与监听一起静音。恢复原来源或在后台切到可用场景后，仍要核对并手动恢复节目。旧场景默认关闭该选项。编辑预览中的改动只在切场后生效。[操作指南](../packaging/windows/studio.md) · [保护规则和故障边界](scenes.md)

### 验证结果

工作区默认测试 143 项通过、默认忽略 80 项。另行运行 52 项专项验证，包含 3 项 Windows 窗口采集、33 项媒体回归、12 项中文语音与节目单、3 项桌面与媒体进程联调、1 项安装包只读校验，全部通过。格式、七个相关包的严格 Clippy 和已跟踪文件差异检查通过。

本次 Windows Graphics Capture 实测只选用测试进程自己创建的色块窗口，未采集用户桌面。发布版媒体进程发送到两个独立的本机 RTMP 接收端，并在本机录制。FFmpeg 和 FFprobe 用于制作测试音、收流与独立解码核对。

| 用例 | 结果 | 本机证据 |
|---|---|---|
| 隐藏仅在竖屏可见的受保护窗口 | 30 fps，横屏 960×540，竖屏 540×960。从发出隐藏指令到控制端观测为 37 ms，检测到缺帧到本机提交为 5 ms。窗口恢复后仍停在备用画面。来源缺帧和切场后旧版本两次恢复请求都被拒绝。切到新场景并确认后用时 7 ms 恢复。 | `target/interop/standby-window-6948-1797697496379/result.json` |
| 双路收流、MP4、监听 | 两个 FLV 和一份竖屏 MP4 均有 132 帧视频和 204 包 AAC。按零起始索引，第 41 帧进入备用、第 93 帧恢复，共 52 帧。解码时排除备用区两端各 5 帧，中段声音峰值均为 0，前后有 500 Hz 测试音。连续检查 28 块监听 PCM 静音。场次诊断保留场景编号 6、窗口图层编号 2，未检出测试类名、场景名称及回环主机地址。 | 同目录 `landscape.flv`、`portrait.flv`、`portrait.mp4`、`diagnostics.jsonl`、`frames.png`，对照图按帧序号取 18、70、110 帧 |
| 交叉淡化时关闭即将离场的窗口 | 25 fps，转场于 28,800 采样开始。42,240 采样开始遮挡。转场完成时保持备用，确认后 126,720 采样恢复，独立解码确认 44 帧备用画面。 | `target/interop/standby-dissolve-6948-1797697491611` |
| 默认行为与窗口尺寸变化 | 交替缩放 7 次，逐次确认新颜色。隐藏后看到占位图，显示后恢复，关闭后拒绝重新使用旧绑定。共解码 147 帧，视频时间戳连续。 | `target/interop/window-6948-1797697503247.flv` |
| 分片录像回放 | 25 和 30 fps 的首段各含 50 和 60 个视频帧。通过工作台原生解码器将两份首段按 25 fps 节目时钟读到尾部，均覆盖 51 个节目时钟块，包含末尾不足一个时钟块的音频。 | `target/interop/recording-mp4-31388-1797697597983` |

### 回归中修复的问题

首次缩放测试卡在「来源尺寸变更中」。改变窗口尺寸后重建帧池可能丢失静止窗口仅有的一次重绘。现在限制等待新尺寸首帧的时间，并在原系统采集对象上重开会话。重新显示隐藏窗口也使用相同保护，不会按旧句柄重新寻找窗口。

首次分片 MP4 回放复验中，30 fps 首段已报告播放完成，但最后一次有画面的节目时刻没有覆盖末尾音频。补充了模拟解码延迟、跨多个时间块追赶的回归用例。修复后，追赶到末尾时先提交最后一块画面和有效声音，再于下一时刻进入结束状态。保留原有收尾断言并重新运行完整媒体回归。

### 构建与复验

安装包 `target/installer/OrangeStreaming-0.2.13-x64.msi`，SHA-256 为 `ee2de91e208d3f7b909f64311851bd797b117a035f1d225c354a64d5d7dea443`。已复算安装包哈希并只读核对 9 个包内文件，未签名、未实装。需有交互桌面的 Windows 会话、FFmpeg 和 FFprobe，测试会短暂显示专用色块窗口。以下为本次关键复验命令。

```powershell
cargo test --workspace --locked
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.13-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-media-worker --test interop -- capture:: recording::mp4:: --ignored --nocapture --test-threads=1
```

本机短测不代表平台观看延迟。摄像头和显示器的保护判定已做逻辑测试，设备拔插和权限变化未实测。工作台与后台跨进程共用摄像头、真实麦克风和回环、真实平台、长播、安装升级及 macOS 场景迁移仍待验收。

## 2026-12-20 · Windows 0.2.12 内测 · 紧急备用画面、结束确认和脱敏诊断

本机场景、测试信号与独立角色在直播中控按 F6 即可进入备用状态。按房间设置提示语，启动前检查实际画面。紧急请求走独立控制连接。恢复时点击两次并核对目标场景，切换未完成或场景版本已变化时拒绝恢复。后台节目时钟和采集继续，节目单暂停。外部 RTMP 直转仍由上游控制。[操作步骤](../packaging/windows/studio.md) · [输出与恢复规则](scenes.md)

### 验证结果

工作区默认测试通过 140 项，默认忽略 78 项。另行执行其中的本机媒体 33 项、中文语音与节目单 12 项、桌面联调 3 项和安装包只读检查 1 项，合计 49 项通过，重复运行不重复计数。格式、七个相关包的严格 Clippy 和已跟踪文件差异检查通过。新增的联调使用发布版媒体进程、测试素材和临时房间，无实际账号、摄像头或麦克风。

| 实测 | 观测结果 | 本机证据 |
|---|---|---|
| 双路 RTMP、本地 MP4 与监听 | 960×540 横屏、540×960 竖屏，30 fps。请求到本机提交切入帧 31 ms，恢复 35 ms。两路收流与竖屏录像各有 143 帧视频和 221 包 AAC。按零起始索引，第 40 帧切入，104 帧恢复。64 帧均验证暂停图标和文字亮区。备用期间在后台切场，过期恢复请求被拒绝。 | `target/interop/standby-dual-9468-1797696230873` 下的 `result.json`、`landscape.flv`、`portrait.flv`、`portrait.mp4`、`slates.png` 和 `diagnostics.jsonl` |
| 音频边界 | 三份解码音频切换前后都检出 500 Hz 音调。考虑 AAC 编码延迟，去掉两端各 5 帧，备用区间中段峰值为 0。监听实测 53 个连续静音块，每块 1,920 个采样。 | 同上 |
| 中文节目单暂停与恢复 | 25 fps，进入备用前节目单已开始发声，备用时游标保持在 76,800 采样。备用期间拒绝插播，恢复后拒绝旧版本命令。检查已解码音频前后有声、备用中段静音。 | `target/interop/standby-speech-14116-1797696041664` |
| 独立角色渲染故障 | 终止测试房间渲染子进程后自动切入备用，随后手动锁定备用。渲染恢复后仍保持遮挡，确认返回时保留真人接管与全场静音。逐帧验证备用共 67 帧。透明角色图层故障另测，其他画面和音乐继续。 | `target/interop/standby-restart-9468-1797696236022` 和 `target/interop/host-recovery-15428-1797695944757` |
| 工作台结束确认 | 用 egui 注入点击，核对首次点击不发停止指令、可取消、换场后旧确认作废、单独停录与结束整场发出不同指令。另在临时用户目录启动真实媒体进程，第二个控制器读到备用状态，恢复并结束后立即读取一份完整录像记录。 | `apps/desktop/src/relay/standby.rs` |
| 场次诊断 | v2 导出使用目标代号，保留重试、丢帧、队列峰值、最近码率及帧率、录像分段统计与观看核验结果。检查了地址、开场词、提示语、路径、请求号和证据哈希没有进入导出文件。核验记录测试使用模拟观测，回环场次标明未核验。 | `crates/sessions/tests/history.rs` 和双路目录中的 `diagnostics.jsonl` |

首次验图把每个画幅缩至 64×64，窄暂停条与背景混色导致断言失败。改用 256×256 解码检查，仍要求识别橙色和文字亮区。随后分别查看横竖屏实测画面。以上响应时间只代表本机提交，不含平台、网络和播放器缓冲。未验证实机拔插、指定采集源失联后自动切换、双平台观看、真实磁盘写满、24 小时长播、物理节点和 macOS 迁移。

### 构建与复验

安装包 `target/installer/OrangeStreaming-0.2.12-x64.msi`，SHA-256 为 `aa606f01beb2815c5c37c829fcb89d7c23a87301a9d62b22525fe9c6b0b58943`。已复算安装包校验值，并核对 9 个包内文件。未签名，未执行系统安装或升级。以下命令复验本版新增路径，需 Windows 普通话语音、FFmpeg 和 FFprobe，两个工具所在目录可通过 `FFMPEG_BIN` 指定。

```powershell
cargo test --workspace --locked
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.12-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-streaming -- desktop_rechecks_before_launch desktop_reopens_existing_worker desktop_standby_reattaches --ignored --test-threads=1
cargo test --locked -p orange-media-worker --test interop -- standby:: --ignored --nocapture --test-threads=1
```

## 2026-12-19 · Windows 0.2.11 内测 · 分片 MP4、录像恢复与滚动保留

在「仅录制」「推流并录制」和开播后的「设置并开始本地录制」中可选 FLV 或分片 MP4。FLV 仍为默认格式。本机 Rust 写入器复用 H.264 和 AAC 载荷，无需另装转码工具。分片 MP4 的短片段与用户设置的文件分段时长相互独立。正常结束时补写时长和关键帧索引。[操作步骤](../packaging/windows/studio.md) · [实现与恢复边界](scenes.md)

「场次记录」支持检查容器结构、另存恢复副本和复制路径。对已结束场次中的文件，恢复副本会关联到对应房间与场次，原件的未完成状态保留。手动选择移动过的录像也能检查和恢复。恢复时跳过不完整尾部，重建 MP4 索引和时长，使用新文件名，不覆盖原件或已有副本。

**默认保留全部录像。** Windows 端显式勾选滚动保留后，可仅保留本次录制最近的 1–100 个完整分段。旧段永久删除，不进入回收站。只处理本次创建并持有原始文件句柄的分段，停止后再次启动默认关闭。清理失败时保留文件并提示。

### 验证结果

工作区默认测试通过 136 项，忽略 74 项。另跑 31 项本机媒体联调、11 项中文语音与节目单联调和 2 项桌面与进程联调，合计 44 项通过。七个相关包的严格 Clippy、格式和已跟踪文件差异检查通过。默认测试覆盖旧录制设置兼容、分片结构边界、截断的编码配置和重复时间戳。新增 MP4 录制联调用发布版媒体进程，FFmpeg 与 FFprobe 仅用于测试输入和独立验证。

| 实测 | 结果 | 本机证据目录 |
|---|---|---|
| 工作台直接录制角色转场 | 1280×720、25 fps，完整解码 187 帧视频与 348 帧 AAC，视频时长 7.48 秒。片头、中文讲解、字幕、擦除转场和角色切出均已检查。 | `target/interop/host-native-mp4-14788-1797694388523/host.mp4` |
| 竖屏自动分段、暂停和恢复 | 25 和 30 fps 各生成三段 720×1280 MP4，六段均从关键帧开始并可独立解码。两组首段分别有 50 和 60 帧。跨分段的 AAC 时间间隔在一个音频包周期的 2 ms 误差内。 | `target/interop/recording-mp4-17724-1797694447135` |
| 程序异常退出与尾部损坏 | 终止独立测试子进程时，最后一次报告为 3,584 ms。MP4 两段合计可解码至 3,480 ms，FLV 至 3,640 ms。另将两份中断文件各截短 7 字节，恢复副本分别保留 31 和 41 帧。重复恢复不重名，原始文件字节不变，错误房间不能关联恢复副本，诊断中未检出副本路径。 | `target/interop/recording-recover-17724-1797694460516` |
| 滚动保留、失败后重启与推流隔离 | 只保留一段时清理了本次最早的两段。相似文件名的已有文件与前次保留段未受影响。录制到无效目录失败后重新启动成功。接收端连续解码 188 帧，其中 37 个视频包与保留段逐包匹配。 | `target/interop/recording-rolling-17724-1797694477491` |
| 外部 RTMP 断开再接入 | 两段 MP4 各含 63 帧 320×180 视频、109 个 44.1 kHz 双声道 AAC 包。核对了视频裁剪尺寸、B 帧显示顺序和音频采样间隔。 | `target/interop/recording-mp4-external-17724-1797694446765` |

初次回放时，FFmpeg 能解出两秒内容，工作台的 Windows 解码器却只识别到一秒。已在正常收尾和恢复时写入分片总时长。两种帧率的首段和中断后重建的 MP4 副本都通过工作台原生媒体读取器回放至末尾的检查。

异常退出时状态报告与进程真正停止之间存在时间差，报告数值与最后可解码时刻的差值仅代表本次样本。分片通常按约 240 ms 写入，无法保证断电后的最大损失。恢复只针对本软件生成的文件结构，不修复已损坏的编码内容。外部 MP4 录制限 H.264 和常用采样率的单声道或双声道 AAC-LC。真实慢盘、写满、突然掉电、长播、真实平台、设备和 macOS 仍待验收。

### 构建与复验

安装包为 `target/installer/OrangeStreaming-0.2.11-x64.msi`，SHA-256 为 `861e4aab6fc955d13b0bbe22bde4d3a5f65b64b720be48591ee457584f2a8f79`。已只读核对 9 个包内文件和安装包校验值。未签名、未实装。复验需 Windows 普通话语音、FFmpeg 和 FFprobe，滚动保留测试仅在新建临时目录中运行。

```powershell
cargo test --workspace --locked
cargo build --locked -p orange-avatar-worker -p orange-media-worker
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.11-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-streaming -- desktop_rechecks_before_launch desktop_reopens_existing_worker --ignored --test-threads=1
cargo test --workspace --locked --test interop -- profiles:: preflight:: routing:: transitions:: pattern:: recording:: media:: host:: rundown:: --include-ignored --skip local_model_handoff --test-threads=1 --nocapture
```

## 2026-12-19 · Windows 0.2.10 内测 · 可选视频规格与 30 fps

在直播中控展开「分辨率、帧率与编码器」，可选 960×540、1280×720、1920×1080，竖屏自动交换宽高。帧率可选 25 或 30 fps，视频目标码率可设为 500–12000 kbps。旧房间沿用 720p、25 fps、2500 kbps。软件按本机房间保存选择，开播后本场锁定，场次记录保留分辨率、帧率和目标码率。外部 RTMP 转推保留原始规格。[操作指南](../packaging/windows/studio.md)

「读取编码器」枚举本机 Windows 注册的同步 NV12 转 H.264 编码器。开播前按所选参数试编码，找不到指定编码器时检查失败。开发机本次仅枚举到 H264 Encoder MFT。未接入异步硬件编码器。横竖画幅共享音频时钟，25 fps 每帧 1,920 个采样，30 fps 每帧 1,600 个采样。AAC 和监听分别按 1,024 和 1,920 个采样重新分块。[时钟与布局说明](scenes.md)

### 验证结果

工作区默认测试通过 132 项，忽略 69 项。另跑 27 项本机媒体联调、10 项中文语音与节目单联调及 2 项桌面与进程联调，合计 39 项通过。七个相关包的严格 Clippy、工作区格式与已跟踪文件差异检查通过。桌面测试覆盖规格选择、启动前检查与正式启动使用同一组参数、旧房间默认值、重开后按房间恢复设置。

| 实测 | 结果 | 本机证据目录 |
|---|---|---|
| 720p30 横竖屏同时收流并录像 | 约 62 秒，横竖屏各收到 1,859 帧、2,902 个 AAC 包。横屏收流和录像的 H.264 包逐个匹配。两路各取 60 次闪白与提示音，起点差绝对值 P95 均为 0.042 ms，首尾差为 0 ms。60 个采样窗口内最低节目帧率为 29.59 fps。 | `target/interop/profiles-16364-1797691817247/minute.json` |
| 30 fps 文件、转场与监听 | 两路各收到 120 帧。转场前逐帧核对 58 帧，每路均出现 57 次预期的画面变化。600 ms 黑场转场用时 18 帧。连续读取 45 块监听音频，每块 1,920 采样，另收到 22 张缩略图。直播中分离录像音轨后，推流音乐继续，录像静音，音频时间戳连续。测试视频含快速明暗交替，仅供自动分析。 | `target/interop/profiles-16364-1797691841016/clock.json` |
| 1080p 动态视频的目标码率 | 解码源帧实际尺寸为 1920×1080。同一段高运动素材设置为 900 与 5400 kbps，按前 90 个视频包计算，前三秒实际视频码率约为 1577 与 5416 kbps。低档明显超过目标，不能把目标值当作带宽上限。 | `target/interop/profiles-16364-1797691819468` |
| 指定编码器与画幅 | FFprobe 分别识别出 540×960 / 25 fps、1280×720 / 30 fps、1080×1920 / 30 fps。逐帧检查时间戳并解码，指定不存在的编码器被开播检查拒绝。 | `target/interop/profiles-16364-1797691828219/profiles.json` |
| 30 fps 角色节目 | 整屏 540p 与场景 1080p 都通过了中文节目单、接管、续播与插播。接管期间语音峰值为零，字幕区域与背景无明显差异，交还后语音与字幕恢复。 | `target/interop/profiles-30280-1797691811950` |

另一次 1080p 角色测试的录像转封装为 `target/interop/profiles-18852-1797691312262/scene.mp4`，完整解码 162 帧，时长 5.4 秒。工作台仍以 FLV 录制。最初的字幕检查把浅色背景误计为文字，已改成与同帧背景对比，并复测明暗两种画面。

双路音画测量使用独立本机接收端。按解码帧时间戳定位每秒闪白的首帧，从附近音频中找首次超过 1000 的采样。上述偏差为合成校准信号在媒体时间线上的测量值，不包含设备或平台延迟。未验证 1080p 双路持续负载、真实设备、平台长播、正式安装升级、硬件编码和 macOS。

### 构建与复验

安装包为 `target/installer/OrangeStreaming-0.2.10-x64.msi`，SHA-256 为 `b1b7dc840bee3d8127f6c6a01668e2aa09d2ed5179de19b4c25d75a63e0fc6e9`。9 个包内文件和安装包校验值通过只读核对，未签名，未实装。复验需要 Windows 普通话语音、FFmpeg 与 FFprobe。新增输出规格测试使用发布版媒体进程，部分旧回归使用调试构建。

```powershell
cargo test --workspace --locked
cargo build --locked -p orange-avatar-worker -p orange-media-worker
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.10-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-streaming -- desktop_rechecks_before_launch desktop_reopens_existing_worker --ignored --test-threads=1
cargo test --workspace --locked --test interop -- profiles:: preflight:: routing:: transitions:: pattern:: recording:: media:: host:: rundown:: --include-ignored --skip local_model_handoff --test-threads=1 --nocapture
```

## 2026-12-19 · Windows 0.2.9 内测 · 开播检查、发送质量与设备恢复

在「直播中控」准备好场景与输出后点击「开播前检查」。桌面端通过标准输入把本次配置交给独立检查进程。它校验推流参数与目标重复项、试绑定本机端口、枚举已选设备、预读本场景的素材，在录像目录试写并清理临时文件。本机生成的节目会实际试编码所选画幅的 H.264 关键帧和 AAC 音频。配置角色时还会检查渲染首帧、音色与字幕所需字体。外部输入的编码和画幅留待收到实际数据后确认。

独立检查不保存目的地、创建场次、打开新的设备采集流或连接推流目标。已开启的预览仍在采集。正式点击开始时会按当前配置再检查一次。失败项阻止启动，警告项允许继续。检查不能确认平台开播权限、网络带宽或实际收音。[操作说明](../packaging/windows/studio.md)

直播中分路显示发送码率、帧率、重试、漏发视频帧、队列峰值与溢出包数。超过 3 秒无发送进度时给出提示。录像区显示待写字节数和峰值。已正常工作过的摄像头、麦克风和系统回环在采集失败后仅重试原标识，间隔从 1 秒逐步增加到 8 秒。窗口与显示器丢失时仍需手动重选。[监测口径和恢复规则](scenes.md)

### 验证结果

工作区默认测试通过 128 项，忽略 64 项。另跑 23 项本地媒体联调、8 项中文语音与交接联调、1 项外部 RTMP 断线联调和 2 项桌面与媒体进程联调，合计 34 项通过。七个相关包的严格 Clippy、工作区格式检查及已跟踪文件差异检查通过。

| 实测 | 结果 | 复核位置 |
|---|---|---|
| 离线检查 | 双画幅试编码、仅录制、图文和 WAV 预读通过。重复目标、被占用端口、无效麦克风标识、缺失目录、损坏素材、未绑定窗口被识别。测试接收端无连接，录像目录无残留，未创建测试场次记录。检查响应不含测试用的密钥、路径、服务器或设备标识。 | `target/interop/preflight-23472-1797688619278/checks.json` |
| 角色与中文音色 | 沙箱中角色首帧通过，中文音色检查给出警告。使用同版程序在本机用户环境单独复验，内置卡通鸭首帧、中文音色、录像目录及编解码准备均通过。 | 同目录的 `host-local.json` |
| 启动前重新核对 | 桌面端检查成功后移走临时目录，实际启动重新检测并拒绝开播，测试接收端未收到连接。另测已有后台节目的重新接管与停止。 | `apps/desktop/src/relay/preflight.rs`、`apps/desktop/src/relay.rs` |
| 双路实时发送 | 健康路 127 帧连续，间隔 40 ms。故障路重试 1 次，恢复后从关键帧开始，本机统计漏发 73 帧。恢复后的统计窗口两路分别为 262、260 kbps 和 25.03、24.83 fps。录像待写峰值 4,716 字节。 | `target/interop/quality-23472-1797688624543` |
| 外部 RTMP 转推中断一路 60 秒 | 健康路收到 1,780 个视频包与 3,360 个音频包，最大间隔分别为 40 和 22 ms。另一路恢复监听后约 0.99 秒重新发送。重连时累计重试 20 次、漏发 1,524 帧，随后手动停推再恢复未增加漏发计数。 | `target/interop/orange-relay-16460-1797688758497` |
| 原有混播与真人接管 | 30 轮中文测试插播中途接管，本机进程确认 P95 为 53 ms，控制端收到确认 P95 为 58 ms，按节目时间戳测得双路接收端和录像的旧语音尾音 P95 均为 40 ms。 | `target/interop/host-thirty-takeovers-9692-1797688730034` |

摄像头与音频恢复使用模拟状态测试，覆盖初次打开失败不重试、已启动来源中断时丢弃旧帧或旧音频、重新进入采集状态和释放订阅。没有开启真实摄像头或麦克风，硬件拔插、设备恢复后的电平与画面、长时间漂移仍需实测。本机漏发帧数不代表观众端丢帧。真实账号与公网、长播、安装升级、macOS 和场景迁移均待验收。

### 构建与复验

本机安装包为 `target/installer/OrangeStreaming-0.2.9-x64.msi`，SHA-256 为 `6ecfcfbb6fdbbfa07c51e5663ad165794fdf521ea2e20454da4373d2a2a367a0`。安装包校验值与 9 个包内文件通过只读核对。未签名、未实装。复验使用 Windows 本机普通话语音、FFmpeg 与 FFprobe。开播检查和新增质量测试使用发布版媒体进程，部分原有联调使用调试构建。

```powershell
cargo test --workspace --locked
cargo build --locked -p orange-avatar-worker -p orange-media-worker
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.9-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-streaming -- desktop_rechecks_before_launch desktop_reopens_existing_worker --ignored --test-threads=1
cargo test --workspace --locked --test interop -- preflight:: routing:: transitions:: pattern:: recording:: media:: host:: healthy_destination_is_continuous --include-ignored --skip local_model_handoff --test-threads=1 --nocapture
```

## 2026-12-19 · Windows 0.2.8 内测 · 推流、录像与监听分别选源

在「节目混音 → 音频路由 · 推流、录像与监听」分别选择三路输出要收哪些声音。各列默认包含所有已启用的来源。可以让麦克风只进监听，让音乐只进直播，或者让录像只保留讲解。开播前可以预设，直播中调整后点「应用混音」。监听列还要配合「开启节目监听」使用。每列有独立的电平、自动压低和限幅状态，来源音量、来源静音、全场静音仍对三列一起生效。

单个媒体文件也可设置去向。图层属性保存到场景草稿和场景包，「播出素材」的临时修改只影响本次切入。每个声音还要经过所属类别的总开关。音频选择不会隐藏字幕、嘴型或图像，也不会关闭设备。仅录制使用录像列。外部 RTMP 直转沿用原音频。[操作指南](../packaging/windows/studio.md) · [处理和编码规则](scenes.md)

### 验证结果

工作区默认测试通过 125 项，忽略 61 项。另跑 21 项本机视频、音频、录制及转场联调和 8 项中文语音与接管联调，合计 29 项通过。七个相关包的严格 Clippy、格式和已跟踪文件差异检查通过。模拟输入覆盖四种来源的 16 种选取组合。界面测试覆盖单独监听麦克风、复制录像选择、保存素材去向。单元测试还注入了录像音频失败，核对网络订阅与录像文件各自的音频数据。

| 实测 | 结果 | 本机证据目录 |
|---|---|---|
| 三种声音分开输出 | 500、1000、1500 Hz 分别送往本机 RTMP 接收端、录像和监听连接。分开后的三个目标频率幅度约为 4095、4090、4095，其他分量均小于 1。六个阶段分别重连监听，包含单独关闭推流声音、单独关闭监听、全场静音及恢复。推流和录像的 137 个视频包逐包一致，音频包时间戳连续。 | `target/interop/routes-19248-1797687180017` |
| 中途开始录像、暂停、恢复、停止再启动 | 三段本地录像均保留 1000 Hz。推流的 34 个连续 200 ms 窗口均保留 500 Hz，未检出另外两路测试音超出阈值。网络连接未重建，175 帧间隔保持 40 ms。 | `target/interop/routes-19248-1797687188976` |
| 中文讲解与背景音切换 | 第一轮讲解进录像与监听，第二轮只进推流，第三轮只进监听。第三轮推流和录像的背景音幅度分别为 4094.5 和 4094.6，扣除背景音后的均方根分别为 7.1 和 7.1，监听的语音均方根为 2529.7。 | `target/interop/routes-21552-1797687226121` |
| 连续接管回归 | 30 次交接，进程应用确认 P95 为 59 ms，控制端确认 P95 为 72 ms。双路收流和录像按节目时钟测得的旧语音尾音 P95 均为 40 ms。 | `target/interop/host-thirty-takeovers-21552-1797687177467` |

首次切换讲解与背景音时，旧的讲话压低状态导致新选入的音乐短时衰减。修复后仅重置受影响输出的增益状态，其他输出及设备延迟保持不变。使用原有阈值复测通过。

中文讲解证据目录内的 `stream.mp4` 和 `recording.mp4` 分别由收流和录像 FLV 转封装，两份文件均已完整解码，各 109 帧、4.36 秒，含连续测试音。`voice-local-only.wav` 是第三轮监听连接取得的 1.28 秒 PCM。产品录像仍为 FLV，每个文件一条单声道混音。各推流平台共用推流列。

本轮验证了本机监听连接送出的数据，未开启真实麦克风、系统回环或扬声器。真实设备的声音、拔插、反馈与漂移仍待确认。真实账号、公网长播、安装升级、macOS 及双系统迁移也未验收。

### 构建与复验

本机安装包为 `target/installer/OrangeStreaming-0.2.8-x64.msi`，SHA-256 为 `3a9eca8eabecceb980fc88305536e0b7409e3ad848b8322b6c165d1abf30b9b5`。9 个包内文件和安装包校验值通过只读核对，未签名、未实装。复验使用 Windows 本机普通话合成语音和 FFmpeg、FFprobe。独立音轨测试使用发布版媒体进程，部分原有回归使用调试构建。

```powershell
cargo test --workspace --locked
cargo build --locked -p orange-avatar-worker -p orange-media-worker
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.8-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --workspace --locked --test interop -- routing:: transitions:: pattern:: recording:: media:: host:: --include-ignored --skip local_model_handoff --test-threads=1 --nocapture
```

## 2026-12-19 · Windows 0.2.7 内测 · 麦克风降噪、节目限幅与四路同步

在「节目混音 → 降噪、限幅与音画同步」调整本场设置。降噪和限幅默认关闭，各路延迟初始为零。直播中点「应用混音」提交。「重置音频处理」恢复这些默认值，保留音量与静音选择。外部 RTMP 转推仍保留原始音轨。[内测操作指南](../packaging/windows/studio.md) · [场景处理规则](scenes.md)

- 麦克风采用 80 Hz 二阶高通和向下扩展器，以 5 ms 窗口测量信号。低于阈值时逐渐压低说话间隙的声音。阈值可设为 −65 至 −25 dBFS，启用时默认 −45 dBFS。只处理节目麦克风，不能消除扬声器回声或分离同时讲话的人。
- 音视频素材、测试音与转场的中间混音保留 32 位采样。可选的输出限幅在最终缩至 16 位前工作，峰值上限可设为 −18 至 −1 dBFS，启用时默认 −3 dBFS。限制的是编码前的采样峰值，不能保证 AAC 解码后峰值完全一致。
- 麦克风、系统声音、素材与测试音、角色语音均可延后 0–1000 ms。麦克风和系统声使用独立的固定容量缓冲。每个文件单独延迟，暂停或重播不清除其他文件的音频。角色在下一轮播报或下一节目段采用新设置，口型与字幕跟随画面，节目单按实际提交的语音采样推进。

### 验证结果

默认工作区测试通过 118 项，忽略 57 项。另跑 18 项场景、媒体、转场和录制联调，7 项中文语音与接管联调，共 25 项通过。七个相关包的严格 Clippy、工作区格式和已跟踪文件的差异检查通过。界面测试覆盖开启降噪和限幅、应用设置、重置后保留原有音量。

| 实测 | 结果 | 本机证据 |
|---|---|---|
| 合成麦克风输入 | 25 Hz 振动衰减 20.25 dB，低电平 1 kHz 测试音衰减 23.62 dB，强 1 kHz 测试音变化小于 0.001 dB。另验证不等长分块、静音后恢复、重设延迟和设备中断时不放出旧采样。 | `crates/program/src/mix/effects.rs` 中的测试 |
| 两路同相 500 Hz WAV | 叠加峰值 49,140，限幅至 −6 dBFS 后编码前为 16,422，无削波标记。改为 −12 dBFS 后，录像解码的基频幅度由 16,426 降至 8,225。设置延迟 137 和 257 ms，实测 137.04 和 257.08 ms。直接切出后 80–320 ms 窗口内峰值为零。 | `target/interop/recording-processing-12660-1797685155996` |
| 中文语音偏移与提前接管 | 同一句中文固定台词先设 537 ms，再设 0 ms。以每次首帧字幕对齐，比较解码后首次超过 800 的采样，扣除零延迟对照的 9,907 个采样，实测额外延迟 537.02 ms。第三次设 1000 ms，在字幕出现但语音尚未送出时接管，后续峰值为零，旧字幕未重现。 | `target/interop/host-offset-5052-1797685349430` 的 `offset.json`、`offset.flv` 及另行转封装并完整解码的 6.36 秒 `offset.mp4` |
| 无额外延迟的 30 轮接管回归 | 本机横屏、竖屏和录像各 1,012 帧，三份文件的旧语音尾音 P95 均为 40 ms。进程应用确认 P95 为 88 ms，测试控制端收到确认 P95 为 103 ms。均为本机测试，未计平台缓存。 | `target/interop/host-thirty-takeovers-29416-1797685083867` |
| 角色与切换 | 2D、GLB、VRM 混播和整屏角色均通过暂停、交还、插播打断与静音隔离检查。四种转场通过双路收流与录像核对。 | `target/interop/host-takeover-29416-1797685010041`、`target/interop/transitions-12660-1797685183986` |

麦克风和系统输入使用模拟数据，本轮未开启真实摄像头或音频设备。降噪的真实语音可懂度、回声、硬件时钟漂移和设备拔插仍需验证。当前仅支持延后音频，声音本身晚于画面时还需画面延迟补偿。逐路监听、独立录制路由、真实平台长播、安装升级及 macOS 仍待验收。

### 构建与复验

本机安装包为 `target/installer/OrangeStreaming-0.2.7-x64.msi`，SHA-256 为 `742dd055ef7ba0dbe6d026d87fdeb06e411f98c2f6b39e9ad33a2c3620389dfa`。只读核对 9 个包内文件及安装包校验值通过，未签名，未实装。联调使用本机普通话语音、FFmpeg 与 FFprobe。新录制与语音同步测试使用发布版媒体进程，部分原有回归使用调试构建。

```powershell
cargo test --workspace --locked
cargo test --locked -p orange-program mic_filter_attenuates -- --nocapture
cargo build --locked -p orange-avatar-worker -p orange-media-worker
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.7-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --workspace --locked --test interop -- transitions:: pattern:: recording:: media:: host:: --include-ignored --skip local_model_handoff --test-threads=1 --nocapture
```

## 2026-12-19 · Windows 0.2.6 内测 · 真人接管与节目单续播

在本机整屏角色节目或已预留角色的场景节目中，点击「真人接管」或按 F7。工作台通过独立控制连接提交请求。媒体进程取消当前回答、待审稿和插播，暂停节目单，停止口型和字幕，保留原画面与混音。当前状态应用到全部画幅的首个节目块后，工作台显示「真人已接管」。交接生效时间记入场次历史。

接管状态跟随后台场次，可跨切场和中控重连保留。交还角色需按按钮，F7 不会误交还。交还后按接管前的状态继续节目单，旧版本的提问、插播、审核和节目单控制不会生效。接管不会开启麦克风或解除静音，交还也不会自动关麦。工作台会区分未采集、静音、设备无输入和正在采集。[操作指南](../packaging/windows/studio.md) · [场景与主持交接规则](scenes.md)

### 验证结果

工作区默认测试通过 110 项，忽略 55 项。另跑 17 项场景、转场、媒体与录制联调，5 项中文语音和混播联调，1 项连续交接测试与 1 项本机模型实测，合计 24 项均通过。七个相关包的严格 Clippy、工作区格式检查和已跟踪文件的差异检查通过。界面测试使用无窗口输入和本机回环控制连接，包含 F7、等待输出确认、反复按键和麦克风提示。

| 实测 | 观察结果 | 本机证据目录 |
|---|---|---|
| 2D、GLB、VRM 混播及原整屏角色 | 四场分别接管节目单和临时插播，共八次接管。接管期间节目单位置保持在 61,440 采样，混播场次各切走再切回一次。交还后均续播至 120,960 采样，首段只启动一次。第二次交还时原先的手动暂停仍生效。过期操作、旧审批和错误场次被拒绝。 | `target/interop/host-takeover-9952-1797683307993` |
| 30 次中文插播中途接管 | 两个本机 RTMP 接收端与一份独立录像各解码 947 帧，帧间隔 40 ms。媒体进程应用确认 P95 为 50 ms，测试控制端收到确认 P95 为 56 ms。按节目时间戳量得三个文件的旧语音尾音 P95 均为 40 ms。横竖屏各抽查一次接管前后画面，字幕与张嘴状态均消失。 | `target/interop/host-thirty-takeovers-16500-1797683492384` 下的 `timings.json`、三份 FLV、四张抽帧图 |
| 本机 gemma4:26b、测试商品和中文合成 | 待审时接管，交还后拒绝过期审批。再次提问得到包含橙色、星星、三百毫升和提手的回答，测试程序批准后开始播报。另一场开启流式回答。两场均在播报中接管，交还后旧回答没有重现，背景音保持。两场从发送文字到报告播报的单次耗时分别为 4,957 ms（含等待审核及测试程序批准）与 1,080 ms（流式）。 | `target/interop/host-model-handoff-25224-1797683886809` |
| 原有功能回归 | 角色进程重启期间仍有视频和音乐。两路接收端继续通过四种转场、素材音频交叉淡化与录像对比。 | `target/interop/host-recovery-27572-1797683334048`、`target/interop/transitions-27572-1797683392342` |

30 轮测试在 48 kHz 单声道 PCM 中以 10 ms 为单位扣除 500 Hz 背景音。以发出请求前最后观测到的节目帧为起点，取剩余信号均方根高于 200 的最后一个窗口末端。每个文件另核对接管生效后 100–300 ms 的 600 个窗口，背景音幅度为 1424–1440。此结果衡量节目时间线上的尾音，不含外网或观众播放器缓存。测试使用固定中文插播，未用 30 轮真实对话或真人麦克风，不能据此判定完整互动时延达标。

两份便于查看的录像另从 FLV 转封装为 MP4，均已完整解码。整屏角色目录的 `standalone.mp4` 为 7.24 秒，演示暂停、续播和打断。模型目录的 `stream.mp4` 为 5 秒，含连续 500 Hz 测试音。测试结束后已关闭本次为实测临时启动的 Ollama 服务。未开启真实麦克风或摄像头。真人输入、设备故障、真实平台、长播、远程团队主持交接、macOS 及跨系统迁移仍待验收。

### 构建与复验

本机安装包为 `target/installer/OrangeStreaming-0.2.6-x64.msi`，SHA-256 为 `79e73009ba0305bf09ce8aedc24adb82ffe6993371aed057475da58382d19d19`。只读核对 9 个包内文件和安装包校验值通过，未签名，未实装升级。中文语音测试需要本机已安装的普通话音色，收流与解码需要 FFmpeg 和 FFprobe。最后一项仅在本机 Ollama 已启动且已安装指定模型时执行，测试使用虚构的试播杯资料。

```powershell
cargo test --workspace --locked
cargo build --locked -p orange-avatar-worker -p orange-media-worker
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.6-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --workspace --locked --test interop -- transitions:: pattern:: recording:: media:: host:: --include-ignored --skip local_model_handoff --test-threads=1 --nocapture
$env:ORANGE_TEST_NATIVE_MODEL = 'gemma4:26b'
cargo test --workspace --locked --test interop local_model_handoff -- --ignored --nocapture
```

## 2026-12-19 · Windows 0.2.5 内测 · 场景转场与 F9 切换

在「场景制作」开始录制或推流，准备下一个场景。在当前播出场景旁选择效果和时长，点击「切到直播」或按 F9。默认仍为直接切换，其他选项有交叉淡化、淡出到黑场、向右擦除和向左擦除。转场可以设置为 120–2000 ms，步长 40 ms，初始值 600 ms。转场结束前原场景仍会参与合成，需要立即移除画面时请用直接切换。[操作指南](../packaging/windows/studio.md) · [时钟与切换规则](scenes.md)

横竖屏使用相同的转场起止采样位置。素材声音逐采样交叉淡化，共用且循环设置相同的在播文件延续进度。重复提交同一切场请求不会再次切换，转场时拒绝另一场切换，场次记录保留效果、时长和完成时刻。切入角色后才开始自动讲解，连续使用同一角色时保留播报，离场时取消旧的手动播报。

### 验证结果

工作区默认测试通过 106 项，忽略 52 项。另跑 17 项本机联调及 3 项 Windows 中文语音联调，均通过。七个相关包的严格 Clippy 与工作区格式检查通过。无窗口界面测试验证了 F9、按住不重复、前台焦点、编辑文字、修饰键和场景就绪条件。所有 48 种转场时长都验证了黑场帧对齐。

| 实测 | 观察结果 | 本机证据目录 |
|---|---|---|
| 两个本机 RTMP 接收端与独立竖屏录像 | 连续执行四种 800 ms 转场，分别在节目时间 1280、2560、3840、5120 ms 完成。三份视频各 141 帧，帧间隔 40 ms。逐帧核对转场区间的颜色或擦除位置，竖屏收流和录像的 H.264 包逐个匹配。 | `target/interop/transitions-8532-1797682164582` |
| 同一批文件的音频 | 用 500 Hz 和 1000 Hz 区分旧、新场景，另设共用的 310 Hz 音轨。四次转场的中点，两路切换音幅度均约为 2048。共用音轨在三份文件的 36 个测量窗口内幅度为 4082–4101，播放器进度连续。 | 同目录的 `evidence.json`、`wide.flv`、`tall.flv` 和 `recording.flv` |
| 片头、虚拟讲解与离场 | 角色从黑场切入，1720 ms 完成，首句合成音频块从 1920 ms 开始。讲解中擦除换背景，渲染进程与播报编号未改变。5760 ms 开始切出角色，200 ms 后的 1 秒窗口内音频峰值为零。原始录像另转封装为 `host.mp4`，全片解码验证通过，共 190 帧，1280×720，7.6 秒。 | `target/interop/host-handoff-11208-1797682203295` |
| 角色与混音回归 | 2D、GLB 和 VRM 均通过音乐叠加、手动打断、直接切出及口型检查。独立音量与讲话压低回归通过。 | `target/interop/host-speech-10172-1797682094188`、`target/interop/host-ducking-10172-1797682094176` |

角色实录中的最后一幕是无角色演示标题，测试刻意在讲解中途切走。未开启真实摄像头和麦克风，未验证真人接话。上述结果限本机短测。双画幅实景负载、真实设备和平台、长播、打断时延 P95、正式安装升级及 macOS 仍待实测。

### 构建与复验

本机安装包为 `target/installer/OrangeStreaming-0.2.5-x64.msi`，SHA-256 为 `092ad5d883f795ad846a579f8bf6a9fbb4fb5da9be56b336040164d604883f7a`。已只读核对 9 个包内文件及安装包校验值。未签名，未实装。复验需要 Windows 中文语音、FFmpeg 和 FFprobe。转场联调用发布版媒体进程，部分历史回归使用调试构建。MP4 由本地 FLV 录像转封装，产品录制仍为 FLV。

```powershell
cargo test --workspace --locked
cargo build --locked -p orange-avatar-worker -p orange-media-worker
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.5-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --workspace --locked --test interop -- transitions:: pattern:: recording:: media:: host:: --include-ignored --skip recording::local_character --test-threads=1 --nocapture
```

## 2026-12-19 · Windows 0.2.4 内测 · 四路场景混音

在「场景制作 → 节目混音」里分别调节素材与测试音、角色语音、麦克风和系统声音。每路有独立电平表、增益和静音。已开播时点「应用混音」，改动从下一个节目音频块生效。角色静音保留口型和字幕，「打断」才会取消手动播报。整屏角色与独立测试信号仍使用「节目原声」。[操作指南](../packaging/windows/studio.md)

「讲话时自动压低素材音量」默认关闭。开启后，对应用增益的角色语音和麦克风分别测量 10 ms 均方根，任一路达到 512（16 位有符号采样，约 −36 dBFS）即可触发。素材与测试音在 40 ms 内下降到 25%，保持 240 ms，再用 400 ms 恢复。较响的环境噪声也可能触发。系统声音既不触发也不被压低。四路信号按增益加权求和后才截到输出范围，仍需注意削波提示。

### 验证结果

工作区默认测试通过 99 项，忽略 50 项。另跑 20 项联调，全部通过。格式检查与六个相关包的严格 Clippy 均通过。默认测试覆盖旧版调音指令、增益、削波、静音隔离、模拟麦克风触发与逐采样恢复。下列录制验证使用 Windows 本机中文语音与 FFmpeg 独立解码。

| 实测 | 观察结果 | 本机证据目录 |
|---|---|---|
| 讲话压低与恢复 | 500 Hz 背景音幅度由 2864.9 降到 742.9，约为原来的 25.9%。角色静音后回到 2866.9。扣除 500 Hz 分量后，同一段讲解设为半音量与全音量的均方根为 1012.5 和 2030.8。全场静音窗口两项均为零。 | `target/interop/host-ducking-31848-1797680848344` |
| 默认混音与原有角色模式 | 三种形象都通过了有音乐时的插播、手动打断、再次插播和切场检查。另用原整屏角色独立录制开场词，解码 167 帧和有声 AAC。 | `target/interop/host-speech-31848-1797680848349`、`target/interop/recording-character-29152-1797680949156` |
| 渲染中断与横竖屏切场 | 角色进程重启期间素材仍有声，55 帧录像保持 40 ms 帧间隔。另一次双路收流在 2160 ms 同步切场，竖屏 121 个 H.264 包与本地录像一致。 | `target/interop/host-recovery-20340-1797680888054`、`target/interop/scene-cut-20340-1797680901603` |
| 外部 RTMP 双路转推 | 断开一路本机接收端 60 秒，另一路收到 1780 个视频包和 3358 个音频包，最大间隔分别为 40 ms 和 22 ms。断开的一路恢复监听后约 1.01 秒重新发送，首帧为关键帧。恢复段的 76 个视频包和 141 个音频包都可在健康路找到匹配内容。 | `target/interop/orange-relay-31388-1797680903434` |

本轮未打开实际摄像头、麦克风或系统回环设备。麦克风在真实噪声环境中的触发、端点拔插、真人接管、真实平台试播、长播与 macOS 均待实测。单次本机断网模拟结果不代表外网恢复时间。

### 构建与复验

本机安装包为 `target/installer/OrangeStreaming-0.2.4-x64.msi`，SHA-256 为 `d0cdd06ea49e5d8fb5fb50ba3faaf2237d2f6f7ab15c13c113d975db4155d8f3`。只读核对包内 9 个文件通过。未签名，未实装升级。测试需 Windows 中文语音、FFmpeg 和 FFprobe。新场景混播测试使用发布版媒体进程，部分原有回归使用工作区调试构建。

```powershell
cargo test --workspace --locked
cargo build --locked -p orange-avatar-worker -p orange-media-worker
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.4-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --workspace --locked --test interop -- pattern:: recording:: media:: host:: healthy_destination_is_continuous --include-ignored --test-threads=1 --nocapture
```

## 2026-12-19 · Windows 0.2.3 内测 · 透明虚拟讲解员

在「角色排练」选择 2D、GLB 或 VRM 角色。在「场景制作」点「+ 虚拟形象」，即可将其叠在本地视频、应用窗口、图片和文字上。每场冻结一个角色版本，可从无角色场景开播。自动播报默认关闭。场景包仅携带角色内容摘要和布局，更换电脑时需要另备相同版本的角色。房间选角改变时，原场景保留原绑定，需明确替换才能更新。[操作步骤](../packaging/windows/studio.md)

角色进程输出带透明通道的画面。桌面预览与节目各自取帧，节目按 48 kHz 时钟驱动口型，横竖屏共用同一份角色帧。角色渲染中断时撤去角色，取消当前手动播报，保留其他画面与音频，后台重试。需要署名的模型在最终画面显示署名。另修复了 Windows 视频解码把 320×180 画面按 320×192 显示时的底边色带。

### 验证结果

工作区默认测试通过 95 项，忽略 49 项。单独执行 16 项本地联调和 1 项 Windows 离线中文语音混播测试，全部通过。格式检查与本轮变更涉及的六个包的严格 Clippy 通过。

| 实测 | 观察结果 | 本机证据目录 |
|---|---|---|
| 横竖屏、亮暗背景 | 卡通鸭、Studio Fox、Seed-san 的 12 张预览均保留背景，所取透明角落与目标背景的 RGB 绝对差之和为 1–2。错误版本的切场被拒绝。 | `target/interop/host-formats-6340-1797680286700` |
| 角色进程故障 | 在带音轨的 MP4 上叠加卡通鸭，结束测试用角色子进程。中断前、期间、恢复后，缩略图中金色像素为 478、0、484。背景音峰值 4219，56 帧录像相邻时间戳均相差 40 ms。 | `target/interop/host-recovery-6340-1797680290361` |
| 中文讲解叠加循环音乐 | 卡通鸭、Copper Fox、Seed-san 各录约 6 秒。先手动打断，再次插播并切出角色。解码后扣除 500 Hz 音乐分量，讲话窗口的剩余信号均方根为 3084–3865，打断或切出后 350–850 ms 窗口为 4–7。背景音幅度仍在 1430 以上。对比闭嘴基准帧，讲话时嘴部像素平均 RGB 变化峰值为 204–236，打断后低于 4。 | `target/interop/host-speech-15956-1797680168888` |
| 通用节目回归 | 两路收流的素材音画起点差均为 23 ms。另一组切场测试中两个接收端均在 3080 ms 切换，竖屏录像与收流的 151 个 H.264 包一致。 | `target/interop/clip-take-6340-1797680295774`、`target/interop/scene-cut-6340-1797680303959` |

本次语音使用 Windows 本机合成，背景音乐使用测试音。上述观察窗口不能代表打断延迟或音画偏差 P95。角色与媒体在此版本仍共用节目原声音量。真实摄像头和麦克风、真人接管、双画幅字幕安全区、真实平台长播、macOS 及跨系统迁移尚未验收。

### 构建与复验

本机安装包为 `target/installer/OrangeStreaming-0.2.3-x64.msi`，SHA-256 为 `45ed66e43a4504242e6bea2685e67371e734f8b909f8a8e51ea0957eb1f52f2e`。只读核对 9 个包内文件通过，未签名，未实装升级。复验时使用 Windows 中文语音，并将 FFmpeg 和 FFprobe 加入 PATH 或将 FFMPEG_BIN 指向它们所在的目录。

```powershell
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.3-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --workspace --locked --test interop -- pattern:: recording:: media:: host:: --include-ignored --skip recording::local_character --test-threads=1 --nocapture
```

## 2026-12-19 · Windows 0.2.2 内测 · 本地视频与音乐

在「直播中控 → 场景制作 → + 视频 / 音乐」添加 MP4、MP3、M4A 或 WAV。桌面预览静音，播出另有独立控制。现场暂停只冻结所选视频及其音轨，其他素材继续。视频可选循环、播完隐藏或保留最后一帧。更换场景重新开始播放。每个素材在独立线程预读，横竖屏共用节目采样时刻，同一文件的重复图层只混入一次音频。

导入以内容摘要标识本机副本，控制消息不携带原文件或路径。素材缺失或预加载失败时保留原场景。含音视频的场景包使用 ORSCENE2，先写原有清单和图片，再按清单内媒体摘要和格式排序写入去重的原文件。单个文件上限 2 GiB，每包媒体总量上限 4 GiB。无媒体时沿用 ORSCENE1。原文件保留元数据，导出前要核对内容。

### 验证结果

本轮工作区默认测试通过 90 项、忽略 46 项。另跑场景、媒体、测试信号和录制联调共 14 项，均通过。桌面无窗口测试覆盖音乐导入、暂停、继续、循环、静音、重新播放和保存。素材库测试覆盖大于单次复制缓冲的文件、去重、截断及损坏拒绝。270 ms 的 WAV 循环用例验证了素材长度不是 40 ms 整数倍时，跨循环处不额外补零。

| 实测 | 观察结果 | 本机目录 |
|---|---|---|
| 30 fps MP4 切入 25 fps 横竖双路输出 | 两个独立接收端各解码 105 帧。节目时间 640 ms 出现首帧，663 ms 首次检出音频，1,640 ms 画面变色，3,640 ms 播完。23 ms 为本次样本的音画起点差。 | `target/interop/clip-take-3056-1797678353205` |
| MP4 原声和循环 WAV | 151 帧本地录像，音乐循环 5 次。暂停视频时 1 kHz 原声幅度从约 4,105 降到 0.04，500 Hz 音乐保持约 2,047。单独静音音乐后原声继续。缺失素材的切场被拒绝。 | `target/interop/clips-3056-1797678361151` |
| 无声 MP4 与音频格式 | 无声 MP4 跨目录导入后仍能播放并在末帧定格。WAV、MP3、M4A 测试文件均解出有声采样。 | `apps/media-worker/tests/interop/media.rs` |

测试使用本机 Windows Media Foundation。FFmpeg 只用于生成输入和独立解码。受系统解码器、视频尺寸和素材编码限制，尚未验证所有格式变体、长片和 Mac 播放。开发机的摄像头及真实音频端点未在本轮开启。

### 构建与复验

本机安装包为 `target/installer/OrangeStreaming-0.2.2-x64.msi`，SHA-256 为 `cced39f314d5eeebd20dc9d03ddd2976ec324711f2cffd97a322d2966353a869`。只读验证通过，安装包内 9 个文件的哈希均与发布目录及随包文档一致。未签名，未实装升级。

```powershell
cargo xtask package-windows
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.2-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --workspace --locked --test interop media:: -- --ignored --nocapture --test-threads=1
```

## 2026-12-19 · Windows 0.2.1 内测 · 摄像头与三路混音

本轮接入摄像头图层、节目原声、麦克风与系统播放设备回环。设备能力处于内测阶段，推荐先使用「仅录制」验证画面和声音。[操作步骤](../packaging/windows/studio.md)

- 摄像头使用 Windows MediaCapture 和 MediaFrameReader 的视频共享只读模式。选择具体视频流才会开启预览，避免自动启用默认相机。按[微软的共享模式说明](https://learn.microsoft.com/en-us/windows/apps/develop/camera/process-media-frames-with-mediaframereader)，共享读取时不更改设备设置。工作台设置的是输出宽度和取帧上限。绑定信息只用于本机场次，不写入场景包。
- 麦克风和系统声音均为按场选择的独立输入。WASAPI 按设备混音格式读取，支持 16、24、32 位整数 PCM 和 32 位浮点，混为单声道并转换到 48 kHz。每路最多缓冲 160 ms，过期样本丢弃，断开时补静音。设备断开不会自动打开其他设备。
- 三路输入先独立调音，再混入一条节目音轨，推流和录像共用该混音结果。全场静音作用在节目送出端，监听音量仅影响本机。监听与系统声音来自同一设备时，工作台拒绝播放监听音频。角色打断的静音判断只使用原声，允许其他音轨继续播放。

### 已验证和待验证

0.2.1 工作区默认测试 85 项通过、42 项忽略。额外执行的 10 项场景、测试信号及录像联调全部通过。场景切换测试中横竖屏各录得 137 帧，竖屏接收端的 137 个 H.264 包与本地录像逐包一致。工作区格式、相关 Clippy 检查及 Windows 构建均通过。

安装包位于 `target/installer/OrangeStreaming-0.2.1-x64.msi`，SHA-256 为 `61fedd4af10124622312e343a75a82c24032a908865a8357b845ff5c0d71ebee`。只读验证了产品系列、版本、校验文件和包内 9 个文件的哈希。未签名，未进行实际安装和升级验证。

摄像头列表枚举发现 1 路彩色视频流。默认测试用内存合成的 Windows SoftwareBitmap 检查 BGRA 到 RGBA 的颜色和行跨度，用模拟设备验证故障隔离，并核对新建摄像头图层和重开场景不自动启用设备。未实际打开相机或麦克风，真实相机取帧、设备拔插、系统回环、回声、双进程共享与端到端稳定性仍待验证。

合成音轨测试将 500 Hz、1 kHz、2 kHz 分别按 44.1、48、96 kHz 采样，核对各路增益、单路静音、全场静音及削波保护。另一次本地录像切换节目原声 100%、50%、全场静音和恢复，FFmpeg 解码峰值分别为 4138、2067、0、4146。样本保存在 `target/interop/recording-mix-22104-1797676507360`。该录像仅使用测试声，不含麦克风或系统播放内容。

```powershell
cargo test --workspace --locked
cargo test --locked -p orange-capture enumerate_video_sources_without_opening -- --ignored --nocapture
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --workspace --locked --test interop recording::programme_mix_gain_mute_restore_in_recording -- --ignored --nocapture
```

## 2026-12-19 · Windows 0.2.0 内测 · 窗口与显示器采集

在「直播中控 → 场景制作」添加窗口或显示器图层，点击选择按钮后再选具体来源。首次使用建议先选「仅录制」。窗口隐藏、最小化或关闭时受影响的图层显示灰色占位，其他图层与节目时钟继续运行。窗口关闭后需重新选择，程序不会改采整个显示器。更换播出来源前先确认预览，再点「切到直播」。详见[随包指南](../packaging/windows/studio.md)。

新增的 orange-capture 使用 Windows Graphics Capture 与 Direct3D 11。每个进程按目标复用采集会话，采集线程只保留最新画面，媒体进程每轮取样一次供横竖两路使用。预览和后台播出分别持有自己的采集会话。只读场次状态返回来源类别和图层编号，不返回目标句柄、原窗口标题或设备名。场景存档和移交包会排除本机绑定。

真实窗口联调创建一个不抢焦点的临时色块窗口，只按该窗口句柄采集。测试依次检查红色首帧、重复切场、缩放后变绿、隐藏占位、恢复绿色、关闭占位，以及尝试重新切入已关闭来源时保留原场景。FFmpeg 从本机录像解码出 50 帧，视频时间戳间隔 40 ms，五个状态的中心像素均符合预期。证据为 `target/interop/window-12184-1797674269423.flv`。未采集用户的整个桌面，整屏实测、多显示器拔插、受保护内容、长时间稳定性和 Mac 适配仍待验收。

安装包对应的发布版媒体程序也通过相同测试，解码 50 帧，证据为 `target/interop/window-22696-1797674733138.flv`。在有交互式 Windows 桌面、FFmpeg 和 ffprobe 的环境复验。此命令只运行专用测试窗口用例。

```powershell
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
cargo test --workspace --locked --test interop capture::selected_window_resize_hide_restore_close_and_record -- --ignored --nocapture
```

工作区默认测试 71 项通过、39 项忽略，相关 Clippy 和工作区格式检查通过。另行复跑 9 项场景、测试信号与录制联调均通过。0.2.0 x64 内测安装包生成在 `target/installer/OrangeStreaming-0.2.0-x64.msi`，SHA-256 为 `0a79da312dffb0173ecaf9efcc65d0786237d8af230f5f8d1425309a32700ee8`。只读核对了产品系列、版本、校验文件及 9 个程序和文档的安装包文件哈希。本轮未执行实际安装、升级、卸载或重装。

```powershell
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.0-x64.msi).Path
cargo test --locked -p xtask --test windows_msi verify_packaged_release_without_installing -- --ignored --nocapture
```

## 2026-12-19 · 0.2.x · 独立录像与推流隔离

Windows 开发构建支持仅录制、仅推流、推流并录制。场景、测试信号和角色节目可选择一个录像画幅，同画幅复用网络编码。外部输入直接封装原有 H.264 和 AAC 数据。软件自身写入 FLV，FFmpeg 仅用于测试和独立解码。

1. 在「直播中控」选择节目源和输出方式。仅录制时不必配置推流目标。选择现有可写目录，设置每段时长，默认 30 分钟。分段在到达设定时间后的首个关键帧生效。文件名自动生成，已有文件不会被覆盖。
2. 录制时中控显示状态、文件路径、段数、累计时长、数据量和可查询的磁盘剩余空间。暂停、恢复和外部信号重新连接都会分段。恢复需等下一个关键帧。推流时可「单独停止录制」并重新开启，亦可逐路停推。关闭窗口后仍在录制，结束时请在中控停止本场。
3. 在「场次记录」中查看每段录像的本机路径、大小、时长和是否正常结束。程序异常退出后，未完成的段会标记为需要检查，已结束的段可独立播放。复制路径到播放器时请使用原始文件所在的机器。导出的 JSONL 诊断省略录像路径。
4. 每个媒体进程同时录制一个画幅。录制队列上限为 192 个媒体包和 16 MiB 负载，任一超限即停止接收新的录制数据，已入队的数据由写入线程处理。Windows 可用空间低于 512 MiB 时中控提示，低于 32 MiB 时尝试结束分段并停录。写入失败只影响录像。暂不自动删除旧文件。

### 录像复验

设置 `FFMPEG_BIN` 为包含 ffmpeg 和 ffprobe 的目录。角色开场词测试额外需要可用的 Windows 中文语音引擎。`ORANGE_TEST_NATIVE_EVIDENCE` 可选，用来保留录像样本和脱敏诊断。测试使用临时房间与回环收流地址，异常退出测试仅终止自己启动的临时子进程。

```powershell
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo build --release --locked -p orange-avatar-worker
cargo test --release --workspace --locked --test interop recording:: -- --ignored --nocapture --test-threads=1
```

开发机曾在未优化的 2D 首帧上超过 160 ms 超时。将开发配置中的 image 和 orange-avatar 单独优化后，720p 测试里三个未缓存口型分别耗时 75、37、35 ms，复用缓存为 1–2 ms。此处为单进程短测，未包含编码与网络。沙箱内的 Windows 语音合成返回 0x800455A0。在本机用户环境，发布版和优化后的调试版分别录下 175 帧和 168 帧 2D 角色画面及可闻的中文开场词。

本轮工作区默认测试通过 65 项，忽略 37 项。另用 FFmpeg 复验场景、测试信号和录像，工作区格式及相关 Clippy 检查通过。桌面无窗口点击测试确认「仅录制」不会带出已填写的推流地址，场次诊断不含录像路径。用阻塞的测试消费线程和模拟剩余空间验证队列上限和低空间停录，未实际填满磁盘。

| 实测项 | 结果 | 本机证据目录（相对于 `target/interop/`） |
|---|---|---|
| 仅录制 | 竖屏三段分别解码 50、33、35 帧。暂停、恢复和暂停中结束均成功。自动分段两侧的 AAC 包间隔为 21 ms。 | `recording-only-32132-1797672827721` |
| 录制与直播隔离 | 录制停止、无效目录失败、重新录制期间，健康连接连续收到 90 帧，时间戳间隔为 40 ms。 | `recording-stream-32132-1797672832166` |
| 双画幅切场同时录制 | 横竖屏在节目时间 2,160 ms 切换，竖屏接收端 123 个视频包与本地录像对应包的 H.264 内容逐包一致。 | `scene-cut-32132-1797672800578` |
| 角色开场词 | 零推流目标时，录像开始写入后触发中文开场词。 | `recording-character-23336-1797672629207`、`recording-character-25196-1797672863363` |
| 输入重连 | 两次外部发布各录下 63 帧 320×180 画面及音频。 | `recording-external-32132-1797672821828` |
| 异常退出 | 强制结束测试进程后，完成段可独立播放，未正常结束段单独标记，两段合计解出 78 帧。本次结果不能保证任意断电时最后一段都完整。 | `recording-crash-32132-1797672817236` |

当前只支持单画幅 FLV 录像，尚未实现多音轨、MP4、MKV 或自动保留期管理。Windows 长播与 Mac 实机互通仍需独立验收。

## 2026-12-19 · 0.2.x 第一阶段 · 图片、文字和场景移交

在「直播中控 → 场景制作」使用以下操作。开发构建的启动命令见下方「在桌面上使用」。

- **添加图片**　点击「+ 图片」选择 PNG 或 JPEG。默认保持原比例，勾选「拉伸填满」可铺满图层。PNG 透明度会与图层不透明度相乘。文件上限 16 MiB，单边不超过 8,192 像素，单张最多 16,777,216 像素，每场景不同图片合计最多 25,165,824 像素。
- **编辑标题**　点击「+ 文字」，输入最多 4 行、共 120 字。可选颜色和 12–160 的字号，超出图层时自动等比缩小。工作台使用本机中文字体，未找到字体或缺字会提示。移交到另一台电脑后应检查字体与排版。
- **恢复素材**　导入后工作台使用本机图片库中的副本，移动原图不影响播出。点「重新校验图片」检查副本。如有缺失或内容不符，在对应图层点「重新选择图片」恢复或替换，位置、裁剪、层级和透明度保留。媒体进程会在切换前独立校验并预先合成横竖画幅，失败时保留正在播出的版本。
- **移交场景**　点「导出当前场景」，选择一个新文件名，得到 `.orange-scene` 文件。接收方点「导入场景包」会追加为新草稿，原场景和当前直播都保持不变。包中包括所选场景的文字、图层、横竖布局、提示音设置及引用的全部图片，包含隐藏图层。导出前检查隐藏内容。工作台不会附带本机路径、系统字体、推流配置和账号凭据。

无音视频的场景包格式为 `ORSCENE1`，后接 UTF-8 场景 JSON 和按摘要排序、去重的图片原文件。每段前有 4 字节小端长度。导入前检查版本、清单、素材尺寸与内容、文件截断及尾随数据。无效包不会追加场景。当前验证覆盖同一 Windows 主机的两个独立用户数据目录，Mac 实机互通仍待验证。

### 本轮复验

默认测试 59 项通过、32 项忽略。另跑 5 项测试信号与场景联调，其中 2 项使用独立 FFmpeg 接收器。桌面无窗口测试覆盖导入、校验、重新绑定、保存重开、场景移交与撤销追加。工作区格式、桌面与媒体构建以及相关 Clippy 检查通过。

配置 `FFMPEG_BIN` 后，以下命令会在测试结束时保留两路收流、切换后的 PNG 截图和 `report.json`。测试使用临时用户目录和回环接收器。

```powershell
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --workspace --locked --test interop pattern:: -- --include-ignored --nocapture --test-threads=1
```

本轮记录位于 `target/interop/scene-cut-9768-1797670826450`。接入一张 349,571 字节的透明图片和「橙子直播」标题，场景 JSON 为 1,129 字节。删除待播图片后切换被拒绝，恢复后两路均在节目时间 2,120 ms 切换，各解码 124 帧。横屏不透明、半透明、全透明三处亮度为 244、137、30，竖屏为 244、138、31。切换后移除素材未中断当前画面。这一轮的 FLV 是测试接收器的输出。

## 2026-12-19 · 0.2.x 第一阶段 · 房间场景与双路切换

桌面开发构建已接入「直播中控 → 场景制作」。首批图层为测试信号和纯色。角色节目、外部转推和单独测试信号仍可从原入口使用。下方有构建及启动步骤。

1. 在房间中选择「全屏测试」或「画中画」，也可新建、复制、改名、排序、删除场景。每房最多 32 个场景，每场景最多 12 个图层。修改自动保存在当前房间，撤销与重做限当次编辑。
2. 选择横屏或竖屏，点击画布或图层名称选中图层。拖动改变位置，也可输入位置、尺寸和裁剪值。1000 表示整幅宽或高。不透明度、位置、裁剪、显隐按画幅保存。背景、图层顺序、颜色和锁定状态在两种画幅间共享。
3. 预览静音，不主动推流。同步提示音按场景保存，默认关闭。实际发送前核对各目的地的地址、画幅及提示音设置。直播中修改或删除草稿不会改变当前输出。点击「切到直播」后，以中控返回的播出名称和版本为准。
4. 两种画幅预先验证并准备完成后，媒体进程在同一个节目采样位置切换画面和提示音。无效布局、过期指令与重复请求都不会覆盖当前版本。场次记录保存场景编号、播出版本和节目时间。

**验证记录**　Windows 开发构建成功，默认测试 52 项通过、32 项忽略，格式及桌面、媒体、节目库 Clippy 检查通过。无窗口 egui 测试覆盖拖动、锁定、撤销重做、横竖屏独立显隐，SQLite 测试覆盖重开、旧版本写入拒绝和跨房间隔离。

另用下面的联调命令运行 4 项测试，其中 2 项需要 FFmpeg。最终一轮两个本机 RTMP 接收端分别解码 143 帧，在节目时间 2,960 ms 同步切到画中画，帧间隔保持 40 ms。验证两路画中画位置不同、切换后短音停止、旧场次请求被拒绝、重复请求仅记一次切场。这是本机短测，尚未验证公网、实际设备或 Mac。

```powershell
cargo test --workspace --locked --test interop pattern:: -- --include-ignored --nocapture --test-threads=1
```

场景与录像的操作说明已纳入 0.2.0 内测版。

## 2026-12-19 · 0.2.x 第一阶段 · 无角色测试信号

开发起点为 0.1.20 工作区。开发顺序见[长期目标](roadmap.md)和[场景故障测试](scenes.md)。

### 在桌面上使用

在 Windows 开发机从仓库根目录运行以下命令。

```powershell
cargo build --locked -p orange-streaming -p orange-media-worker -p orange-avatar-worker
.\target\debug\orange-streaming.exe
```

从「总览 → 直播中控 → 测试信号」进入。切换横屏和竖屏可检查布局，本地预览不连接推流目的地，不创建场次。需要实播时，先核对保存的目的地和每路画幅，确认后点击「开始推送测试信号」。同步提示音默认关闭，勾选后，接收端每秒听到一次与底部白条同步的短音。直播监听的音量和静音只影响本机。

### 已实现与待完成

- 独立的测试源按 48 kHz 时间线产生彩条、移动标记、闪白和可选 1 kHz 短音。横竖画幅共用音频编码。测试节目不创建角色渲染进程或语音控制器。
- 桌面本地预览直接使用共享测试源。媒体进程另支持带控制令牌、无场次且目的地为空的测试信号预览，请求快照时提供横竖屏缩略图，控制管道关闭后退出。兼容原有外部输入和角色配置。
- 当前编码仍为 25 fps。30、59、60 fps 只做了节目采样位置计算测试。
- 后续的场景制作复用此测试源，独立测试信号的原有配置仍可用。

### 复验

默认测试包含节目时钟、音频分块、配置互斥、桌面无窗口绘制与点击、媒体进程的零目的地预览。双路联调额外需要 Windows Media Foundation、FFmpeg 和 ffprobe。将 `FFMPEG_BIN` 指向包含两项工具的目录，或把两者加入 PATH。

```powershell
cargo fmt --all -- --check
cargo test --workspace --locked
cargo test --workspace --locked --test interop pattern:: -- --include-ignored --nocapture
```

联调只向本机两个临时 RTMP 接收器发送，临时 FLV 在测试结束后清理。检查 1280×720 和 720×1280 两路视频的帧间隔、接收端解码帧数和闪白附近的提示音。各路独立等待关键帧，开始时间和总帧数可以不同。闪白与音频起始时间的差值只描述这段测试信号在回环接收端的相对同步，不代表真实平台延迟。

本次 Windows 开发构建的工作区默认测试通过 45 项，忽略 31 项。另行执行的双路 FFmpeg 联调和外部节目接管测试均通过。最终一轮两路各解码 99 帧，相邻视频时间戳间隔为 40 ms，每路测得三个闪白与短音起点，差值均约 0.042 ms。桌面、媒体进程、节目库的 Clippy 检查与工作区格式检查通过。
