# Orange Streaming · 0.2.193 development preview

The Mac studio can [save destinations in Keychain](mac-targets.md) on explicit confirmation. First launch and room changes leave destinations unloaded. Native prompts and signed-build upgrades still need Mac verification.

[Capture history](native-capture.md#find-the-longest-capture-intervals) now reports programme positions for the longest input interruptions, near-black pictures and unchanged samples. Existing sessions retain their measured durations. New native recordings can [open a matching MP4 frame](native-capture.md#open-matching-recording-segments) or show the FLV time in each matching part.

Shared audio readers now handle [one burst crossing the start threshold and the ring limit](timed-microphone.md#how-the-reader-handles-a-burst-after-release) without withholding the samples needed by the mixer. The desk and session diagnostics distinguish split deliveries from lost samples. The earlier Apple silicon continuity incident still needs native confirmation.

Optional local [follow-up preparation](answer-preparation.md#leave-room-for-a-quick-question) now waits 1.5 seconds by default. The studio and Windows rooms can adjust this delay, skip one preparation and inspect skipped and cancelled counts. Each dispatched preparation can use one extra local inference request. Preparation is off by default.

During local presenter shows, choose [how many prior exchanges to include](answer-history.md). A shorter window can reduce prompt processing. The worker keeps the six most recent exchanges available until cleared or replaced. Independent questions remain isolated.

The studio and Windows rooms now show [time to first presenter audio](question-timing.md) for typed and spoken questions in separate windows. Reviewed answers split draft generation, operator approval and synthesis startup. The [0.2.192 Windows beta](windows-beta.md) remains the current packaged release. The preview keeps team schema 28.

The [unsigned Windows beta](windows-beta.md) adds an [offline node check](node-package.md). Run it against the extracted ZIP from a trusted matching installation. Compare all three executables and the team guide before the off-air database upgrade.

A [brief delay on a private recording](recording-encoder-recovery.md#a-brief-delay-on-a-private-recording) can finish within the following tick without splitting the file. Network sends keep the shared 55 ms budget. Check the recording counters and saved files. Native Mac verification remains open.

The [microphone protection check](timed-microphone.md#read-the-nine-protected-blocks) now uses the scene mixer's I/O and timer configuration and records each of the nine protected reads. The packaged microphone check, stalled-reader relock, runtime test, shared audio and routing trials passed on [Apple silicon](https://github.com/jihuisoftware/orange-streaming/actions/runs/53029923741/job/164208251146) and [Intel Mac](https://github.com/jihuisoftware/orange-streaming/actions/runs/53029923741/job/164208251236) at revision 28126a8b. That run predates the private recording wait and answer timing changes.

A later [Apple silicon run at 513e0748](https://github.com/jihuisoftware/orange-streaming/actions/runs/53038104153/job/164238540354) failed repeated shared-audio continuity. The timed microphone, stalled-reader and audio routing checks passed in that job. The cause remains open. The [shared-audio runner](../tools/test-support/audio-check.mjs) now publishes bounded counts and timings on failure without exporting arbitrary report text. All continuity assertions remain in force.

[Live handoffs](node-transfers.md#capacity-during-a-handoff) now protect the last target slot while the old publisher stops. This beta needs [team schema 28](team-upgrades.md). The earlier 0.2.192 preview used schema 27. Check the binary before deploying.

[Whole-show maintenance planning](node-maintenance.md#keep-one-node-throughout-a-show) checks whether a single alternate node can cover each show throughout the next 24 hours. The read-only report distinguishes conflicts from incomplete searches.

The 0.2.191 beta introduced a [local media decoder check](native-media.md#check-the-installed-decoders) in both quick-start panels. That beta used team schema 27. Native Mac verification and hardware acceptance are open.

[Timed microphone recovery](timed-microphone.md#how-the-reader-handles-a-burst-after-release) preserves fresh speech during a brief buffer wait after unlock. The packaged check uses the live programme clock and records delivery gaps and scheduling lateness on failure.

Windows can [import and play local media in deep folders](native-media.md#deep-local-folders-on-windows), including library files whose generated names cross the traditional path limit. The same path handling covers scene packages, replays, stills, highlights and recovery copies.

On concurrent Mac outputs a [prepared moving opening](static-encoding.md#joining-a-prepared-moving-opening) can accept a new route twice per second without restarting the native encoder. Native Intel Mac recording continuity and playback on both Apple targets still require verification.

The [microphone protection check](timed-microphone.md#check-the-packaged-microphone-lock) runs on the installed worker at both programme rates. It tests signal loss, the three protected sends, renewed approval and capture release without using real devices.

[Silent highlights](recording-highlights.md#silent-copies) are available in the archive and the [live replay preview](instant-replay.md#review-a-saved-replay-during-the-show). The live preview exports only silent copies. The archive defaults to keeping the original recording mix.

After a shared microphone or system audio reader overflows, the [sound desk](sound-desk.md#恢复时清理的采样) reports how many samples were discarded to restore its normal reserve. A timed microphone stays locked until the operator confirms again. Native Mac recovery remains under verification.

The studio and team service [recheck pending comments after losing a YouTube page](comment-recovery.md). Existing approvals cannot carry over to a reloaded question. The team database remains at schema 27.

[Local comment answers](comment-watch.md) now require continued contact with the selecting desk when using matching current versions. A local receipt distinguishes a requested withdrawal from a submitted stop.

The independent studio and Windows rooms show [voiced interruption timing](interruptions.md). A new operator line waits for the previous stop to reach the encoder.

[Windows 0.2.190](windows-beta.md) keeps team schema 27. The Windows packages remain unsigned. The Mac build can learn [short static visits](static-encoding.md#one-second-slides-between-clock-boundaries) that straddle a whole second. Native Mac receiver timing still requires verification.

A [timed microphone release](timed-microphone.md#recovering-from-an-audio-interruption) now ends on signal loss even if the same capture service stays connected. The desk shows interruptions separately from reconnects.

The [audio review](sound-desk.md#开播前核对声音去向) flags presenter speech on layouts without a visible host and video audio that remains in a [clean recording](clean-recording.md). The native workflow checks the actual monitor feed alongside local and receiver recordings.

[Window recovery and short interruptions](native-capture.md#restore-the-selected-mac-window) now clear delayed images across readers. Mac window recovery still requires a live session with screen access.

The independent studio now offers [Mac monitor output selection](sound-desk.md#select-a-playback-device-on-mac). Native device and hot-plug checks remain open. Windows device acceptance is separate.

[Windows 0.2.189](windows-beta.md) adds [team audio alerts](team-audio-alerts.md) and [separate sound checks for recovery](recovery.md). Team services require PostgreSQL schema 27. Follow the [maintenance procedure](team-upgrades.md) before starting the service. Windows packages are unsigned. Keep a matching database backup for rollback to 0.2.188.

[Windows 0.2.188](windows-beta.md) includes [dual-stack publishing and connection history](dual-stack.md), [server checks without a key](route-check.md) and [PNG export from recordings](recording-stills.md). The unsigned packages retain team schema 26. Connection details are local, optional and readable without a profile conversion.

2027-01-01 · Windows x64 内测。个人直播主流程已能试用。真实平台和生产环境尚未验收，macOS 仍是开发版本。Windows 首发、团队完整版和 Mac 发行可分别判断进度。

[Windows 0.2.187](windows-beta.md) includes [capture binding review](capture-bindings.md), [size locks](native-capture.md#lock-the-reviewed-capture-size), [comment holds](comment-hold.md), [maintenance overlap checks](node-maintenance.md#compare-overlapping-shows) and [explicit MP4 audio timing](recording-timing.md#check-the-aac-start-of-an-older-mp4). The unsigned packages retain team schema 26. Confirm compatibility before rollback. New size locks and MP4 metadata require matching readers. Native Mac playback verification remains open.

Windows 0.2.186 includes [four live layout memories](layout-memories.md), [combined movement and fading](live-placement.md#move-and-fade-on-the-same-frame) and [package verification for saved rooms and queued shows](booking-checks.md). The unsigned test packages retain schema 26. Mac builds include an [AAC timing check](parallel-encoding.md#apple-encoder-timing) that still requires native verification.

Windows 0.2.185 adds [on-screen replies](live-cards.md#reply-on-screen-without-speech), [three independent loudness meters](mix-loudness.md), [input monitoring](native-capture.md#check-an-input-under-the-overlays), [single-visit playlist adjustments](live-hold-timing.md) and a preview that adapts to the available workspace. The unsigned beta keeps team database schema 26.

Windows 0.2.184 includes three [built-in starter rooms](starter-rooms.md), portable prompter scripts, corner zooms, recording deadlines, repeated questions and a local reconnect rehearsal. It keeps team database schema 26. The Windows packages are unsigned test builds. Physical device, real platform, production upgrade, signing and Mac acceptance remain open.

Windows 0.2.182 bundles the independent studio, rooms and team tools. The Start menu now includes **Orange Streaming 独立工作台** for direct access to scene production and output controls. The beta also includes live placement, microphone timers, mixer memories, publishing and recording adjustments, guided replies, poll follow-ups and node maintenance checks. Public signing, real accounts, physical devices and native Mac delivery remain separate.

Windows 0.2.181 introduced [operator holds](operator-holds.md), [comment rehearsal](comment-rehearsal.md) and [viewer mutes](viewer-mutes.md).

[Windows 0.2.180](windows-beta.md) combines [independent publishing windows](publishing-windows.md), [timed playlists](timed-playlist.md), [encoder recovery](recording-encoder-recovery.md) and local picture and sound alerts. The unsigned beta packages now share executable copies and a versioned release receipt.

Version 0.2.179 adds a [read-only database check and controlled upgrade](team-upgrades.md). The Windows packager checks the actual service version and schema before publishing the portable folder, MSI or node archive. Team deployments require schema 26. This build includes [daily and weekly bookings](booking-series.md), [calendar lookup and rescheduling](rescheduling.md), [monthly room usage](room-usage.md), [excerpt rehearsal](media-trim.md), [live replay review](instant-replay.md) and [return to a prepared segment](host-return.md).

Version 0.2.178 adds an optional [platform status watch](platform-watch.md) for each connected local YouTube or Twitch target. Changes appear outside the collapsed inbox. A status lookup never controls publishing or registers a viewing observation.

Version 0.2.177 adds optional [speech compression](speech-compression.md) for microphone and presenter signals. Rehearsal and live controls offer independent thresholds, ratios and timing. Each mix reports the gain reduction applied to its own signals.

Version 0.2.176 lets a local operator [switch recording folders](recording-relocation.md) at a keyframe without stopping the recording or reconnecting streams. The writer keeps the old file available until it has written the candidate file's first video packet. The existing recording fault and retention rules remain in force.

Version 0.2.175 adds [eight directional slide transitions](slide-transitions.md) and a nine-step playlist example. It also includes [recent scene recall](scene-recall.md) and [manual drafting after a model failure](draft-recovery.md) from the development previews. A playlist using slides needs a 0.2.175 or newer reader.

Version 0.2.174 adds [a one-shot backup recording](backup-voice.md) to the independent studio and Windows presenter rooms. Operators can play an approved WAV manually or opt into automatic playback if the first speech synthesis attempt fails during a local question or announcement.

Version 0.2.173 adds [live presenter caption controls](live-captions.md) to the independent studio and Windows rooms. Operators can change speech and product headings independently on each canvas, preview layouts and apply both on one programme frame. Saved rundowns and clean recordings keep their existing behavior.

Version 0.2.172 adds [multi-layer arrangement](layer-arrangement.md) to the studio and Windows room editor. Move and resize a selection, align its members or distribute gaps. Apply the batch as one reversible edit on the chosen canvas. Existing scene formats remain unchanged.

Version 0.2.171 adds a [searchable scene overview](scene-overview.md) to the studio and Windows room editor. Browse both canvas layouts, filter by source and choose a preview with a click or a number shortcut. A separate take still controls the live programme.

Version 0.2.170 lets Windows operators [keep individual recording files](rolling-retention.md) during rolling retention. A protected file remains in its original directory in addition to the normal retention allowance. The local history marks the file without exposing its path in diagnostic exports.

Version 0.2.169 adds [manual recording splits](manual-recording-split.md) in the studio and Windows rooms. The next usable video keyframe starts a new recording file. The stream keeps its connection. Rolling retention requires confirmation because the earliest file may expire sooner.

Version 0.2.168 adds [four customizable color transitions](transition-rehearsal.md#try-the-color-transitions) to the studio and Windows rooms. Rehearse a solid color fade, opposing diagonal sweeps and a diamond reveal on both layouts. The built-in demo fills an empty playlist with five steps. Playlists using these effects require 0.2.168 or later.

Version 0.2.167 adds [one-output retry](team-retry.md) to the team console. An operator can skip the current backoff for one destination while the rest of the programme stays live. The worker confirms the action separately from reconnection. The service continues to use schema 25.

Version 0.2.166 adds [incident review by show](alert-review.md) in the team desktop. Open a timeline, measure time with overlapping alerts counted once, inspect the reporting node and delivery counters, and export a redacted snapshot for offline checks. The service continues to use schema 25. Forward authenticated POST requests to /v1/team/alerts.csv when using a reverse proxy.

Version 0.2.165 adds [durable team alerts](team-alerts.md). The service samples scheduled shows and records affected generations and destinations. Operators can acknowledge an alert without changing the live programme. **This release migrates PostgreSQL to schema 25.** Back up the database and node configuration before deploying matching service and playout binaries. Older binaries cannot start against the upgraded database.

Version 0.2.164 adds [team multiview](team-multiview.md) to the shared desktop and service. Team members can check multiple current shows and their landscape and portrait pictures. Operators and administrators can switch an individual scene show to standby and confirm its return. The service uses the existing membership, generation, queue and audit checks on schema 24. The Windows exercise uses separate processes on one machine.

Version 0.2.163 adds an optional [multiview](room-multiview.md) to the Windows room overview. Each page shows up to four local rooms with destination and recording health. A room can enter emergency standby independently. Restoration needs explicit confirmation tied to the session, standby state and current scene version. Public playback and separate physical computers remain unverified.

Version 0.2.162 adds [scene preloading and scheduled takes](room-switching.md) to Windows rooms. The room desk can rehearse a transition, preload one approved preview and switch on a timer, media end or slideshow end. The room overview summarizes current automation from recent records. Physical capture and public viewing remain separate checks.

Version 0.2.161 brings [scene playlists](room-playlists.md) to Windows rooms. Operators can review automatic cuts, transitions, media gain changes, linked cards, narration and an optional final stop. A confirmed playlist continues when the operator leaves the room desk. The playlist draft is local to the room. The team database remains at schema 24.

Version 0.2.160 adds [saved card decks](card-decks.md) to Windows scene rooms. Operators can rehearse, review and rotate a saved list without a presenter. Each room has a separate draft in its local SQLite database. A profile backup includes the saved text. A room package includes it only by explicit selection. The team database schema stays at 24.

Version 0.2.159 adds [cards and polls to Windows scene rooms](room-graphics.md). Operators can display a product note, review a viewer question, rehearse a poll in a local recording and preview the leading scene. The feature shares the existing scene format and database schema. Live provider and viewer checks remain open.

Version 0.2.158 adds [YouTube and Twitch moderation to Windows rooms](room-comments.md). The desk can filter and shortlist comments without a presenter. A live presenter can read an approved operator reply or a reviewed model draft. Real channel trials remain open. No room or database migration is required.

Version 0.2.157 extends [protected voice questions](voice-input.md#windows-rooms) to Windows rooms with full-screen presenters or avatar layers. Both the independent studio and the room desk now offer local model warm-up, draft review and opt-in submission on release. The room format and team schema 24 remain unchanged.

Version 0.2.156 protects [voice questions in the independent studio](voice-input.md). The default gesture waits for the media worker to confirm both input mute locks and any required interruption. The locks stay on until explicitly released. Operators can keep the original mix for one gesture. The room format and team schema 24 are unchanged.

Version 0.2.155 adds [input mute locks](input-mutes.md) for local productions. F3 in the independent studio mutes both programme inputs. The operator can also lock one input using the studio or room controls. Locks persist through live mix and device changes and end with the session. The room format and team schema 24 are unchanged.

Version 0.2.154 lets an operator [set the media gain before returning to primary](team-media-fades.md#standby-and-transfer). The first primary frame can keep media silent, start a fade from zero or use the held level. This also applies to a replacement node. Older workers retain the plain return. Team schema 24 is unchanged.

Version 0.2.153 adds [team media fades](team-media-fades.md) for scheduled scenes with or without a presenter. Operators can adjust media across the public outputs and check the actual start time on the programme clock. A replacement node starts on silent standby. The plain return on that node uses the booked mix. Team schema 24 is unchanged.

Version 0.2.152 adds [playlist media fades](playlist-audio.md) to independent studio rooms. The first frame of each programmed take can change media gain on selected buses. Manual edits take priority for the remainder of that playlist run. Lists with these settings require reader 0.2.152. Team schema 24 is unchanged.

Version 0.2.151 adds [live media fades](live-media-fades.md) in the studio and Windows scene rooms. Stream, recording and monitor mixes can follow independent gains across scene changes. Emergency cover holds the current levels and silences output. The scene format and team schema 24 are unchanged.

Version 0.2.150 adds [layer reuse](layer-reuse.md) within a room. Copy multiple layers into the current draft, check both layouts and decide which local capture bindings to keep. The same action can duplicate a layer in place. Team schema 24 and the scene format are unchanged.

Version 0.2.149 adds [source cropping](source-cropping.md) on the draft canvas. Frame a source inside its visible image, preview the result and apply it to one orientation. The original media stays intact. Scene files and team schema 24 are unchanged.

Version 0.2.148 adds [direct layer resizing, snapping and alignment](canvas-editing.md) to the studio and Windows room. The selected layout or motion key changes on release. Placement controls stay in the editor. Scene files and team schema 24 are unchanged.

Version 0.2.147 adds [programme reuse](programme-versions.md) from local history and team bookings. Compare scripts, select an opening or individual items, and replace or append to the next draft. The team client and service use schema 24.

Version 0.2.146 adds [timed presenter gestures](scripted-gestures.md) to openings and scheduled speech. Operators can override them live. Upgrade the team service, clients and all nodes before saving marked programmes. The database stays at schema 24.

Version 0.2.145 adds [live presenter gestures](presenter-gestures.md) in the studio, Windows rooms and team console. Trigger supported greetings or blinks during playback. The controls use the current character and share the programme clock with speech. Team schema 24 is unchanged.

Version 0.2.144 adds [targeted team answer withdrawal](team-withdrawals.md). Compatible nodes stop a matching answer after a provider removal, ban, source revocation or explicit withdrawal. The history shows confirmed local silence separately from a request. Back up team databases before upgrading to schema 24.

Version 0.2.143 adds [team answer history](team-answer-history.md). Review manual and model-assisted selections by playout generation after chat cleanup. The console distinguishes command acceptance, approval and programme completion. Back up team databases before upgrading to schema 23.

Version 0.2.142 adds [operator-written team replies](team-replies.md). A member can propose a reply, another operator can revise or approve it, and a compatible presenter can speak it with zero model calls. Back up the team database before upgrading to schema 22.

Version 0.2.141 adds [comment shortlists](comment-shortlists.md) for the independent studio and team console. Keep up to 20 questions in review order. This release upgrades team databases to schema 21. Back up the team database before deploying the new service.

Version 0.2.140 adds [live media cues](live-media-cues.md) and brings per-file transport to the independent studio. Prepare a position, then switch playback or hold the picture at the next eligible programme frame. The current decoder continues until confirmation.

Version 0.2.139 adds [live layer controls](live-layers.md). Stage separate picture levels for each canvas, fade several layers at once and restore the previous targets. The changes last for one scene visit. Audio and source playback continue.

Version 0.2.138 adds [live output monitoring](output-monitoring.md). Compare public and clean recording pictures at the same programme sample. Listen to the stream or recording mix directly without changing any send. A recording pause ends the private subscription.

Version 0.2.137 adds [clean recordings](clean-recording.md) to local scenes. The recording and replay can omit marked visual layers, live cards and presenter captions while the network programme retains them. Source masks, required credits and standby protection remain in both pictures.

Version 0.2.136 adds [slideshow end conditions](slideshow-automation.md) to the independent studio. A finite set can trigger a prepared scene, advance a playlist or end a separately approved final hold. Linked page controls identify which action will move.

Version 0.2.135 adds [slideshow layers](slideshows.md) to local scene programmes. Presenters can step through a set of images, run it automatically, pause on a page and resume. The two layouts share a clock. Other layers and audio keep playing.

Version 0.2.134 adds [presenter caption layouts](presenter-captions.md). Each canvas can have its own margins, typography, alignment, colours and product heading. The editor previews both outputs together, including the space occupied by a live card.

Version 0.2.133 adds [live text controls](live-text.md). Correct a title, replay an announcement, hide a layer or restore its original wording during a local scene programme. The saved scene and media playback keep their original state.

Version 0.2.132 adds [scrolling text](scrolling-text.md) to the scene editor and shared compositor. A text layer can repeat across the picture or clear after one pass. Draft rehearsal and scene takes use separate clocks.

Version 0.2.131 adds [reviewed catalogue updates](catalogue-updates.md). Export a room's materials, inspect changes and version conflicts, and choose which approved lines to copy into the rundown. The running show keeps its launch snapshot.

Version 0.2.130 adds [per-comment answer sources](answer-sources.md). Operators can select up to three approved products or knowledge entries for one viewer question. Both local model and manual drafts require approval. The session archive links back to the original reviewed materials.

Version 0.2.129 adds [instant replay](instant-replay.md). While recording, enable a short in-memory buffer and press F4 to save its contents as an independent MP4. Normal recording splits can occur within a replay. Rolling retention leaves saved replays in place.

Version 0.2.128 adds [live recording bookmarks](recording-bookmarks.md). Mark an interaction, product demonstration or review point while recording. After the session, filter the local notes and open the matching segment at the saved picture time with an editable highlight range.

Version 0.2.127 adds [highlight export](recording-highlights.md) to local recording review. Mark a range, check the actual first and last pictures, preview it muted and save a separate MP4 using the original encoded packets.

Version 0.2.126 adds [configurable speech ducking](speech-ducking.md). Choose which speakers trigger a reduction, which background sources dip and how quickly they recover. Preview the result and adjust it on air. Each mix uses its own audio routes and shows the trigger level separately.

Version 0.2.125 adds [resumable team scene transfers](team-transfers.md). Pause a package in the team library, retry interrupted transfers and verify the final file before saving it. Resume state belongs to the current desktop task. A server restart or idle expiry may require another full upload.

Version 0.2.124 adds [asset-free layouts](asset-free-layouts.md). Export a single design or a full set, choose scenes to reuse and fill numbered slots from a local library. The three-scene example is available in the editor.

Version 0.2.123 adds [rectangular source masks](source-masks.md) for captures, images and local video. A drag in the actual scene preview defines the exclusion on the source. It applies in both layouts. Original assets stay unchanged, including those sent in scene and room packages.

Version 0.2.122 adds [on-air timer controls](live-timers.md) in the studio and Windows room editor. Operators can pause one clock while other layers keep playing. An automatic take or approved final stop follows the linked countdown through a pause.

Version 0.2.121 adds [on-screen timers](scene-timers.md). Countdown and elapsed time layers follow the first frame of the scene. Operators can bind a one-shot take or a playlist step to an existing countdown. Ending the session still requires separate consent.

Version 0.2.120 adds [layer motion](layer-motion.md). Operators can animate position, size and opacity on independent landscape and portrait timelines. The built-in Orange Dawn scene works offline with no external assets.

Version 0.2.119 adds [audio and video fades](media-fades.md) to local media layers. Independent ramps follow the selected playback range on both canvases and all audio routes. The original media stays unchanged.

Version 0.2.118 adds [recording timing checks](recording-timing.md). Operators can inspect a single file or all original segments of a finished session, copy a report without file paths and open a muted frame window near a suspect MP4 timestamp. The results describe packet timing only.

Version 0.2.117 completes [pending AAC audio at recording boundaries](recording-boundaries.md). Manual and timed local shutdowns drain both audio mixes. A separate recording pause or stop uses a bounded copy of recording audio on the writer thread while publishing continues.

Version 0.2.116 adds [automatic shutdown after a finite playlist](playlist-end.md). The operator can opt in for one run and cancel before the final deadline. The worker completes the final timed hold or media excerpt and drains pending AAC audio before closing the outputs. The default still keeps the last scene on air.

Version 0.2.115 adds [draft media navigation](media-seek.md). A slider, original timecodes and shifted SRT cues can position and pause a local preview. Seeking leaves saved edits, live connections and the recording clock untouched.

Version 0.2.114 adds [in and out points for local media](media-trim.md). Preview, restart, loops and media-end cues use the selected excerpt. Subtitles keep their original timing. Scene and room packages retain the complete source file.

Version 0.2.113 adds [SRT subtitles for MP4 layers](media-subtitles.md). The text follows the displayed clip, including pauses and loops. Operators can align the track to a paused preview frame and choose different positions and sizes for landscape and portrait. Packages include the original subtitle file.

Version 0.2.112 adds [team presenter controls](team-programme.md). Operators can pause, continue, skip or start a chosen segment in the frozen rundown. A replacement omits the room opening and waits for explicit segment selection. Upgrade the console, service, supervisors and workers together. Schema 20 is unchanged.

Version 0.2.111 adds [per-output recovery checks](recovery.md) to the team console and run history. Operators can identify the new picture on an independent receiver or platform player. A sender report or an ordinary observation leaves playback unconfirmed. Back up the team database before migrating to schema 20.

Version 0.2.110 adds [planned transfers](node-transfers.md) between playout nodes. An administrator selects a destination for one active show. The original worker waits for acknowledgement before closing its media process. Outputs reconnect and scene shows resume under cover. Back up before migrating the team database to schema 19.

Version 0.2.109 adds an optional [model preference](model-dispatch.md) for the first generation of a team presenter show. Other eligible workers can take the show if no match is available. Recovery does not wait for a model. This release migrates team storage to schema 18. Back up before upgrading.

Version 0.2.108 adds [team booking checks](booking-checks.md) with a read-only time-window and budget estimate, package checks and separate eligibility for each worker. An optional local probe checks only configured model tags. This release migrates the team database to schema 17. Back up before upgrading. Physical multi-node and platform acceptance remain deferred.

Version 0.2.107 adds [scene narration](scene-narration.md). Choose which saved cards to read during a playlist. The studio can use the system Mandarin voice or the visible presenter's voice. Each run requires its own approval. Real broadcast acceptance remains deferred.

Version 0.2.106 adds [operator replies and product announcements](operator-replies.md). A presenter can speak a reviewed response without a language model. Every selected comment still requires operator approval. The inbox limits bursts per account and chat, and the archive distinguishes operator and model drafts. Public platform acceptance remains deferred.

Version 0.2.105 adds [audience polls](audience-polls.md) to the independent studio. Use chat from selected YouTube and Twitch destinations or rehearse offline with a clearly labelled simulated poll. The operator can preview the winning scene and approve publication of the results separately. Real platform checks remain deferred.

Version 0.2.104 adds [scene cards](scene-cards.md). A confirmed playlist can show a saved card after each transition. Try the [Pet Street room](../assets/templates/PetStreet.orange-room) with a local recording. Its illustrations and prompts are static. The room starts no capture, chat or output on import.

Version 0.2.103 adds [room card decks](card-decks.md). Prepare a set before the show, import or export it, then confirm one card or a timed rotation. The example uses a Pet Street broadcast. Real-device, account and long-duration acceptance remain deferred.

Version 0.2.102 adds [live cards](live-cards.md) for ordinary broadcasts and local recordings. Viewer cards require explicit approval and a current source connection. Real-channel and hardware acceptance remain deferred.

The [frame timing panel](parallel-encoding.md) and native trial now identify the stages of the slowest frame. Multi-picture timing measurements do not close the Intel Mac single-output performance gate.

Version 0.2.101 adds [transition rehearsal](transition-rehearsal.md) for both canvas orientations. Development is focused on features. Real-device, account, longevity and distribution acceptance are deferred. The [earlier Intel Mac frame-rate shortfall](evidence/native-0.2.96.json) remains open.

Version 0.2.100 adds [post-show review of individual replies](answer-replay.md). The operator can link a playback finding to the original chat selection. Separate observations are still required for live platform playback, authorization and the four-hour trial.

0.2.99 可在播出时和结束后核对[两路音画连续发送时长](studio-output.md#试播复盘)，并查找单独缺少音频或视频的时段。真实平台是否收到了节目，仍需在各平台观看端核对。

0.2.98 新增[随房间保存与移交轮播](evidence/windows-0.2.98-handoff.json)。[0.2.97 升级、回退与再升级](evidence/windows-0.2.98-install.json)已在开发机用未签名 MSI 复验。含轮播的新版备份需要 0.2.98 或更新版本，回退前请保留旧版备份。

## 按正式发布条件核对

按[六类验收条件](roadmap.md#正式发布的验收标准)核对，目前五类有部分验证数据，双平台真实试播仍待开始。六类都缺少正式放行所需的部分证据。表中各版本的结果仅代表相应的测试环境。

| 验收项 | 已有的可复核结果 | 仍缺的关键证据 |
|---|---|---|
| 节目质量 | [4 小时双路本机收流](endurance-windows.md)和 [25、30 fps 的 34 组已知偏差测试](evidence/windows-0.2.90-alignment.json) | 真实摄像头、麦克风、耳机与观看端的延迟和漂移 |
| 互动体验 | [三种角色共 90 次直接提问和 3 次审核](evidence/windows-0.2.89-rtmp-dictation.json)，使用合成普通话输入，三组首音 P95 均低于 3 秒 | 真实语音、多人混播、设备切换和观众端回听 |
| 真实平台 | 已整理[平台配置和接口范围](../packaging/windows/platforms.md)，已有本机发送与模拟评论记录 | 两个不同的授权平台同时播出 4 小时、两处真实观看记录、单路恢复和至少一处真实评论选答 |
| 故障恢复 | [断流与接管样本](evidence/windows-0.2.88.json)中，单路恢复监听至解码 3.058 秒，同机进程退出至备用首帧 12.83 秒 | 真实断网、跨机器失联、备用和健康路观看端连续性 |
| 耐久与隔离 | [同一台机器上的两个团队、两个逻辑节点和四路收流](evidence/windows-0.2.95-team.json)完成 10 分钟演练，每个房间 10 轮切场和问答 | 两台独立物理节点连续 24 小时，复核隔离、接管、资源与账单 |
| 桌面交付 | [Windows 安装回退与两种 Mac 架构的房间往返](evidence/native-runtime-0.2.192.json)已在托管机上实测（0.2.192 开发版 28126a8b） | 签名和公证、干净机器安装升级、两端实机权限、拔插及整场操作 |

## 已有能力

- **普通直播**　首次可先做[十秒本机试录](scene-studio.md#第一次试录)。场景和图层编辑、窗口及设备采集、混音、预览切场、独立录像、横竖屏多路推流、静音备用与故障恢复已接入。独立工作台可[并排核对预览与节目](studio-output.md#工作台布局)，[提前预载下一场景](studio-output.md#预载下一场景)并[安排自动切场](studio-output.md#安排下一次自动切场)，或[使用场景轮播](studio-output.md#场景轮播)，在播出中按设备时钟监听节目，可以[先录像再启用推流](studio-output.md#先录像再启用选定的平台)，在推流中可[单独停录和更换录像目录](studio-output.md#推流中更换录像目录)，下播后可[回放与定位录像](studio-output.md#回放已结束场次)，用[逐帧画面与声音波形](studio-output.md#用拍手录像对齐画面和声音)核对拍手时差。[使用与复验](sound-desk.md#独立工作台节目监听)。普通场景模式无需 OBS、角色或模型。支持[逐图层采集统计及故障复盘](native-capture.md#采集统计与复盘)。独立场景和外部 RTMP 转推都可[在后台继续播出并接回原场次](studio-output.md#后台继续和接回)，也可[设置本场倒计时](studio-output.md#本场定时结束)。草稿损坏时可在[资料管理中核对和结束后台场次](studio-output.md#草稿无法打开时管理后台播出)。[工作台](studio-output.md) · [采集范围](native-capture.md)
- **角色和互动**　2D、GLB、VRM 可参与混播，已有中文对话、字幕、打断、人工审核、真人接管和商品节目单。已复验连续追问、主动清空、评论上下文隔离和逐条审核。独立工作台可选松键自动提问。0.2.89 在录制并向本机回环推流时，2D、GLB 和 VRM 各 30 次合成普通话松键提问的首音 P95 分别为 2.524、2.752 和 2.525 秒。另一组未预先准备识别器的 GLB 语音测试为 3.18 秒，超过 3 秒目标。真实语音与发布硬件仍待验。[工作台样本](evidence/windows-0.2.89-rtmp-dictation.json) · [独立通路](evidence/windows-0.2.51-dialogue.json) [开发记录](progress.md)
- **团队运营**　已有成员权限、房间、场景版本、排期、节点接管、用量和账单。可查看被拒绝的读数并[复算本机账单](../packaging/windows/team-service.md#核对本机账单)。同机多进程演练已通过部分故障用例。[团队场景](team-scenes.md)
- **发布基础**　可[预览备份内容](../packaging/windows/studio.md#还原前核对内容)并检查资料盘空间。独立房间已保存的轮播可通过备份恢复，也可选入[房间移交包](scene-studio.md#房间移交)。已有 MSI、节点包、升级回退和[独立资料管理窗口](../packaging/windows/studio.md#备份还原与版本回退)。包内附[组件清单和署名](release-notices.md)，正式分发前仍需复核上游声明及实际使用范围。新增 [Windows 签名与 Mac 公证流程](release-signing.md)，仍需用正式身份在目标平台验证。Windows 已在当前用户下验证[录制期间拦截升级和卸载](release-signing.md#使用中的安装目录)，以及停止录制后的升级、卸载重装、回退与资料恢复。测试使用未签名内测包和合成资料。Windows Server 2025 托管虚拟机也已完成一次从 0.2.62 到 0.2.65 的实装、回退与再升级，旧版窗口使用临时软件 OpenGL。两个 Mac 架构都完成过开发版打包与合成试录，分别见[Apple 芯片测试](https://github.com/jihuisoftware/orange-streaming/actions/runs/51252609923/job/158315376484)和 [Intel 测试](https://github.com/jihuisoftware/orange-streaming/actions/runs/51259975048/job/158339493445)。[复验记录](progress.md)

## 还要交付什么

| 交付范围 | 要补的开发或集成 | 正式验收需要的证据 |
|---|---|---|
| Windows 个人首发，M0–M5 | 完成目标设备兼容性修复、签名发行和用户操作手册复核 | 干净环境安装、升级与恢复。摄像头和音频设备拔插、回声、权限、慢盘及满盘。用真实设备分别跑通普通直播与角色混播 |
| 平台与互动，M4、M9 | 确定两个获授权的首发平台，按授权能力补齐评论和状态适配。独立工作台和 Windows 房间可[同时读取 YouTube 和 Twitch 评论](studio-output.md#同时管理多个聊天室)并分别查询开播状态，仍需真实频道联调，尚未指定首发平台 | 两个不同平台同时试播 4 小时，核对观看端和单路恢复。至少一个平台完成真实留言、选答、审核、播报和回看 |
| 中文交互与角色，M2、M3、M8 | 确定发布所用模型、音色和硬件组合，按实测改进时延和接管 | 用真实语音输入和 2D、GLB、VRM 核验。预热后首音频 P95 ≤ 3 秒，打断后旧回答停止 P95 ≤ 250 ms，混播背景声连续 |
| 团队完整版，M6–M10 | 完成实际节点部署、调度与故障恢复联调，复核计量、配额和隔离 | 两团队、两房间、两台独立节点、四路输出连续 24 小时。故障期间健康路持续、无重复发送、账单不重复。节点确认失联后 90 秒内恢复或出现备用画面 |
| macOS 后续发行 | 验证旧 Windows 房间移交、共享团队界面和按键语音提问，完成原生应用签名与公证 | Mac 实机安装升级、权限拒绝与恢复、普通直播和角色混播、平台与长播。使用自定义素材和真实设备复核场景往返。固定测试场景与旧房间已完成[跨系统往返](https://github.com/jihuisoftware/orange-streaming/actions/runs/51259975048/job/158347075294) |

## 建议的放行顺序

优先验证 Windows 个人首发。尽早安排真机与账号，先短播确认两端可看可听，再执行 4 小时双平台试播。并行补齐团队与 Mac 的独立开发项，部署真实节点后再开始 24 小时耐久。Mac 的验收单独执行。

目前已完成的 [4 小时本机回环](endurance-windows.md) 可以复核节目时钟与解码连续性。它不能证明公网平台观看效果。同一台机器上的多个进程也不能证明物理节点隔离。以上各项的工作量差异很大，不能按版本数或自动测试数折算完成百分比。

[完整验收标准](roadmap.md#正式发布的验收标准) · [平台能力和待验项](../packaging/windows/platforms.md) · [跨系统迁移验证](scene-studio.md)
