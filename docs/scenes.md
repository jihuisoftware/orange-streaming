# 场景编辑与原生采集实施计划

本文描述场景与采集的开发目标。Windows 0.2.0 内测版已接入窗口及显示器画面、静态图文、测试信号与本地录像。0.2.1 增加摄像头和三路节目混音，实机验收仍在进行。0.2.2 接入本地视频、音乐和独立播放控制。0.2.3 增加 2D、GLB、VRM 透明角色图层，已用本地录像核对插播、打断和切场。多画幅真人交接、设备恢复与长播仍待实测。逐项实测结果见[开发进度](progress.md)。

## Use a deep media library on Windows

A [local media library](native-media.md#deep-local-folders-on-windows) can have long generated filenames even when the selected original has a short name. Verify the package on a second profile and check pictures, clips and subtitle cues. Scene data continues to use portable content references.

## Reuse a recording without its private mix

For a video insert, [export a silent MP4](recording-highlights.md#silent-copies) from the archive or a completed instant replay. Import it as a local video layer in a draft. Check both crops and the recording picture before taking the scene. A silent copy preserves visible content under omitted overlays.

## Reuse a frame from an archived recording

The development build can [save a full-size PNG](recording-stills.md) from the frame-by-frame viewer. Add it to a draft as a still image, check both orientations and verify any private areas before taking the scene live.

## Start without external files

A [live ticker](live-ticker.md) is an approved temporary graphic above the scene. Both orientations run one pass on the same programme samples. Clean recording excludes it. Scene files and card decks never acquire a viewer identity.

Prepare reusable scrolling announcements in a [card deck](card-decks.md). Each [scene playlist link](scene-cards.md) identifies the exact card including its direction. The independent rotation has priority over linked cards.

An independent announcement or deck can [read selected bodies aloud](card-narration.md) in sessions without a presenter. Its card and voice share a clock and withdrawal rules. Voice approval is local to that review.

The [poll collection](poll-collections.md) can link each option to a saved preview scene. An imported list verifies its scene references before use. A winning option still needs a manual preview and a separate take.

For a [winning announcement](poll-followups.md), the poll editor uses the same saved card fingerprints as scene playlists. Only the confirmed card goes to the ordinary overlay channel. The vote never changes the current scene.

[Keyword responses](keyword-replies.md) are scoped to one programme scene. Only fixed, reviewed text may occupy a free card slot. A scene take or playlist ends this authorization.

For a server with several addresses, the studio check and the live sender share [TCP fallback](dual-stack.md). Local recording and the other destinations keep their own clocks and queues during a reconnect.

To check only a destination before attaching a camera or starting a recording, [review the server handshake](route-check.md). The test does not start a programme or enable an output.

[Create a new example room](starter-rooms.md) for a Pet Street tour, a product demonstration or a two-layout transition rehearsal. Inspect the wide and tall compositions before creating a copy. Starting output and confirming any playlist remain separate actions.

## Review comments before selection

Use [comment holds](comment-hold.md) to rehearse the moderation path in a local recording. Releasing a row only makes it available for selection. Check a separate confirmation before a question, reply or presenter voice reaches the programme.

## Private presenter notes

[Link sections of a local script](prompter.md) to saved scenes for a human presenter. Save the script separately as an `.orange-prompt` file to restore the links in a matching room. The reader follows confirmed programme visits, including returns to the same shot. Changing the draft preview or preparing a take leaves the current section unchanged.

## 第一场演示直播

0.2.4 增加角色语音与素材独立调音。节目麦克风和角色语音可触发素材音量自动降低。系统声音单独控制，默认不采集。麦克风的自动压低触发逻辑目前仅用模拟输入验证。

主播在「产品演示」房间准备三个场景。开播前可以分别预览，开播后点击「切到直播」或按 F9 才替换观众正在看的画面。

| 场景 | 画面从底层到顶层 | 节目声音 |
|---|---|---|
| 真人开场 | 摄像头全屏、标题 | 麦克风 |
| 软件演示 | 指定应用窗口、右下角摄像头、字幕 | 麦克风、应用讲解所需的系统声音 |
| 虚拟讲解 | 演示画面、透明背景的 2D 或 3D 主播、字幕 | 角色语音，麦克风可单独开启 |

只使用前两个场景时，无需配置角色、音色或 AI 模型。选用虚拟形象时，沿用现有的角色库、排练、人设、语音和打断功能。

## 0.2.174 Play a backup recording

The [backup recording](backup-voice.md) uses the current presenter audio channel. The operator approves it for one use in the running session. The scene package and saved plan contain no reference to the recording.

## 0.2.173 Restyle captions during a show

[Live presenter captions](live-captions.md) reuse the rehearsal renderer and the current speech cursor. Both layouts change together without restarting a voice clip or changing the scene. The original scene package and saved presenter plan remain unchanged.

## Replace a product image in several scenes

Open [批量换图…](image-replacement.md), choose the affected layers and slideshow pages, and compare landscape and portrait layouts. Confirm the draft once, check the moving preview and take the revised scene when ready.

## 0.2.172 Arrange several layers in one edit

[Multi-layer arrangement](layer-arrangement.md) uses the current canvas and the selected start or keyframe. A temporary selection can span text, images, avatars, video and capture layers. Applying saves ordinary bounds and leaves layer order, masks, audio, timing and the other layout intact. A separate take is required to put the edit on air.

## Compare speech and clip levels

Use [three independent loudness readings](mix-loudness.md) to rehearse different stream and recording sends. Check short-term levels across a scene change and review the cumulative estimates in session history.

## Diagnose a black or still picture

Check [source content](native-capture.md#check-an-input-under-the-overlays) before a take. Compare new frame counts with changes in the underlying picture. Hold a black test window under a visible overlay, restore its colour and check the longest near-black interval in session history.

Enable [picture alerts](picture-watch.md) on a single output while publishing landscape and portrait. If an overlay masks a black source, compare the full programme with the clean recording. Acknowledge one alert, take a moving scene and inspect the recovery times in session history.

## Keep the healthy picture on air

Check [independent encoder recovery](recording-encoder-recovery.md) with a public overlay, a clean file and two RTMP receivers. Interrupt the recording and each publishing orientation in turn. Confirm the unaffected output stays continuous and every new recording part starts at a keyframe.

## Measure parallel outputs

Publish both orientations and record a clean copy. Check [frame timing](parallel-encoding.md), then inspect the recordings and receiver timestamps. Confirm that the clean copy never carries the public overlay.

When checking both canvases on Intel Macs, note the selected VideoToolbox input format. Compare the [per-encoder timing](parallel-encoding.md#native-frame-preparation), recording part count and destination skip counters when turning outputs on and off. Repeat under storage pressure and verify the recovered recording separately.

## 0.2.178 Watch a connected platform

[Per-target platform checks](platform-watch.md) run through the existing read-only comment connection. They work without a presenter and cannot change scenes, mixer settings, media connections or saved viewing checks.

## 0.2.177 Control speech dynamics

[Microphone and presenter compressors](speech-compression.md) run per output mix after input processing and before the faders, ducking and output limiter. The controls leave the scene format, device selection and speech recognition input unchanged.

## 0.2.176 Keep recording in another directory

An operator can [change the recording directory](recording-relocation.md) without a scene change. The first accepted keyframe starts the new file. Earlier audio packets still finish the previous file. The view and audio routing remain fixed.

## 0.2.183 Scale one scene from a corner

[Corner zooms](corner-zooms.md) bring the complete next picture in from either lower corner or shrink the current picture back toward that anchor. Rehearse both orientations before applying the effect. The built-in five-step tour creates a draft and uses playlist format 7.

## 0.2.175 Slide one scene over another

[Cover and reveal transitions](slide-transitions.md) move the top scene while the lower scene stays in place. A soft shadow falls only on the lower layer. Both scenes keep rendering throughout the transition. Version 5 playlists carry these effects between editors.

## Return to a recently used layout

[Recent scenes](scene-recall.md) lists distinct completed visits in reverse departure order. Selecting one prepares the matching local layout for preview. It preserves the current programme, active schedules and the normal take confirmation path.

## 0.2.171 Browse both layouts before a take

Open the [scene overview](scene-overview.md) to search saved layouts by name, ID or input kind. Thumbnail generation uses the static layout rules from transition rehearsal. A capture source remains a placeholder until the operator selects the scene for ordinary preview. The file format stays unchanged.

## 0.2.170 Keep a segment during rolling recording

The [retention controls](rolling-retention.md) in the Windows studio and room console let an operator preserve an original file without changing the current programme, scene, stream or audio mix. An explicit keep request is independent of a bookmark or manual split.

## 0.2.169 Recording boundaries during a show

[Split a recording](manual-recording-split.md) without making a scene change. The next keyframe of the recording canvas starts the new file. The current preview, programme, recording mix, clean view and publishing connections stay in place.

## 0.2.168 Custom color transitions

[Choose a palette](transition-rehearsal.md#try-the-color-transitions) for a fade, diagonal band or diamond and check it on both canvases. The live worker and the static rehearsal share the painter. Per-step colors travel with format 4 playlists. Loading the [five-step sample](../assets/templates/ColorTour.orange-playlist) requires the two original scenes. The built-in demo can also use two local scenes.

## Team maintenance planning

Use the [node impact report](node-maintenance.md) before draining a team node. Checks use the frozen primary and its actual process requirements. An unbound node that can only take the silent backup is excluded from planned primary moves. The report leaves the recovery path and live leases unchanged.

## 0.2.167 Team output retry

[Retry one team destination](team-retry.md) from a scene without a host or while a standby scene is on air. Only the selected output timer changes. Restoring the main scene and acknowledging a delivery alert remain separate decisions.

## 0.2.166 Show incident timeline

Open a [show review](alert-review.md) from a protected-source alert or its schedule. The timeline puts the source loss alongside node handovers and delivery problems. The operator can review a different room while keeping the current room and preview selected.

## 0.2.165 Team alert history

The [team alert inbox](team-alerts.md) monitors schedules independently of the preview window. It reports unavailable protected sources and distinguishes a recovered source from a replaced generation or an ended show. Acknowledgement never clears standby or resumes a programme.

## 0.2.164 Team scene monitoring

The [team desk](team-multiview.md) shows multiple active schedules without switching room drafts. Each preview belongs to a schedule, generation and canvas. During a standby change the service withholds old pictures until the node reports the new scene boundary. Recovery uses the existing scene and media gain review.

## 0.2.163 Local multiview in Windows rooms

The [opt-in overview](room-multiview.md) shows recent landscape and portrait programme pictures. Each room keeps its own session identity, scene version and standby revision. A hidden scene change invalidates an outstanding restore confirmation. External RTMP relays report status without decoding the upstream video.

## Schedule overlapping platform broadcasts

Use [independent publishing windows](publishing-windows.md) to let two platforms join and leave the same programme at different times. Confirm their target numbers and verify the local recording spans both windows.

## Change the active destinations at a fixed time

In a deferred session, [schedule a route change](timed-publishing.md) while the recorder continues. Check the permit against the original programme. If a scheduled scene change invalidates it, review the new picture before confirming another start.

## Hold a scene for a presenter

A playlist entry can use an [operator hold](operator-holds.md) instead of a duration or layer clock. Once the entry has aired, the worker prepares one successor and waits without a deadline. A release names the active run and revision. The worker checks readiness, pause state and standby generation again. The session records the release separately from an early take. A saved playlist includes the hold and omits release authority.

## Adjust the current visit

[Extend or shorten a live fixed hold](live-hold-timing.md) while the successor loads or waits. Check the same transition frame on both canvases and the recording, including after a desk handoff. The next round uses the original duration.

## Start a whole playlist at a fixed time

Prepare a holding scene and [schedule the first playlist entry](timed-playlist.md). After the first cut, verify the remaining transitions and repeat timing against the programme clock.

## Start a transition at a fixed time

Use [指定时刻](clock-takes.md) for an announced start time. Verify the displayed date and UTC offset, then approve the prepared copy. The worker records the clock decision and the programme sample for both orientations.

## Scheduled mixer recall

A [one-shot scene schedule](automatic-mix.md) can reference a reviewed session mix. The worker checks for changes while waiting, including during a pause, and again after the incoming sources pass their final checks. A stale mix cancels the take. The session journal identifies the selected slot and the outcome.

## Scene and mix timing

A [linked take](scene-mix-take.md) applies the reviewed session mix at the first frame of a preloaded scene. On a dissolve, the scene version changes after the transition. The mix starts at entry. Neither mix slots nor their selection travel with the scene file.

## 0.2.162 Preload and schedule a room scene

The [Windows room switcher](room-switching.md) uses the same preview checks as the independent studio. An operator can inspect a transition locally, preload the next scene, take it manually or confirm a trigger on the programme clock. The worker checks both the approved content and the device bindings. The active room list reports recent plans without exposing raw event details.

## 0.2.161 Windows room playlists

The [room desk](room-playlists.md) and independent studio share the scene playlist editor, portable settings and worker clock. Each local Windows room stores its own order, timing and scene references. The desk checks saved scene and card references during review. A confirmed run can continue through a desk restart, including its approved linked cards, narration and final stop. A new run requires fresh approval.

## 0.2.160 Prepared cards in Windows rooms

[Windows scene rooms](room-graphics.md#rotate-prepared-cards) can rotate up to 12 manually prepared cards with a configurable gap and repeat count. The programme clock drives both layouts. Pause holds the current graphic at full opacity or keeps a gap empty. Changes to a local draft apply on the next confirmation. The independent studio continues to support [scene-linked cards](scene-cards.md).

## 0.2.159 Cards and polls in Windows rooms

A local [scene room](room-graphics.md) can display approved text and run a poll with or without a presenter. The same programme clock drives both layouts. Linking a choice to a saved scene enables an operator preview after voting closes. The programme stays on the current scene until a separate take or a scheduled transition.

## Moderate a single account

Use [local viewer mutes](viewer-mutes.md) on a queued question or a current selection. Check that the pinned comment disappears and an unrelated destination can still supply the next question.

## Recording-only comment rehearsal

A local scene worker with no reserved outputs can issue a rehearsal reference while recording. Target zero identifies a simulated question scoped to the current recorder run and writing epoch. Real chat targets retain their destination and connection identities. The reference is runtime state and never enters the scene document. See [comment rehearsal](comment-rehearsal.md).

## 0.2.158 Room comments

The [Windows room desk](room-comments.md) can collect and sort comments without a presenter. The operator can request a manual or model-assisted reply when a presenter is available. The desk blocks approval if the selected comment is withdrawn or its connection changes.

## 0.2.157 Voice controls in Windows rooms

The [room desk](voice-input.md#windows-rooms) supports questions while a presenter is visible in the current scene or occupies the entire picture. A pending cut, renderer loss, emergency cover or human takeover cancels a live gesture. Programme monitoring pauses during the hold and returns at the prior gain. The two input mute locks remain in force.

## 0.2.156 Voice questions during a scene

The [independent studio](voice-input.md) waits for a matching mixed block with both live inputs locked before capturing a question. The presenter must also finish stopping if the gesture interrupted speech. A scene change, emergency cover, handoff or expired permission cancels the gesture. After the question, the operator releases each input separately.

## Timed microphone release

For a [timed release](timed-microphone.md), the microphone lock is removed only on the reviewed mix, standby revision and capture connection. Each block is checked against a 48 kHz sample limit and a monotonic deadline. The worker disables microphone sends before routing the first disallowed block. This is runtime state and does not travel with a scene or a room.

## 0.2.155 Live input mutes

[Lock the programme microphone or system audio](input-mutes.md) without covering the picture or interrupting the media bed. Locks are applied over the current faders and sends. The audio router drops pre-release samples on all buses. Standby can add a lock but cannot release one.

## 0.2.154 Returning from standby

[Choose the first frame’s media level](team-media-fades.md#standby-and-transfer) before confirming a return. The programme clock starts the fade from silence or keeps the media muted. The operator can also keep the held gain. Picture and sound share a receipt. The team audit records the target and duration for a muted return or a fade.

## 0.2.153 Team media fades

[Adjust live media from the team console](team-media-fades.md) even in a scene without a presenter. The node reports the first programme block of the fade and the current gain. An emergency switch holds the interrupted level on the same node. A replacement starts a new mix from the booked settings.

## 0.2.152 Playlist audio

[Schedule media levels](playlist-audio.md) per playlist entry. The incoming scene starts the fade after source readiness checks, including at the start of a transition. The worker records the planned targets, the lanes it actually changed and the item and round in the session log. The room stores only the declarative settings.

## 0.2.151 Live media fades

[Fade the scene media](live-media-fades.md) on any combination of stream, recording and monitor. The worker applies a sample-based gain after media delay and scene transitions, before the mixer adds the microphone, system and presenter. The control lasts for one local scene session.

## 0.2.150 Layer reuse

[Select layers](layer-reuse.md) from any scene in this room. The proposed stack uses new layer IDs in the destination and preserves source-relative crops, motion and effects. Missing inherited masks travel with the selection. Review any extended coverage of slides or existing peers. Local capture bindings remain optional and transient.

## 0.2.149 Source cropping

[Frame an input](source-cropping.md) on the composited draft. The editor maps the selection through fitted image bounds, the previous crop, rotation and flips. Only the selected canvas's source crop changes after confirmation. Layout bounds, motion keys and masks remain in their original coordinate spaces.

## 0.2.148 Canvas editing

[Resize and align](canvas-editing.md) a selected layer on either draft canvas. The draft compositor previews provisional geometry. Release commits one edit and Escape discards it. Reference lines, handles and coordinates use an editor overlay. The scene stores only the ordinary bounds of the selected layout or keyframe.

## 0.2.147 Programme versions

[Reuse spoken content](programme-versions.md) from the session archive. Scene layout, presenter selection and output settings stay with the destination. A visual-only scene remains usable without a speech programme.

## 0.2.146 Scripted gestures

[Gesture marks](scripted-gestures.md) belong to a spoken segment or the room opening. They travel with the presenter rundown. A scene-only transfer carries the scene geometry and asset references. The worker applies the timed pose to the full-screen character or the active transparent presenter on both canvases.

## 0.2.145 Presenter gestures

[Trigger a gesture](presenter-gestures.md) on the current transparent presenter. The renderer advertises the greeting length and blink support for the loaded asset. Both canvases receive one pose request. The live command never changes the portable scene or published character.

## 0.2.144 Targeted answer withdrawal

[Withdraw a team answer](team-withdrawals.md) without replacing the scene. A matching turn releases the presenter bus and clears its caption. File playback, capture and publication keep running. The stop receipt uses the same 48 kHz clock as the rest of this generation.

## 0.2.143 Team answer history

[Answer receipts](team-answer-history.md) use the current generation’s 48 kHz clock. After a transfer, review each generation separately. A scene or room export never includes this history.

## 0.2.142 Team replies

A compatible live presenter can speak an [operator-written answer](team-replies.md) after explicit team approval. The current show generation and primary scene revision bind the draft. Scene files and scene transfers contain no questions or proposed answers.

## 0.2.141 Comment shortlists

[Shortlist a question](comment-shortlists.md) before selecting it for an approved reply or editing a viewer card. Ordering is independent of the scene and has no media or model side effects. A scene transfer never includes pending audience messages.

## 0.2.140 Live media cues

[Prepare a jump during a show](live-media-cues.md) and review the layer and original time before playing or holding it. The worker stages one decoder independently of draft navigation and scene preloading. Applied jumps preserve per-file gain, repeat and routing and update media-end automation. The cross-platform scene file is unchanged.

## Move and fade together

Use [a single layout review](live-placement.md#move-and-fade-on-the-same-frame) for live position and opacity targets. Check both canvases, the clean recording and the presenter's credit before and after a reversal. Moving or fading a layer leaves the capture and audio routes running.

[Layout memories](layout-memories.md) store up to four complete sets of targets per active scene visit. The worker keeps them across desktop handoffs. A confirmed recall schedules only the changed views on the programme clock. A new visit starts empty.

## Live placement on both canvases

[Move and resize on-air layers](live-placement.md) without reloading the active scene. Each scene visit keeps its own targets, previous targets and revision. The compositor remaps source masks when bounds change. Restoring a layout samples the original keyframes on the running clock. The scene file and bound device are unchanged.

## 0.2.139 Live layer controls

[Adjust live layers together](live-layers.md) without changing the shared scene format. Each picture keeps its own target on each active canvas. A group starts on one programme sample and respects masks, motion, media fades and clean recording exclusions. Reopening the live desk preserves changes until the next visit.

## 0.2.138 Live output monitoring

[Compare the two live pictures](output-monitoring.md) when a publishing canvas is also writing a clean recording. Both thumbnails share a programme sample. A clocked listener follows one picture and its selected audio mix. The comparison is local and independent of scene preparation and stored footage.

## 0.2.137 Clean recording view

A layer can be [excluded from a clean recording](clean-recording.md) on either canvas. The renderer rebuilds only the affected spans of the sampled scene. It applies the transition to both pictures at the same step. Live cards and presenter speech captions are added to the programme picture. Required attribution and standby take precedence over both views.

## 0.2.136 Slideshow end conditions

A [finite slideshow can trigger a scene change](slideshow-automation.md) or determine the end of a playlist item. A linked transport operation follows the active visit and the approved action. Its history record contains the layer, time and linkage. Automatic shutdown remains a separate per-run choice.

## 0.2.135 Image slideshows

[Slideshow layers](slideshows.md) switch between preloaded originals on the scene clock. Both canvases share page selection and have separate bounds, crop, effects and motion. A mask on the slideshow covers every page. Masks from another image layer apply to matching originals. A full scene package includes all pages. A layout exposes image slots and timing without source identities.

## 0.2.134 Presenter caption layouts

[Speech captions and product titles](presenter-captions.md) use separate settings for each canvas. The programme freezes them with the rundown. The renderer reserves the full motion of a live card while it is on screen. Caption paging follows rendered speech across scene changes and stops during human takeover. Video subtitle files keep their own media clocks.

## 0.2.133 Live text controls

[Edit an unlocked title on air](live-text.md) without taking the scene again. Both layouts update together. Keyframes follow the original take and a replaced or replayed announcement starts a fresh pass. Saved scenes and preloads keep their authored wording.

## 0.2.132 Scrolling text

A text layer can [scroll an announcement](scrolling-text.md) over any source. Rehearse the first pass on the draft timeline. A take starts scrolling on the incoming scene's first frame, including a dissolve. A layout carries the style and gives the recipient a blank text slot.

## 0.2.131 Reviewed catalogue updates

The presenter notebook supports [exporting a revision table and reviewing changes](catalogue-updates.md). Operators can update selected facts and exact script copies together. Only approved cards are available as references at launch. Scene cards, graphics, opening lines and historical sessions retain their original content.

## Guided presenter answers

[Ask about chosen materials](guided-answers.md) with a local presenter. Review is tied to the same live scene visit, renderer, standby generation, presenter handoff and exact ordered source selection. A new scene visit or a different notebook cannot silently replace those materials. This workflow does not change scene serialization.

## 0.2.130 Per-comment answer sources

The independent studio can [choose approved facts for one question](answer-sources.md) while a presenter is visible. A scene cut, renderer change, handoff or source withdrawal invalidates an open picker. The operator reviews the original question and the selected facts before authorizing public speech.

## 0.2.129 Instant replay

[Save the recent programme](instant-replay.md) during recording. Replays preserve the recording canvas, original encoded pictures and recording audio across ordinary scene changes and file splits. Saved MP4s appear in the local session archive independently of rolling files. The feature starts off on every new recording run.

[Delayed saves](replay-postroll.md) keep the selected lead-in and wait for further recording packets. No scene take is required. A pause, discontinuity or source loss discards an unfinished request.

[Live review](instant-replay.md#review-a-saved-replay-during-the-show) reads a finished replay from the current recording run. Its muted timeline and waveform are independent of scene playback, audio monitoring and the replay buffer. Check screen sharing before viewing a private recording.

## 0.2.128 Live recording bookmarks

The [bookmark control](recording-bookmarks.md) is available while a local recording has a recent video picture. It uses the recording segment clock across ordinary cuts, source changes and separately restarted runs. Marking a moment leaves the scene, audio, encoder and retention settings unchanged.

## 0.2.127 Recording highlights

After a session, [select an excerpt in recording review](recording-highlights.md) and save a separate MP4 for playback or reuse as a media layer. It retains the recorded canvas and audio mix. The editor, live room, original file and retention rules stay unchanged.

## 0.2.126 Speech ducking

The rehearsal desk, independent scene output and Windows room mixer share [trigger selection and gain controls](speech-ducking.md). Detection follows the 48 kHz timeline on each output. The original media-only reduction is the default when enabled. Settings are local to the mixer and stay out of portable scene packages.

## 0.2.125 Team scene transfers

The team library supports [pausing and resuming a scene package](team-transfers.md). Publishing remains atomic. A download must match the selected size and SHA-256 before the desktop saves it. The scene format and database schema stay unchanged.

## 0.2.124 Asset-free layouts

[Layout files](asset-free-layouts.md) keep styles and numbered replacement slots. Selected pages become new ordinary scenes in one operation. Local media starts muted and capture layers require a fresh binding. The existing scene and room packages still carry original assets.

## 0.2.123 Source masks

[Rectangular exclusions](source-masks.md) use original source coordinates. The compositor maps them through the crop and orientation on each canvas and replaces matching pixels before colour effects. Masks on repeated views of one source combine within the scene. The underlying asset and device permissions are unchanged.

## 0.2.122 On-air timer controls

[Timer edits](live-timers.md) belong to one visit of one scene. The worker keeps subsecond progress and validates the session, scene version, standby gate, timer revision and automation link. Changes affect both canvases, remain separate from the draft and are logged without any message text.

## 0.2.121 Scene timers

[Timers](scene-timers.md) support count-up and countdown, an optional progress bar, warning colour and a final message. Time begins on the first accepted frame. The desktop can rehearse the final seconds and the local worker can use the approved layer as a switch condition.

## 0.2.120 Scene motion

[Layer motion](layer-motion.md) uses a separate timeline on each canvas. Keyframes travel with the scene and never carry native device bindings. Motion starts on the first programme frame after activation. Draft timing controls do not alter the live scene, media transport or mixing.

## 0.2.119 Media fades

[Layer fades](media-fades.md) have separate controls for sample gain and picture opacity. Both follow the excerpt clock. A paused preview shows the selected opacity, subtitles fade with the video, and a transition can continue a shared decoder with different settings on each side.

## 0.2.118 Recording timing checks

[Packet timing inspection](recording-timing.md) works offline in both studio and room history. The same read-only scanner checks a selected file or a series of original segments. Each segment keeps its own timeline. Indexed MP4 files support muted frame review at the first irregular packet or near the end.

## 0.2.117 Recording audio boundaries

[Audio completion](recording-boundaries.md) follows the accepted video blocks and the separate recording mix. This applies to normal local shutdown, recording pause and independent recording stop. A resumed recording still starts at a fresh keyframe.

## 0.2.116 Playlist ending

By default the last scene remains live. [Opt in for one finite run](playlist-end.md) to finish the whole show when the last timed hold or selected media finishes. A stop can be disarmed while the programme is running.

## 0.2.115 Preview navigation

[Seek to a preview position](media-seek.md) by dragging the layer timeline, entering the original file time or selecting a subtitle. The selected draft layer pauses. The saved playback range, live automation and recording remain unchanged.

## 0.2.114 Playback ranges

Use the original timecodes to [select a video or audio excerpt](media-trim.md). Its clock drives progress and automatic changes. Subtitles stay on source time. A change to either boundary starts a new decoder for that layer. The editor can [rehearse a temporary loop](media-trim.md#loop-before-applying) without writing a new scene revision or changing an active programme.

## 0.2.113 Media subtitles

Each MP4 layer can carry an [SRT track](media-subtitles.md). The layout follows the displayed video rectangle in each canvas. Pausing freezes the active cue, a loop returns to the start and the final cue clears even when the last picture stays visible. A missing or invalid asset blocks the next take.

## 0.2.107 Scene narration

A [spoken card](scene-narration.md) uses the existing presenter mix and the 48 kHz programme clock. The worker prepares the selected text before loading the first scene. The display can extend past the original hold so a sentence can finish. Saved rooms, decks and playlists carry no speech permission.

## 0.2.105 Audience polls

[A poll](audience-polls.md) can link each option to a saved scene in the current session. The operator must request the winning preview, then use the normal take controls. A tie, no votes, a pending edit or a changed scene prevents the shortcut. Scene files and room packages contain no poll state.

## 0.2.104 Scene cards

A [linked playlist](scene-cards.md) stores a card fingerprint and delay per item in version 2. It resolves against the saved deck. The delay starts on the programme clock when the transition completes. Room files containing links require a matching deck in `ORROOM03`. Plain playlists retain version 1.

## 0.2.103 Prepared card decks

A saved [card deck](card-decks.md) lives in `card-deck.json`, independently of the scene playlist. An explicit handoff including the deck uses `ORROOM03`, with or without a scene playlist. Without a deck, the existing `ORROOM01` and `ORROOM02` formats remain unchanged. The portable data carries no chat references or active output state.

## Answer a viewer without a presenter

[Prepare a visual reply](live-cards.md#reply-on-screen-without-speech) for one selected comment. Check that only the reviewed answer appears on the two programme canvases and ordinary recording. Withdraw the source message and verify that the reply disappears while the programme keeps running.

## 0.2.102 Live cards

[Live cards](live-cards.md) are applied after the two scenes are composited and before speech captions and actor credits. The worker uses one frame decision for both canvases. No temporary card text or chat identity is stored in a scene or room package.

## 0.2.101 Transition rehearsal

[Rehearse a take](transition-rehearsal.md) using the same pixel operations and sample clock as the media worker. The new directions, pushes, split reveals, irises and white fade use the existing transition shape. The media worker retains its separate linear audio mix.

## 0.2.5 转场规则

直接切换保留原行为。交叉淡化、淡出到黑场、向左或向右擦除均使用节目采样位置计时，120–2000 ms，步长 40 ms。两边场景在转场期间继续更新画面。淡出到黑场会把最低亮度对齐到一个完整视频帧。字幕与模型署名按最终画幅绘制。

独立工作台可以在切场前手动[预载下一场景](studio-output.md#预载下一场景)。媒体进程只保留一份待切素材。预载期间不订阅新的摄像头、显示器或窗口，不推进待切媒体时钟，也不让新角色发声。切场请求重新核对场次、原场景版本、备用状态版本、预载编号和完整场景，包括本机采集绑定。已取消或超时的加载结果不能替换后续预载。手动切入时才接入采集，检查新鲜的角色帧，再交给原切场流程。

从 0.2.96 起，独立工作台可在预载后[安排一次自动切场](studio-output.md#安排下一次自动切场)。确认时立即接入和复检采集设备，保持待切媒体的首帧。延后切入按 48 kHz 节目时钟计时。按片尾切入会核对当前媒体图层、播放版本、最后一个音频块的实际长度和素材音轨延迟。执行时重新检查待切输入和角色画面，未就绪时保留原场景。正在播出的两种画幅和混音共用同一触发帧。已确认的安排可在后台执行，进入备用后自动取消。使用先录后推时，安排、取消或更换切场后需要重新确认启用线路。

0.2.97 新增[场景轮播](studio-output.md#场景轮播)。媒体进程按确认时的列表顺序准备下一项，切入后按节目时钟计时。任务被取消、更换或进入备用后，较早的加载结果不能进入新一轮。片尾切换到相同素材时，若上一份非循环媒体已输出最后一块采样，新一项从开头读取。仍在播放的共用素材按原转场规则续播。

转场从目标场景准备完毕后的节目帧开始。横竖屏共用同一个起点。素材声音逐采样交叉淡化，正在播放且循环设置相同的共用文件延续解码进度，麦克风、系统声和主持人语音只混入一次。切出角色时取消正在进行的手动播报。新出场角色在转场完成后开始讲解。两个场景都使用同一个主持人时可以连续讲解。

开始转场后中控显示目标场景和进度。完成前拒绝另一场切换和单项素材控制。重复提交同一场景版本、内容与转场参数只生效一次。场次记录中的切换时刻为转场完成的节目时间。若需立即移除原来源，应在切换前选用直接切换。

## 0.2.6 主持交接规则

在本机角色节目中点击「真人接管」或按 F7，后台取消当前问答、待审回答和临时插播，保留已送入编码器的节目单进度。角色仍在画面里待机。想让角色离开画面时，可切到不带角色的场景。角色渲染器重启、切场和重开中控均不会自动交还主持权。

交接请求与播报指令绑定本场编号。每次交接都更新版本，旧版本的操作会被拒绝。媒体进程向全部画幅提交对应的首个节目块后才确认交接。普通交还时只有交接前正在播放的节目单会自动续播，原先的暂停和等待恢复状态继续保留。接管不打开设备、不更改混音或推流设置。

[Return to a selected segment](host-return.md) prepares a frozen rundown entry during takeover. Explicit confirmation starts a new visit with the selected audio, caption and gesture timeline. Preparation alone leaves the current segment parked.

## 0.2.7 音轨同步与处理

四路声音独立设置 0–1000 ms 延迟，仅支持推迟声音。麦克风与系统回环使用固定容量的采样缓冲，按各自队列深度缓慢调整读取速度。重新开启一列发送时，按插值前的输入位置屏蔽此前采集的声音。[音频时钟和复验](sound-desk.md#音频输入时钟)暂停、重播和素材静音只清除本素材待播的声音。直接切场释放原场景的声音，渐变转场中共用的在播文件延续同一个解码器和延迟缓冲。调整延迟时清除旧缓冲，避免重复播放。

角色语音从下一轮或下一段起按新延迟排播。口型与字幕使用画面时间，节目单游标按实际送出的采样数前进。打断、接管与切出形象仍可取消尚未播出的手动语音。素材叠加与转场保留 32 位中间采样，输出限幅在最终缩至 16 位前执行。麦克风降噪仅作用于所选节目麦克风，不影响按键语音识别。

## 0.2.8 声音去向

节目混音将素材与测试音、角色语音、节目麦克风、系统声音分别送往推流、录像与本机监听。三个输出各有自己的讲话压低、限幅和设备延迟状态，共用节目时钟，每个物理来源每帧只读一次。来源静音、增益与全场静音仍对三个输出一起生效。每个媒体图层还能进一步限制去向，场景包保存图层选项。本场混音选项与本机设备绑定不会随场景包移交。

横竖屏推流共用同一条 AAC。推流与录像的音频相同时默认共用编码结果。录制中出现差异时，以近期录像混音初始化独立 AAC 编码器，按现有节目时间对齐。录像音频编码失败时停止该次录制，禁止改录推流音轨。仅录制直接使用录像列。监听走本机鉴权的 PCM 连接，监听音量调节只影响本机播放。对每一列，重复图层引用同一个文件时只混入一次声音。

## 0.2.9 本机检查与故障恢复

桌面端将候选配置通过标准输入交给独立的检查进程。它核对端口、绑定、素材、音色、录像目录与输出参数，在内存中试编码，不启动采集流或连接发布服务器。检查报告不含房间正文、设备标识、文件路径、服务器地址与推流码。正式启动时重新检查被冻结的本场配置。

相机只在之前实际收到过画面后才尝试恢复，仍要求原设备组与视频流标识匹配。音频只在曾成功启动后按同一端点标识重试。等待间隔为 1、2、4、8 秒，之后最长 8 秒。丢失期间清空旧帧或待播声音。原设备返回后可能自动恢复采集，关闭对应来源或停止采集会取消重试。窗口和显示器标识可能被复用，丢失后需手动重选。

每个推流目标独立观察发送进度。重连时按同一节目源相邻成功写出的视频帧序号计算漏发，主动停推时重置比较起点。队列溢出按消息包计数，和视频帧缺口分开显示。码率使用本机写出的音视频载荷字节数计算。远端实际收流和观看状态另行验证。

## 0.2.10 视频输出与节目时钟

本机房间独立保存分辨率、帧率、目标码率及可选的 Windows 软件或硬件编码器标识。场景布局仍以千分比保存，移交时不携带本机编码器标识。每次启动冻结一份输出配置，横竖屏共用采样位置，同画幅的常规输出共用编码。若选择净版录像并推送同一画幅，则为录像另行编码。场景合成、文字、角色渲染和模型署名使用实际画布尺寸。

Windows 使用硬件编码时，每个画幅最多交给编码线程一帧，两个画幅共用 55 ms 的返回等待时间。发生超时，节目继续前进，不再给该线程积压工作。迟到的结果会被丢弃。编码器报错后由同一线程重新打开原设备，退避从 250 ms 起，最长 4 秒。中断画幅同时跳过音频和视频，恢复前要求当前节目时间的关键帧，重新发送视频配置。中断画幅的录像收尾，恢复后从新分段开始。按画幅记录中断与恢复，播出目标的漏帧统计在同一连接恢复发送时计入跳过的帧。备用、交接和切场的完成回执等到所有画幅都有输出。预览和本机监听在编码前采样，不能证明接收端看到画面。

25 fps 每帧前进 1,920 个采样，30 fps 前进 1,600 个采样。素材解码、角色语音、插播、节目单与混音使用相同的采样步长。AAC 每 1,024 个采样提交一次，独立录像音频在共同采样边界初始化。监听重新拼接为 1,920 个采样一块，沿用原版传输协议和 320×180 或 180×320 的缩略图。转场在不早于指定时长的首个画面完成，黑场中点按实际帧率对齐。

## Scheduled recording

A [recording window](recording-windows.md) is a local session command. Opening a different scene never extends the approved end. A missed start is discarded. Once a run starts, its own deadline also applies while waiting for the next keyframe.

The [start countdown](recording-start.md) belongs to the running worker and the previous recording run. It never stores a recording directory in a portable scene. Verify the active canvas and recording mix at the first keyframe.

## 0.2.18 录像空间与故障隔离

- 每次新录制选择预留容量，32 MiB 至 1 TiB。旧配置默认 32 MiB，不改变容器或保留规则。开播检查试写目录。写入时每过约一秒节目时间、墙钟一秒或写入约 4 MiB，在下一次处理媒体时重新检查容量。超过默认预留值且容量不可读取时拒绝继续录制。阈值不锁定空间，外部写入可能抢先占用剩余容量。
- 独立写入队列最多 192 个包、16 MiB。包数或字节任一达到 75%，或单次处理超过 750 ms 时，中控显示积压提示。非滚动录制满约 3 秒后，按已写字节与节目时长估算剩余时间，扣除预留容量和待写数据。该估计不保证能录制到指定时刻。
- 写入停顿导致队列满时关闭入队，已有包尝试收尾。发生写入错误后尝试把文件截回上一次完整写入的位置，保留未完成标记。因预留容量停止时先标记故障，再收尾，避免在故障收尾时清理已保留的完整分段。
- 失败写入器尚未结束时可指定另一目录开始新录制。只允许一个仍在收尾的旧写入器。全部结束时等待两个写入线程。完全无响应的存储可能延长结束等待时间。旧录制与新录制之间存在缺口，无法补录。
- 录制编号按本场递增。新中控针对已有录制发出的暂停、恢复、停录与重录命令携带编号。过期命令被拒绝，旧协议仍能工作。场次记录与诊断 JSONL 的 `recording_run` 保存容器、画幅、预留与最近可用容量、写入耗时、峰值、故障类型和是否收到线程收尾记录。故障类型使用固定枚举，导出不含目录、文件名和原始磁盘错误。应结合分段完成标记确认实际文件状态。

## 0.2.17 长录像与发送质量

- 快检保留前 120 秒的行为。完整文件模式按视频显示时间戳逐帧读取，匹配音频 1 kHz 脉冲，最多处理单个文件的前 24 小时。两种模式都只保留事件与汇总，不在内存中保留全片解码结果。图表超过 600 个配对点时显示各分钟的范围和中位数，可选中某分钟复核原始事件。空分钟保留位置，不能当作零偏差。
- 发送数据按本场单调时钟和目的地分组，每个有上报的分钟保留一行。平均码率、平均与最低帧率以有效上报样本为准。字节和漏帧增量归入首次观测到变化的分钟。排队峰值统计本次上报间隔内的最大待发包数。主动停用不会计作已恢复，初次连接失败与已有发送中断分开显示。
- 工作台展示最近 1440 个有数据的分钟及最近 200 次故障。诊断 JSONL v2 增加 `output_minute` 和 `output_interruption` 两类记录，按原有目标代号关联，包含全部已保存时段。缺失上报、未确认恢复、手动停用和节目停止都不能作为健康证明。见[本机复验](endurance.md)。

## 0.2.16 采集画面延迟与同步检测

每个摄像头、窗口、显示器图层可以单独设置 0–1000 ms 画面延迟，零值省略，旧场景默认不延迟。延迟设置与场景一起保存，非零延迟的场景包需要 0.2.16 或更新版本。横竖屏共用同一张延迟画面。工作台预览按 25 fps 取整，节目按实际帧率取最近整帧，刚好半帧时向上取整。

- 先判断当次的采集健康状态，再从历史帧里取画面。有保护要求的来源丢失时立即按备用规则处理。其他丢失来源立即显示占位，延迟队列不得掩盖故障。备用期间清空队列，恢复首帧来自当前采集。重选来源、改变延迟、尺寸变化、采集实例更换和重新切入场景都会重新缓冲。转场时新旧场景分别管理历史。
- 首次缓冲时保留最早的可用画面。每个场景的延迟历史上限 256 MiB，由启用延迟的采集图层均分，每个图层最多 32 个采样位置。连续相同图像复用内存。容量不足时提前淘汰最旧的画面，在中控提示实际缓冲值。该上限只针对历史图像，预览、播出、过渡中的两个场景各有缓冲，其他显存和编码开销另计。
- 「节目混音」中测试信号可分别调整测试画面和素材测试音的延迟。检测不自动更改主播的设备或混音设置。Windows 原生解码器读取本地 MP4 视频显示时间戳与音频采样位置，公共检测器核对全屏八色色条与底部闪白，按 4 ms 窗口识别 1 kHz 短提示音。
- 检测最多覆盖前 120 秒。去掉靠近文件首尾的半秒边界，每次提示音最多配对一次。正值表示声音晚，负值表示声音早。前后变化量是最后三分之一和最前三分之一配对样本的中位数之差，至少需 9 对。图表标出 ±100 ms 区间，缺失或样本不足会提示。复制的 JSON 含时间点与统计，不含文件路径、画面或语音。
- 秒脉冲不能区分整秒错位。测量前请确认净偏差小于半秒，信号完整且未混入其他音源。图表只代表检测文件，可用于定位节目和输出问题。实体声卡与摄像头、采集到监听、平台观看端和长播漂移都需另测。

从 0.2.90 起，另可在录像回放中[手动对齐画面和声音](studio-output.md#用拍手录像对齐画面和声音)。选择动作落点帧与音频起点，例如拍手时双手首次接触和对应的一声脉冲。不需要测试色条，保留原始视频显示时间和按毫秒汇总的声音峰值，报告仅导出时间和偏差。回放中的手动标记不会写入场景。

## 0.2.15 图层效果与内置示例

The [white balance picker](white-balance.md) samples a five-by-five patch in the programme draft. Color changes affect only the selected layout. Source masks, chroma alpha, borders and shadow color remain independent.

The development build adds [shadows and glows](layer-shadows.md) after keying, masking and framing. The shadow follows the display shape and is excluded with its owner from clean recordings.

「图层效果」位于位置和裁剪下方。每个画幅独立保存一套参数，支持复制到另一画幅、重置、撤销和重做。锁定图层后不可改动。纯音频图层不显示画面设置。场景清单只在效果偏离默认值时写入 `effects`。旧场景没有该字段时保留原样。带有新效果的场景需在 0.2.15 或更新版本使用。

1. 裁剪以原始素材为准，之后按所选方向转动 90° 或 180°，再水平镜像或上下翻转。保持比例时按旋转后尺寸适配图层。采集分辨率改变后重新计算映射。
2. 绿幕和蓝幕按目标通道相对另外两个通道的色差生成透明度。提高门槛可以保留更多主体颜色。边缘柔化调节透明度过渡，去溢色衰减残留的目标色。透明度与原始像素的透明度相乘。之后依次做白平衡、饱和度、对比度与亮度、中间调调整。此方法依赖背景颜色，主体与背景相近时需要人工核对。
3. 圆角半径按显示短边的 0–50% 计算。边框向内绘制，宽度为短边的 0–100‰，非零时至少一个像素。最后合并图层透明度。动态视频、采集和角色帧保留原像素，另一画幅和其他引用不会被修改。失去采集时使用原有中性占位色或整场备用策略。
4. 预览、节目、录像和网络输出复用同一合成逻辑。无音轨 MP4 在首次加载与每次循环时按首个可解码画面的显示时刻对齐。带音轨素材保留原来的音画时差。预览也能显示第一帧。
5. [小橘直播间](../assets/templates/OrangeLive.orange-scene)含项目原创小橘角色制作的三秒绿幕视频、两张背景图、色块与三个可编辑文字图层。模板不依赖角色渲染进程或外部文件。内置示例与外部导入复用同一套场景和素材校验，追加新场景，保留原房间已有场景。

## 0.2.14 工作台与后台共用采集

Windows 工作台和媒体进程使用同一个房间内的视频来源时，由独立的 `orange-media-worker.exe --capture-source` 进程持有系统采集会话。工作台退出后，节目端仍持有订阅。节目结束后若预览还在使用，设备也会继续采集。最后一个订阅者退出后，采集进程在短暂等待后自行退出。

- Windows 上同一窗口、显示器或摄像头彩色视频流使用同一个本机命名管道。管道限制为本机访问，按房间和来源区分，通过首次创建来确定唯一采集进程。工作台和后台同时启动时只有一个进程可打开设备。采集进程通过标准输入获得该来源的授权与目标配置，双方验证通过后才开启采集。管道名、来源标识和凭据不写进场景包。
- 摄像头共享采集按原始设备比例，宽度和高度各不超过 1920 px，最高 30 fps。预览与播出端独立限宽和限帧，不因修改图层取帧设置重启当前采集。不同设备组、不同视频流和不同房间分开。硬件实际支持的尺寸和帧率仍需验证。
- 各订阅端单独拉取最新画面，不积压连续帧。相同画面可只回报状态，避免重复传输静止窗口。读取耗时超过 500 ms 的旧图像会丢弃，下一次要求完整新帧。无响应连接设置超时。单个进程内，同一来源且规格一致的图层沿用本地共享帧。
- 本机状态快照用临时随机编号核对采集实例，场景版本稳定后才在中控显示「与预览共用采集」。该编号不作为设备权限、跨场次身份或诊断导出字段。工作台重新进入时仍须显式选择来源。失去窗口采集后不会改采整个桌面。
- 关闭采集会话时撤销 Windows 窗口事件订阅。桌面和媒体进程正常退出前，在释放订阅者后最多等待 3 秒让视频线程收尾。切场和预览刷新不等待。针对本机 Windows 图形采集组件 10.0.26100.10248 上出现的 `GraphicsCapture.dll_unloaded` 访问冲突，采集进程会尝试用 [GetModuleHandleExW](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-getmodulehandleexw) 的固定标志将已加载的图形采集模块保留至进程退出。窗口对象、帧池、图像和设备仍在会话结束后释放。
- 传输的是未压缩 RGBA，动态高分辨率来源会增加内存带宽和复制开销。未验证多路 4K、真实摄像头和长播负载。音频采集仍由各自的音频模块管理。macOS 已接入用户私有 Unix 套接字，复用共同的采集会话与逐帧拉取协议，尚未在原生系统验证。场景文件格式保持不变。

## 本机自定义静音备用场景

0.2.39 起，独立工作台和本机房间都可以从已保存场景复制一份备用。该选择只用于本机生成的节目。主场景编辑、切场、主视频播放控制和音量调节不会修改副本。外部直转与团队排期沿用各自的控制方式。

- 拒绝含有采集或形象图层的场景，包含隐藏和全透明图层。副本关闭同步提示音、移除纯音频层、将视频设置为循环静音并关闭三路声音发送。媒体进程独立校验这一约束。场景包格式不变。
- 预检和真实启动分别检查图片、字体与媒体首帧。播放时间从首次遮挡开始，同一时刻采样一次，再按两个画幅的图层位置合成。解除遮挡时暂停备用时钟，再次进入时续播。备用播放器生成的音频不进入混音器。
- 备用播放器失去可用画面时继续使用预先生成的内置暂停画面，不解除遮挡。控制端显示备用状态，诊断只写入备用类型，不带场景名称。保护来源尚未恢复或切场尚未结束时，独立窗口和房间都禁用恢复确认。媒体进程仍核对备用版本与场景版本。
- 从 0.2.40 起，在手动遮挡或受保护来源中断时可替换备用副本。每场同时只允许一次备用预载。晚到的结果必须匹配同一场次与备用版本，恢复原节目再重新遮挡后，旧请求失效。新副本按节目帧切入，成功提交各画幅后才回报。更换不会清除来源阻挡或恢复声音。
- 备用解码器报错时使用内置暂停画面。解码队列未能交付新块时，最多保留约 500 ms 的上一帧，按累计遮挡的节目时间计算。持续出块的静止视频不受影响。读取永久失败需要操作员重新选择可用副本。此检测不包括播放器已有的预读数据。
- [设置方法](../packaging/windows/studio.md#自定义静音备用场景) · [接收端验证](studio-output.md#备用场景验证)

## Review local device bindings

The [capture binding list](capture-bindings.md) uses the selected preview as the source of a reviewed change to a set of existing layers. It does not copy scene geometry or write native device identifiers into the portable format. Use the same feature to find missing inputs after a room handoff.

## Locking the source dimensions

[Lock a reviewed capture](native-capture.md#lock-the-reviewed-capture-size) before taking a scene. The optional layer field stores width and height in capture pixels and requires loss protection. The screen layout, media dimensions and programme resolution remain independent. A changed source cannot reuse delayed pixels to appear healthy. Scene and layout transfers preserve the numbers and require fresh device binding.

## 0.2.13 指定采集来源中断保护

Use [opening input protection](opening-inputs.md) to select capture groups and audio inputs before starting a local session. These choices stay outside the portable scene.

The [capture cover](capture-curtain.md) hides camera layers independently of windows and displays. It clears delay queues before rendering while the health of protected inputs still drives standby.

[Capture freeze](capture-holds.md) retains one timed image for a layer in the current scene visit. Live capture still feeds health checks. A source or protection change clears the image and leaves a placeholder until explicit release. The existing session-wide cover takes priority.

[Live programme masks](output-masks.md) cover a fixed output rectangle after the scene and user graphics are composed. They persist across scene changes within the session. Each layout can have its own masks. Required attribution and emergency standby retain priority.

[Opening masks](opening-masks.md) initialize the same programme mask state before the first frame. An explicit file export saves geometry independently of scene data. A confirmed merge preserves current protection on each canvas.

场景内的摄像头、窗口、显示器图层可单独勾选「来源中断时整场切备用并静音」。默认值为关闭，沿用只替换缺失图层的行为。只有开启保护才在场景清单写入 `standby_on_loss`，原有场景无需迁移。该字段可随场景包移交，原生句柄、设备标识和进程信息仍不随包传输。已开启的场景包需要 0.2.13 或更新版本。

- 编辑预览时可以配置保护，正在播出的场景仅在切场后应用修改。首次启动、切换前仍检查必要来源，准备失败不会让新场景上屏。正在执行转场时，原场景与新场景都受保护，转场完成后只看新场景。
- 节目时钟在取样后、生成角色语音和混音前，检查本帧实际使用的采集快照。只要受保护图层在所选输出画幅之一可见且不透明度大于零，就要求有画面。叠在上方的其他图层不解除保护。检测到缺帧后，该节目帧直接使用备用画面并静音，所有推流、录像和监听共用同一决定。此时其他采集和媒体继续在后台运行。
- 状态记录首次触发的场景编号、图层编号和来源种类。当前仍有任何受保护图层缺帧时禁止恢复。原来源重新有画面或后台切到健康场景后，保留备用状态并等待人工确认。即使确认和新一次故障同时发生，也会在送入编码器前再次检查，过期指令不能解除新的保护。
- 缺帧按采集器状态判断。静止窗口在采集线程正常轮询时可重复使用上一幅画面。窗口隐藏、最小化、尺寸变化或采集器无响应时，缺帧会触发保护。重建帧池后若 500 ms 内未拿到新尺寸首帧，采集线程在原有系统采集对象上重开会话，最多两次。窗口关闭或身份校验失败后停止，不会改采桌面。
- 窗口缩放、设备断开到采集线程发现的时间受系统调度影响。中控显示从检测到本机提交的耗时，另用隔离窗口测试测量从发出隐藏指令到控制端观测的时间。平台和设备缓冲需独立复验。

## 0.2.12 现场紧急切换

- 工作台单独保存每个房间的提示语。开播时随视频规格冻结，旧房间默认显示「直播稍后继续」。提示语只用于本场备用画面，不写入场景包或诊断。预检试编码实际备用画面，无字体或字形时保留纯色背景与橙色暂停图标。
- 本机场景、整屏角色和测试信号共用同一套备用控制。F6 仅进入备用，编辑文字时请点击按钮。单独的本机连接可在场景预加载期间发出请求。媒体进程按 48 kHz 节目时间取出切换版本，把预生成的静态画面送入每个画幅，绕过字幕、角色及其他图层。混音临时覆盖三个输出总线，清除 AAC 和监听尚未送入编码或分发的零散采样。时间戳继续递增。已经送入编码器、设备、网络或播放器的内容可能继续播放一小段时间。
- 各画幅提交帧后才回报生效采样位置。节目单暂停，取消手动播报和待审内容，旧版主持指令失效。后台采集与媒体仍运行。场景可在遮挡期间切换，恢复时需确认当前已完成的场景版本。切场未完成或版本过期时继续遮挡。旧的预加载任务不能越过备用状态变化提交场景。
- 整屏角色渲染器失联时自动使用同一备用画面并静音。其恢复不会解除人工选择的备用画面、真人接管或全场静音。场景内单个角色图层失效仍保留其他画面与音乐。外部编码包直转由上游操作，团队排期沿用已有接管策略。
- 结束本场或单独停录需要二次确认。切换场次时清除旧确认。停止本场后，中控等待录制线程收尾和场次记录关闭，未确认会提示复查。场次正常结束不能代替录像文件检查。
- 诊断 JSONL v2 按场次使用目标代号，保留发送字节、重试、漏发帧、队列峰值、积压丢包、最近一次码率与帧率，以及各段容器、画幅、时长、字节数、完成和过期标记。旧记录缺失质量统计时返回空值。每个目标累计一行质量统计。观看核验只导出时间、连接、接收端类型和画面声音结果，不含请求号、凭据、路径或证据哈希。

## Explicit audio start in fragmented MP4

[Inspect and upgrade a recording copy](recording-timing.md#check-the-aac-start-of-an-older-mp4) before using it to diagnose scene timing. Capture offsets and the outgoing programme clock are independent of the playback container.

## 0.2.11 录像容器与恢复

FLV 和分片 MP4 共用录制队列、关键帧分段、暂停恢复和低空间处理。独立写入线程从 H.264 和 AAC 载荷组装录像，不改动网络分支。MP4 从视频序列参数读取画面尺寸与裁剪，保留外部 B 帧的显示偏移，按音频采样率记录 AAC 时长。每个文件包含多个短片段，正常结束时写入随机访问索引和总时长。

异常中断后保留原始录像。结构检查按 FLV 标签长度及尾部校验，或按 MP4 的初始化数据、分片序号、音视频样本表与对应载荷边界，确定连续可用范围。恢复副本只包含已写完的部分。MP4 副本另行重建索引和时长。副本与原件的本机路径均不写入脱敏诊断。

滚动保留按一次录制任务生效，默认关闭。Windows 写入器持有本次新建文件的原始句柄，仅在后续分段写完且同步成功后标记旧文件在关闭时删除，不按路径搜索旧录像。失败时保留文件并提示。停止再启动不会延续前次删除授权。

## 首轮交付与故障测试

依据[开源项目调研](open-source-review.md)安排以下验证。第一阶段先用测试素材和模拟设备，后续分别在 Windows、macOS 实机重复。每次保存场景版本、输入时间戳、切换确认、队列峰值、丢帧原因及可回放的输出片段。

| 阶段 | 操作 | 通过条件 |
|---|---|---|
| 1 · 来源与输出 | 禁用角色进程和语音服务。用带帧号的测试图和提示音启动预览，再分别接测试写入器和两个接收器。 | 预览不连接推流地址。写入器可独立启动并指定画幅。关闭任一输出不停止其他输出。 |
| 1 · 预览隔离 | 两场景引用同一模拟摄像头，分别设置全屏与画中画。只在预览里改裁剪和播放测试音。 | 设备只打开一次，当前直播画面、音频和录像不变。旧场景退出后，仍在使用的来源不被关闭。 |
| 1 · 准备与切换 | 故意缺少下一场景的必要素材，再补齐并重复提交切换指令。 | 缺素材时保持原节目。成功时只执行一次，返回场景版本与生效采样位置。横竖屏和对应音频在同一帧窗口切换。 |
| 1 · 节目时钟 | 用 48 kHz 测试音分别模拟 25 和 30 fps 的画面，注入来源时间戳重复和迟到。 | 60 秒对应 2,880,000 个节目采样，视频分别为 1,500 帧和 1,800 帧。转码前节目时刻不倒退。监听按原协议分块，不随视频帧率改变块长。 |
| 2 · 设备停顿 | 一个来源停顿 160 ms 后突发送帧，再模拟设备消失与重连。 | 其他图层继续动，健康音轨连续。缺失来源显示占位，恢复后从当前时刻加入，过期画面不补播。 |
| 3 · 慢输出 | 暂停预览消费，限速录像写入，再模拟写盘失败和单路断网。 | 队列不超过配置上限。预览恢复时显示近期画面，录像失败有提示。健康推流持续，故障路从可解码关键帧恢复。 |
| 4 · 混合打断 | 真人测试音持续播放，角色讲话中执行打断，并注入迟到的旧回合片段。 | 仅旧回合停止，角色语音、口型和字幕不会重现。用独立音轨和接收端回放核对，真人声不中断。 |

## 设备接入与混播验收

1. **场景和图层。** 房间可新建、复制、重命名和删除场景。媒体源提供内容，图层保存它在各画幅的位置、尺寸、裁剪、层级和可见性。先用测试图和透明图片验证遮挡、边缘混合、横竖屏独立布局及重启恢复。编辑预览时，正在播出的画面保持不变。
2. **摄像头与屏幕采集。** 允许选择摄像头、显示器或单个窗口，多个场景共用同一设备。拔掉摄像头或关闭目标窗口时，仅对应图层显示占位画面并提示重选。窗口丢失时禁止自动改采整个桌面。
3. **音频混音。** 麦克风、系统声音和角色语音分别提供电平、增益与静音。麦克风用于语音识别和送入节目分开控制，默认不开启节目麦克风。监听音量只影响本机。以三路不同频率的测试音核对接收端，检查静音、重复混入和监听回声。
4. **虚拟形象图层。** 给角色渲染器增加透明背景输出，保留原有整屏角色模式。分别用 2D、GLB 和 VRM 样例覆盖明暗两种背景，核对透明边缘、口型、打断与字幕。角色进程重启时，其余画面和声音继续播出。
5. **切换与输出。** 在同一场直播中反复切换三个场景。横竖两路接收端分别检查画面、音轨和时间戳，确认切换无需重新建连。按现有 720p、25 fps 基线测量节目音画偏差，目标 P95 不超过 100 ms。独立复测原有 RTMP 转推与整屏角色直播。

## 两个平台如何共用同一场景

按[长期开发目标](roadmap.md)先交付 Windows，后续交付 macOS。场景包保存媒体源的逻辑标识、素材摘要、原始图片与音视频、角色版本标识和布局。设备标识与窗口句柄只存在于本机运行期间，授权状态和密钥不随场景传输。换电脑后先检查缺失项，在预览里重新绑定来源。

0.2.178 的[独立场景制作](scene-studio.md)和 Windows 直播房间共用编辑器。导出只要求已保存的有效场景以及可核对的所有素材。设备未绑定、角色未匹配、当地缺少字体或解码器时可移交模板。开播仍需通过本机预览与媒体检查。Mac 端已接入文件解码、试听、本机采集和设备绑定代码，仍需原生验证。[采集与权限](native-capture.md) · [原生媒体接口与校准](native-media.md)

独立房间的 `playlist.json` 和外部 `.orange-playlist` 共用轮播设置格式。普通列表使用版本 1，含随场信息卡的列表使用版本 2，含素材淡变的列表使用版本 3。列表绑定场景编号和可移交内容摘要，摘要不含本机设备绑定。带轮播且不带卡组的 `.orange-room` 标记为 `ORROOM02`，要求有一份合法且与场景匹配的列表。原格式 `ORROOM01` 不含轮播，仍可读写。单场景文件和场景草稿格式保持不变。[移交与兼容](scene-studio.md#房间移交)

| 模块 | 共享行为 | 平台适配点 |
|---|---|---|
| 采集与播放 | 来源生命周期、时间戳、设备丢失与占位画面 | 摄像头、显示器、窗口、系统音频、麦克风、播放设备时钟与权限 |
| 合成与输出 | 图层顺序、透明度、画幅、音画同步与重连 | 图形设备、硬件编码器、性能计数与能力检测 |
| 角色与语音 | 角色包、动作、口型、台词、取消与接管 | 语音识别、合成、音色枚举与字体查找 |
| 桌面与后台 | 房间、历史、场次命令与团队协议 | 用户目录、凭据存储、子进程定位与启动、安装升级 |

Mac 实机测试分别拒绝和重新授予摄像头、麦克风与屏幕采集权限。确认受影响的来源有明确提示，其他来源仍可使用。另测多显示器、不同缩放比例、音频设备切换与睡眠唤醒后的恢复。

## 与现有代码衔接

- [节目定义](../crates/program/src/canvas.rs)复用横竖画幅，为场景、媒体源和图层分配稳定标识。房间保存编辑草稿，开播和切换时向媒体进程交付完整快照。
- [桌面工作台](../apps/desktop/src/studio.rs)负责编辑和预览。中控区分预览场景与正在播出的场景，收到媒体进程确认后更新直播状态。
- [媒体主循环](../apps/media-worker/src/native.rs)沿用 48 kHz 节目时钟。按节目时刻取帧，监听与编码音频独立分块。采集、预览、录像和各个网络输出分别限制队列长度，慢分支不能阻塞编码。纯外部节目继续沿用现有转推路径。
- [角色渲染](../crates/avatar/src/lib.rs)支持透明图层。整屏角色保留原背景，渲染器中断时自动显示备用画面。
