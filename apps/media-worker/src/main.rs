#[cfg(target_os = "macos")]
mod apple_speech;
mod background;
use orange_program::captions;
mod caption_control;
mod cards;
mod config;
mod encode;
mod end_timer;
mod gestures;
mod handoff;
mod ingest;
mod listen;
mod live_voice;
mod meter;
mod mixer;
mod monitor;
mod native;
mod output;
mod playout;
mod preflight;
mod publication;
mod recording;
mod rehearsal;
mod resources;
mod room_monitor;
mod rtmp;
mod scenes;
mod standby;
mod supervisor;

use config::Config;
use ingest::Room;
use serde::Deserialize;
use std::io::{self, BufRead, Read};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
enum BackupChoice {
    Builtin,
    Scene {
        scene: Box<orange_program::scene::Scene>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    PresenterGesture {
        edit: orange_program::gesture::Edit,
    },
    TeamReply {
        text: String,
    },
    TeamReturnMedia {
        edit: orange_program::team::media_fade::Edit,
    },
    TeamMediaFade {
        edit: orange_program::team::media_fade::Edit,
    },
    TeamProgramme {
        expected: u64,
        scene_revision: Option<u64>,
        operation: orange_program::team::programme::Operation,
    },
    ShowCard {
        edit: cards::Show,
    },
    EditCardDeck {
        id: String,
        expected: u64,
        operation: orange_program::scene::card::deck::Edit,
    },
    HideCard {
        id: String,
    },
    RenewCard {
        id: String,
        issued_ms: u64,
    },
    SetEndTimer {
        edit: orange_program::end_timer::Edit,
    },
    ReplaceBackup {
        expected: u64,
        backup: BackupChoice,
    },
    SetStandby {
        expected: u64,
        active: bool,
        #[serde(default)]
        scene_version: Option<u64>,
    },
    SetHandoff {
        expected: u64,
        human: bool,
    },
    ScriptReturn {
        expected: u64,
        revision: u64,
        index: usize,
        play: bool,
    },
    MediaCue {
        edit: orange_program::scene::media::cue::Edit,
    },
    BackupVoice {
        edit: orange_program::backup_voice::Edit,
    },
    LiveCaptions {
        edit: captions::live::Edit,
    },
    PictureWatch {
        edit: orange_program::video::watch::Edit,
    },
    SilenceWatch {
        edit: orange_program::mix::silence::Edit,
    },
    MixMemory {
        edit: orange_program::mix::memory::Edit,
    },
    InputMute {
        edit: orange_program::mix::input_mute::Edit,
    },
    MediaFade {
        edit: orange_program::mix::media_fade::Edit,
    },
    LayoutMemory {
        edit: orange_program::scene::live_layers::placement::memory::Request,
    },
    PlaceLayers {
        edit: orange_program::scene::live_layers::placement::Edit,
    },
    CaptureCover {
        edit: orange_program::scene::capture::curtain::Edit,
    },
    LayerMix {
        edit: orange_program::scene::live_layers::Edit,
    },
    SceneText {
        edit: orange_program::scene::live_text::Edit,
    },
    Slideshow {
        edit: orange_program::scene::slideshow::Edit,
    },
    SceneTimer {
        edit: orange_program::scene::timer::live::Edit,
    },
    MediaControl {
        version: u64,
        revision: u64,
        layer: u32,
        transport: orange_program::scene::media::Transport,
    },
    DisconnectAudioInputs,
    SwitchAudioInput {
        expected: u64,
        input: mixer::Port,
        device: Option<String>,
    },
    CancelAudioInput {
        expected: u64,
    },
    SetLevels {
        expected: u64,
        levels: orange_program::mix::Levels,
    },
    InstantReplay {
        edit: orange_sessions::clips::Request,
    },
    MarkRecording {
        mark: orange_sessions::marks::Request,
    },
    ScheduleRecording {
        edit: orange_program::end_timer::start::Edit,
    },
    StartRecording {
        #[serde(default)]
        expected_run: Option<u64>,
        recording: orange_program::recording::Recording,
    },
    KeepRecordingPart {
        edit: orange_program::recording::retention::Keep,
    },
    RelocateRecording {
        edit: orange_program::recording::split::Relocate,
    },
    SplitRecording {
        edit: orange_program::recording::split::Request,
    },
    SetRecordingTimer {
        edit: orange_program::end_timer::RecordingEdit,
    },
    PauseRecording {
        paused: bool,
        #[serde(default)]
        expected_run: Option<u64>,
    },
    StopRecording {
        #[serde(default)]
        expected_run: Option<u64>,
    },
    StartPlaylist {
        playlist: scenes::playlist::Request,
    },
    MuteNarration {
        run: u64,
    },
    HideSceneCard {
        run: u64,
        version: u64,
    },
    EditPlaylist {
        run: u64,
        revision: u64,
        operation: orange_program::scene::playlist::Operation,
    },
    ArmScene {
        slot: String,
        #[serde(default)]
        mix_recall: Option<orange_program::mix::memory::Edit>,
        plan: orange_program::scene::automation::Request,
        scene: orange_program::scene::Scene,
        #[serde(default, deserialize_with = "config::read_bindings")]
        captures: orange_program::scene::capture::Bindings,
    },
    AdjustAutomaticDelay {
        revision: u64,
        action: orange_program::scene::automation::DelayAction,
    },
    AutomaticScene {
        revision: u64,
        take_now: bool,
    },
    PreloadScene {
        expected: u64,
        gate: u64,
        slot: String,
        scene: orange_program::scene::Scene,
        #[serde(default, deserialize_with = "config::read_bindings")]
        captures: orange_program::scene::capture::Bindings,
    },
    ReleasePreload {
        slot: String,
    },
    TakeScene {
        expected: u64,
        #[serde(default)]
        preload: Option<String>,
        #[serde(default)]
        mix_recall: Option<orange_program::mix::memory::Edit>,
        scene: orange_program::scene::Scene,
        #[serde(default)]
        transition: orange_program::scene::transition::Transition,
        #[serde(default, deserialize_with = "config::read_bindings")]
        captures: orange_program::scene::capture::Bindings,
    },
    ProgrammeStill {
        request: orange_program::monitor_feed::Still,
    },
    MonitorFeed {
        #[serde(default)]
        tap: orange_program::monitor_feed::Tap,
        canvas: orange_program::canvas::Canvas,
    },
    ViewerCheck {
        check: orange_program::viewing::Check,
    },
    TakeDraft {
        generation: u64,
        comment: live_voice::Selection,
    },
    MaterialQuestion {
        request_id: String,
        guide: orange_program::materials::guided::Binding,
        draft: orange_program::materials::guided::Draft,
    },
    TakeMaterialDraft {
        generation: u64,
        guide: orange_program::materials::guided::Binding,
    },
    Review {
        generation: u64,
        #[serde(default)]
        guide: Option<orange_program::materials::guided::Binding>,
        text: Option<String>,
    },
    Script {
        request_id: String,
        revision: u64,
        operation: playout::Control,
    },
    WithdrawComment {
        number: u64,
    },
    RenewComment {
        request_id: String,
        number: u64,
        generation: u64,
        issued_ms: u64,
    },
    PrepareAnswer {
        #[serde(default)]
        watch_ms: Option<u64>,
        #[serde(default)]
        sources: Option<orange_program::materials::Picks>,
        request_id: String,
        comment: live_voice::Selection,
    },
    Ask {
        #[serde(default)]
        watch_ms: Option<u64>,
        #[serde(default)]
        sources: Option<orange_program::materials::Picks>,
        #[serde(default)]
        comment: Option<live_voice::Selection>,
        #[serde(default)]
        audience: bool,
        #[serde(default)]
        dictation: Option<orange_program::presenter::Dictation>,
        #[serde(default)]
        typed_at_ms: Option<u64>,
        #[serde(default)]
        context_revision: Option<u64>,
        request_id: String,
        model: String,
        question: String,
    },
    Speak {
        request_id: String,
        text: String,
    },
    Interrupt,
    ClearDialogue {
        expected: u64,
    },
    PrepareFollowups {
        expected: u64,
        enabled: bool,
        #[serde(default)]
        delay_ms: Option<u64>,
    },
    SkipFollowup {
        ticket: u64,
    },
    SetDialogueContext {
        expected: u64,
        limit: u8,
    },
    BeginQuestion {
        scene_version: u64,
        #[serde(default)]
        renderer_pid: Option<u32>,
        generation: u64,
    },
    ProtectQuestion {
        scene_version: u64,
        #[serde(default)]
        renderer_pid: Option<u32>,
        generation: u64,
        standby_revision: u64,
        interrupt: bool,
    },
    FinishQuestionInput {
        ticket: u64,
    },
    SchedulePublication {
        expected: u64,
        targets: Vec<String>,
        #[serde(default)]
        permit: Option<publication::Permit>,
        at: orange_program::scene::automation::Trigger,
        #[serde(default)]
        until: Option<orange_program::scene::automation::Trigger>,
    },
    RetimePublication {
        expected: u64,
        schedule: u64,
        previous: orange_program::scene::automation::Trigger,
        until: orange_program::scene::automation::Trigger,
        #[serde(default)]
        permit: Option<publication::Permit>,
    },
    CancelPublication {
        expected: u64,
        #[serde(default)]
        schedule: Option<u64>,
        #[serde(default)]
        stop_now: bool,
    },
    PublishSelection {
        expected: u64,
        targets: Vec<String>,
        #[serde(default)]
        permit: Option<publication::Permit>,
    },
    SetEnabled {
        id: String,
        enabled: bool,
    },
    ReconnectOutput {
        id: String,
        connection: i64,
    },
    RetryOutput {
        id: String,
        expected: u64,
    },
    RoomMonitor {
        room_id: i64,
        #[serde(default)]
        picture_policy: bool,
        #[serde(default)]
        health: bool,
    },
    Snapshot {
        #[serde(default)]
        compare: Option<orange_program::monitor_feed::Tap>,
        #[serde(default)]
        canvas: Option<orange_program::canvas::Canvas>,
        #[serde(default)]
        preview: bool,
    },
    Shutdown,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OperatorCommand {
    receipt: i64,
    operator_command: Command,
    valid_until_ms: u64,
}

#[test]
fn authenticated_take_roundtrips_window_bindings() {
    use orange_program::scene::{
        Input, Scene,
        capture::{Kind, Target},
    };
    let mut scene = Scene::new(1, "test".into());
    scene
        .add(Input::Capture {
            standby_on_loss: false,
            source: Kind::Window,
            stretch: false,
            target: Some(Target::Window {
                handle: 1234,
                process: 4321,
                thread: 942,
                class: "test-window".into(),
            }),
        })
        .unwrap();
    let input = serde_json::json!({"command":"take_scene","expected":0,"scene":scene,"captures":scene.bindings()});
    let Command::TakeScene {
        scene: mut request,
        captures,
        ..
    } = serde_json::from_value(input).unwrap()
    else {
        unreachable!()
    };
    request.bind(captures).unwrap();
    assert_eq!(scene, request);
}

fn snapshot(
    room: &Room,
    preview: bool,
    canvas: Option<orange_program::canvas::Canvas>,
    compare: Option<orange_program::monitor_feed::Tap>,
) -> serde_json::Value {
    // Read the revision first. A concurrent change can leave this
    // snapshot behind, but cannot attach a fresh permit to an old cue.
    let standby = room.local_standby.then(|| room.standby.snapshot());
    let handoff = room.local_handoff.then(|| room.handoff.snapshot());
    let mut s = monitor::snapshot(preview, canvas);
    if let Some(v) = room
        .voice
        .as_ref()
        .filter(|_| room.local_handoff && room.local_standby)
    {
        s["backup_voice"] = serde_json::json!(v.backup_status());
    }
    if let Some(live) = &room.live_captions {
        s["live_captions"] = serde_json::json!(live.snapshot());
    }
    if let Some(outputs) = s["destinations"].as_array_mut() {
        for output in outputs {
            if room.local_reconnect
                && output["state"] == "sending"
                && output["enabled"] == true
                && let Some(index) = room
                    .config
                    .destinations
                    .iter()
                    .position(|d| output["destination"] == d.id)
                && let Some(connection) = room.switches[index].reconnect_for()
                && output["connection"] == connection
            {
                output["reconnect_for"] = connection.into();
            }
            if output["state"] == "retrying"
                && output["enabled"] == true
                && let Some(index) = room
                    .config
                    .destinations
                    .iter()
                    .position(|d| output["destination"] == d.id)
                && let Some((ticket, remaining)) = room.switches[index].pending()
            {
                output["retry_ticket"] = ticket.into();
                output["retry_in_ms"] = remaining.into();
            }
        }
    }
    if let Some(state) = standby {
        if state["pending"] == true
            || s["preview"]["sample_48k"].as_u64() < state["sample_48k"].as_u64()
        {
            s["preview"] = serde_json::Value::Null;
        }
        s["standby"] = state;
    }
    if let Some(status) = handoff {
        s["handoff"] = status;
        if let Some(voice) = &room.voice {
            let (memory, typed, speech) = voice.question_status();
            s["dialogue_memory"] = memory;
            if s["cue"]["state"] == "awaiting_review"
                && let Some(id) = s["cue"]["generation"].as_u64()
            {
                s["cue"]["review_remaining_ms"] =
                    voice.review_remaining_ms(id).unwrap_or_default().into();
            }
            if room.local_handoff {
                s["text_timing"] = typed;
                s["comment_watch"] = voice.comment_watch();
                s["manual_answer_version"] = 1.into();
                s["answer_sources_version"] = 1.into();
                s["material_qa"] = serde_json::json!({"version":1,"catalog":voice.catalog_digest});
            }
            s["dictation_timing"] = speech;
            if room.local_handoff
                && room.local_standby
                && room.config.mix.is_some()
                && let Some(host) = room.config.speaking_host()
            {
                s["voice_input"] =
                    serde_json::json!({"version":1,"review":host.rundown.review_answers});
            }
        }
    }
    if !independent() && !supervisor::has_lease() && room.config.session.is_some() {
        let voice = room.voice.as_ref().filter(|_| room.local_handoff);
        s["room_comments"] = serde_json::json!({
            "version":1,"watch":s["comment_watch"],
            "last":voice.map_or(0,|v|v.last_selection()),
            "catalog":voice.map(|v|v.catalog_digest.as_str())
        });
    }
    if room.config.mix.is_some() {
        s["mix"] = room.mixer.snapshot();
        s["mix"]["switchable"] = room.local_standby.into();
        if room.local_standby {
            s["mix"]["picture_watch"] = serde_json::json!(room.picture_watch.snapshot());
        }
    }
    if room.local_standby && room.scenes.is_some() {
        s["media_fade"] = serde_json::json!(room.mixer.fade_status());
    }
    if let Some(cue) = room.gestures.cue() {
        s["gesture_cue"] = serde_json::json!(cue);
    }
    if let Some(gesture) = room.gestures.snapshot() {
        s["gesture"] = serde_json::json!(gesture);
    }
    if let Some(timer) = &room.end_timer {
        s["end_timer"] = serde_json::json!(timer.snapshot());
    }
    if let Some(c) = &room.cards {
        s["card"] = c.snapshot();
        if let Some(link) = c.practice.current() {
            let last = room.voice.as_ref().map_or(0, |v| v.last_selection());
            s["card"]["practice"] = serde_json::json!({"link":link,"last":last});
        }
        if room.config.host().is_none() {
            s["card"]["narrator"] = "system".into();
        } else if room.local_handoff && room.config.speaking_host().is_some() {
            s["card"]["narrator"] = "host".into();
        }
    }
    s["recording"] = room
        .recorder
        .control_status(room.end_timer.is_some() && !room.config.destinations.is_empty());
    if room.end_timer.is_some() && !room.config.destinations.is_empty() {
        let (start, windows) = room.recorder.start_snapshot();
        s["recording_start"] = serde_json::json!(start);
        s["recording_windows"] = serde_json::json!(windows);
    }
    s["recording_canvas"] =
        serde_json::json!(room.config.recording.as_ref().and_then(|r| r.canvas));
    if let Some(scenes) = &room.scenes {
        s["scene"] = scenes.snapshot(room.supports_scene_controls());
        if room.supports_scene_controls() {
            s["scene"]["take_version"] = 1.into();
            s["scene"]["playlist_version"] = 1.into();
            s["scene"]["playlist_clock"] = true.into();
            s["scene"]["playlist_operator"] = true.into();
            s["scene"]["playlist_fade_version"] = 1.into();
        }
        if let Some(host) = &room.config.scene_host {
            s["host"] =
                serde_json::json!({"name":host.name,"digest":host.asset.content_digest().ok()});
        }
        if let (Some(pic), Some(cut)) = (
            s["preview"]["sample_48k"].as_u64(),
            s["scene"]["sample_48k"]
                .as_u64()
                .max(s["scene"]["placement"]["last"]["sample_48k"].as_u64())
                .max(s["scene"]["layer_mix"]["last"]["sample_48k"].as_u64())
                .max(s["scene"]["capture_cover"]["sample_48k"].as_u64())
                .max(s["scene"]["media_cue"]["last"]["sample_48k"].as_u64()),
        ) && (pic < cut || s["scene"]["capture_cover"]["pending"] == true)
        {
            s["preview"] = serde_json::Value::Null;
        }
    }
    if let Some(p) = &room.script {
        s["rundown"] = p.snapshot();
    }
    if room.local_standby && room.config.generated() && room.config.session.is_some() {
        s["monitor_routes"] = 1.into();
        s["still_canvases"] = serde_json::json!(listen::still::canvases(room));
        if let Some((selected, _)) = room.config.clean_encoder() {
            s["compare_canvas"] = serde_json::json!(selected);
            if preview
                && canvas == Some(selected)
                && let Some(tap) = compare
                && room.recorder.monitor_tap(selected) == Some(tap)
            {
                s["recording_preview"] = serde_json::json!(monitor::compare(
                    selected,
                    tap,
                    s["preview"]["sample_48k"].as_u64()
                ));
            }
        }
    }
    s
}

fn check_comment(room: &Room, tag: live_voice::Selection) -> Result<(), &'static str> {
    let eligible = if tag.target == 0 {
        room.config.destinations.is_empty()
            && room
                .voice
                .as_ref()
                .is_some_and(|voice| voice.practice.accepts(tag.connection))
    } else {
        let target = tag.destination();
        room.config
            .destinations
            .iter()
            .any(|d| d.id == target && d.platform.studio_comments())
            && tag.sending()
    };
    if !room.local_handoff
        || tag.room_output == independent()
        || tag.number == 0
        || tag.connection <= 0
        || !eligible
    {
        return Err("comment destination changed");
    }
    Ok(())
}

/// A full-screen presenter has no scene visits. Reserve version zero for
/// that path and require the current renderer identity. Older independent
/// scene clients can still request a stop using just their scene version.
fn question_source(room: &Room, version: u64, pid: Option<u32>) -> bool {
    if !room.local_handoff || !room.local_standby || !monitor::accepts_native_cues() {
        return false;
    }
    if let Some(s) = &room.scenes {
        return match pid {
            Some(pid) => s.with_host(version, pid, || Ok(())).is_ok(),
            None => independent() && s.host_ready() && s.can_resume(Some(version)),
        };
    }
    room.config.native.is_some()
        && version == 0
        && pid.is_some_and(|id| monitor::full_screen_renderer() == Some(id))
}

fn control(
    cmd: Command,
    room: &Room,
    stop: &watch::Sender<bool>,
    host_revision: u64,
) -> serde_json::Value {
    let standby_permit = if matches!(
        cmd,
        Command::MaterialQuestion { .. }
            | Command::TakeMaterialDraft { .. }
            | Command::TakeDraft { .. }
            | Command::PrepareAnswer { .. }
            | Command::Ask { .. }
            | Command::Speak { .. }
            | Command::Review { .. }
            | Command::Script { .. }
            | Command::Interrupt
            | Command::SkipFollowup { .. }
            | Command::PrepareFollowups { .. }
            | Command::SetDialogueContext { .. }
            | Command::ClearDialogue { .. }
            | Command::BeginQuestion { .. }
            | Command::ProtectQuestion { .. }
            | Command::SetHandoff { .. }
            | Command::ScriptReturn { .. }
            | Command::PresenterGesture { .. }
            | Command::MixMemory { .. }
            | Command::MediaFade { .. }
            | Command::LayoutMemory { .. }
            | Command::PlaceLayers { .. }
            | Command::LayerMix { .. }
            | Command::MediaCue { .. }
            | Command::Slideshow { .. }
            | Command::SceneTimer { .. }
            | Command::AdjustAutomaticDelay { .. }
    ) {
        match room.standby.permit() {
            Ok(guard) => Some(guard),
            Err(error) => return serde_json::json!({"error":error}),
        }
    } else {
        None
    };
    let _permit = if matches!(
        cmd,
        Command::MaterialQuestion { .. }
            | Command::TakeMaterialDraft { .. }
            | Command::TakeDraft { .. }
            | Command::PrepareAnswer { .. }
            | Command::Ask { .. }
            | Command::Speak { .. }
            | Command::Review { .. }
            | Command::Script { .. }
            | Command::Interrupt
            | Command::SkipFollowup { .. }
            | Command::PrepareFollowups { .. }
            | Command::SetDialogueContext { .. }
            | Command::ClearDialogue { .. }
            | Command::PresenterGesture { .. }
            | Command::BeginQuestion { .. }
            | Command::ProtectQuestion { .. }
    ) {
        match room.handoff.role_command(host_revision) {
            Ok(permit) => Some(permit),
            Err(error) => return serde_json::json!({"error":error}),
        }
    } else {
        None
    };
    if matches!(
        cmd,
        Command::MaterialQuestion { .. }
            | Command::TakeMaterialDraft { .. }
            | Command::Speak { .. }
            | Command::Ask { .. }
            | Command::PrepareAnswer { .. }
            | Command::TakeDraft { .. }
    ) && room.voice.is_some()
        && (!monitor::accepts_native_cues()
            || room.scenes.as_ref().is_some_and(|s| !s.host_ready()))
    {
        return serde_json::json!({"error":"native programme is not ready"});
    }
    match cmd {
        Command::EditCardDeck { .. }
        | Command::SceneText { .. }
        | Command::ShowCard { .. }
        | Command::HideCard { .. }
        | Command::RenewCard { .. } => {
            serde_json::json!({"error":"use authenticated session management"})
        }
        Command::ReplaceBackup { .. } => serde_json::json!({"error":"standby unavailable"}),
        Command::SetStandby {
            expected,
            active,
            scene_version,
        } => {
            if !room.local_standby {
                return serde_json::json!({"error":"standby unavailable"});
            }
            match room.standby.change(expected, active, || {
                if active {
                    room.suspend_host();
                } else if room
                    .scenes
                    .as_ref()
                    .is_some_and(|s| !s.can_resume(scene_version))
                {
                    return Err("standby scene changed");
                }
                Ok(())
            }) {
                Ok(revision) => serde_json::json!({"revision":revision}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::ScriptReturn {
            expected,
            revision,
            index,
            play,
        } => {
            let Some(script) = room.script.as_ref().filter(|_| {
                room.local_handoff
                    && room.voice.is_some()
                    && !*stop.borrow()
                    && monitor::accepts_native_cues()
                    && room.scenes.as_ref().is_none_or(|s| s.host_ready())
            }) else {
                return serde_json::json!({"error":"native programme is not ready"});
            };
            match room.handoff.script_return(expected, play, || {
                script.script_return(revision, index, play)
            }) {
                Ok(revision) => serde_json::json!({"revision":revision,"human":!play}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::SetHandoff { expected, human } => {
            let Some(voice) = room.voice.as_ref().filter(|_| room.local_handoff) else {
                return serde_json::json!({"error":"no live presenter"});
            };
            match room.handoff.change(expected, human, || {
                if human {
                    if let Some(s) = &room.scenes {
                        let _ = s.mute_narration(None);
                    }
                    voice.cancel();
                }
                if let Some(p) = &room.script {
                    p.handoff(human);
                }
            }) {
                Ok(revision) => serde_json::json!({"revision":revision,"human":human}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::MediaCue { edit } => {
            let result = room
                .scenes
                .as_ref()
                .filter(|_| room.local_standby && room.config.session.is_some() && !*stop.borrow())
                .zip(standby_permit.as_ref())
                .ok_or("media cue unavailable")
                .and_then(|(s, p)| s.edit_media_cue(edit, p.revision()));
            match result {
                Ok(revision) => serde_json::json!({"cue_revision":revision}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::PresenterGesture { edit } => {
            let result = standby_permit
                .as_ref()
                .filter(|_| {
                    !*stop.borrow()
                        && (room.local_standby || supervisor::has_lease())
                        && room.scenes.as_ref().is_none_or(|s| s.host_ready())
                })
                .ok_or("presenter gesture unavailable")
                .and_then(|g| room.gestures.request(edit, g.revision(), host_revision));
            match result {
                Ok(revision) => serde_json::json!({"gesture_revision":revision}),
                Err(err) => serde_json::json!({"error":err}),
            }
        }
        Command::MediaFade { edit } => {
            let result = standby_permit
                .as_ref()
                .filter(|_| room.local_standby && room.scenes.is_some() && !*stop.borrow())
                .ok_or("media fade unavailable")
                .and_then(|permit| room.mixer.request_fade(edit, permit.revision()));
            match result {
                Ok(revision) => serde_json::json!({"media_fade_revision":revision}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::LayoutMemory { edit } => {
            let result = room
                .scenes
                .as_ref()
                .filter(|_| room.local_standby && room.config.session.is_some() && !*stop.borrow())
                .zip(standby_permit.as_ref())
                .ok_or("placement unavailable")
                .and_then(|(s, p)| s.layout_memory(edit, p.revision()));
            match result {
                Ok(revision) => serde_json::json!({"layout_memory_revision":revision}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::PlaceLayers { edit } => {
            let result = room
                .scenes
                .as_ref()
                .filter(|_| room.local_standby && room.config.session.is_some() && !*stop.borrow())
                .zip(standby_permit.as_ref())
                .ok_or("placement unavailable")
                .and_then(|(s, p)| s.place_layers(edit, p.revision()));
            match result {
                Ok(revision) => serde_json::json!({"placement_revision":revision}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::CaptureCover { edit } => {
            if !room.supports_scene_controls() || room.config.session.is_none() || *stop.borrow() {
                return serde_json::json!({"error":"capture cover unavailable"});
            }
            let guard = room.standby.permit().ok();
            let result = room
                .scenes
                .as_ref()
                .ok_or("capture cover unavailable")
                .and_then(|s| s.edit_curtain(edit, guard.as_ref().map(|p| p.revision())));
            match result {
                Ok(()) => serde_json::json!({"capture_cover_requested":true}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::LayerMix { edit } => {
            let result = room
                .scenes
                .as_ref()
                .filter(|_| room.local_standby && room.config.session.is_some() && !*stop.borrow())
                .zip(standby_permit.as_ref())
                .ok_or("layer mix unavailable")
                .and_then(|(s, p)| s.edit_layers(edit, p.revision()));
            match result {
                Ok(revision) => serde_json::json!({"layer_mix_revision":revision}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::Slideshow { edit } => {
            let result = room
                .scenes
                .as_ref()
                .filter(|_| room.local_standby && room.config.session.is_some() && !*stop.borrow())
                .zip(standby_permit.as_ref())
                .ok_or("slideshow unavailable")
                .and_then(|(s, p)| s.edit_slides(edit, p.revision()));
            match result {
                Ok(revision) => serde_json::json!({"slides_revision":revision}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::SceneTimer { edit } => {
            let result = room
                .scenes
                .as_ref()
                .filter(|_| room.local_standby && room.config.session.is_some() && !*stop.borrow())
                .zip(standby_permit.as_ref())
                .ok_or("scene timer unavailable")
                .and_then(|(s, permit)| s.edit_timer(edit, permit.revision()));
            match result {
                Ok(revision) => serde_json::json!({"timer_revision":revision}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::MediaControl {
            version,
            revision,
            layer,
            transport,
        } => {
            match room
                .scenes
                .as_ref()
                .ok_or("not a scene programme")
                .and_then(|s| s.transport(version, revision, layer, transport))
            {
                Ok(revision) => serde_json::json!({"media_revision":revision}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::BackupVoice { edit } if !*stop.borrow() => {
            match live_voice::backup::command(room, edit) {
                Ok(revision) => serde_json::json!({"backup_revision":revision}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::BackupVoice { .. } => serde_json::json!({"error":"backup unavailable"}),
        Command::LiveCaptions { edit } => {
            let result = room
                .live_captions
                .as_ref()
                .filter(|_| !*stop.borrow())
                .ok_or("caption layout unavailable")
                .and_then(|c| c.queue(edit));
            match result {
                Ok(n) => serde_json::json!({"caption_revision":n}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::PictureWatch { edit } => {
            if !room.local_standby
                || room.config.session.is_none()
                || room.config.mix.is_none()
                || *stop.borrow()
            {
                return serde_json::json!({"error":"picture watch unavailable"});
            }
            match room.picture_watch.edit(edit) {
                Ok(revision) => serde_json::json!({"picture_revision":revision}),
                Err(reason) => serde_json::json!({"error":reason}),
            }
        }
        Command::SilenceWatch { edit } => {
            if !room.local_standby
                || room.config.session.is_none()
                || room.config.mix.is_none()
                || *stop.borrow()
            {
                return serde_json::json!({"error":"silence watch unavailable"});
            }
            match room.mixer.edit_silence(edit) {
                Ok(revision) => serde_json::json!({"silence_revision":revision}),
                Err(reason) => serde_json::json!({"error":reason}),
            }
        }
        Command::MixMemory { edit } => {
            if !room.local_standby
                || room.config.session.is_none()
                || room.config.mix.is_none()
                || *stop.borrow()
            {
                return serde_json::json!({"error":"local mixer unavailable"});
            }
            let result = standby_permit
                .as_ref()
                .ok_or("standby changed")
                .and_then(|p| room.mixer.memory(edit, p.revision()));
            match result {
                Ok(revision) => serde_json::json!({"memory_revision":revision}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::InputMute { edit } => {
            if !room.local_standby
                || room.config.session.is_none()
                || room.config.mix.is_none()
                || *stop.borrow()
            {
                return serde_json::json!({"error":"input mute unavailable"});
            }
            // Muting is allowed even during a cover or device change.
            let guard = room.standby.permit().ok();
            match room
                .mixer
                .input_mute(edit, guard.as_ref().map(|s| s.revision()))
            {
                Ok(()) => serde_json::json!({"input_mute_requested":true}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::DisconnectAudioInputs => serde_json::json!({"version":room.mixer.disconnect()}),
        Command::SwitchAudioInput { .. } | Command::CancelAudioInput { .. } => {
            if !room.local_standby || room.config.mix.is_none() {
                return serde_json::json!({"error":"audio switch unavailable"});
            }
            let result = match cmd {
                Command::SwitchAudioInput {
                    expected,
                    input,
                    device,
                } => room.mixer.switch_input(expected, input, device),
                Command::CancelAudioInput { expected } => room.mixer.cancel_input(expected),
                _ => unreachable!(),
            };
            match result {
                Ok(version) => serde_json::json!({"version":version}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::SetLevels { expected, levels } => {
            if room.config.mix.is_none() {
                return serde_json::json!({"error":"no local mix"});
            }
            match room.mixer.set(expected, levels) {
                Ok(version) => serde_json::json!({"version":version}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::InstantReplay { edit } => match room.recorder.replay(edit) {
            Ok(revision) => serde_json::json!({"replay_revision":revision}),
            Err(error) => serde_json::json!({"error":error}),
        },
        Command::MarkRecording { mark } => match room.recorder.bookmark(mark) {
            Ok(number) => serde_json::json!({"bookmark_queued":number}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::ScheduleRecording { edit } => {
            let result = (|| {
                if room.end_timer.is_none() || room.config.destinations.is_empty() || *stop.borrow()
                {
                    return Err("recording start unavailable");
                }
                use orange_program::end_timer::start::Edit;
                if let Edit::Arm { recording, .. } | Edit::Window { recording, .. } = &edit {
                    recording.validate(room.config.generated())?;
                    if recording.canvas.is_some_and(|c| !room.config.has_canvas(c))
                        || !room.config.accepts_recording(recording)
                    {
                        return Err("recording view changed");
                    }
                }
                room.recorder.edit_start(edit)
            })();
            match result {
                Ok(revision) => serde_json::json!({"recording_start_revision": revision}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::StartRecording {
            recording,
            expected_run,
        } => {
            let result = recording.validate(room.config.generated()).and_then(|()| {
                if room.config.session.is_none()
                    || recording.canvas.is_some_and(|c| !room.config.has_canvas(c))
                {
                    return Err("recording canvas unavailable");
                }
                if !room.config.accepts_recording(&recording) {
                    return Err("recording view changed");
                }
                room.recorder.start_if(recording, expected_run)
            });
            match result {
                Ok(()) => serde_json::json!({"started":true}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::KeepRecordingPart { edit } => match room.recorder.keep(edit) {
            Ok(()) => serde_json::json!({"kept_part":edit.part}),
            Err(error) => serde_json::json!({"error":error}),
        },
        Command::RelocateRecording { edit } => match room.recorder.relocate(edit) {
            Ok(revision) => serde_json::json!({"split_revision":revision}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::SplitRecording { edit } => match room.recorder.split(edit) {
            Ok(revision) => serde_json::json!({"split_revision":revision}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::PauseRecording {
            paused,
            expected_run,
        } => match room.recorder.pause_if(paused, expected_run) {
            Ok(()) => serde_json::json!({"paused":paused}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::SetRecordingTimer { edit } => {
            if room.end_timer.is_none() || room.config.destinations.is_empty() || *stop.borrow() {
                serde_json::json!({"error":"recording timer unavailable"})
            } else {
                match room.recorder.set_timer(edit) {
                    Ok(revision) => serde_json::json!({"recording_timer_revision":revision}),
                    Err(error) => serde_json::json!({"error":error}),
                }
            }
        }
        Command::StopRecording { expected_run } => match room.recorder.stop_if(expected_run) {
            Ok(()) => serde_json::json!({"stopping_recording":true}),
            Err(error) => serde_json::json!({"error":error}),
        },
        Command::AdjustAutomaticDelay { revision, action } => {
            let result = room
                .scenes
                .as_ref()
                .filter(|_| room.supports_scene_controls() && !*stop.borrow())
                .zip(standby_permit.as_ref())
                .ok_or("automatic take unavailable")
                .and_then(|(s, permit)| s.adjust_delay(revision, permit.revision(), action));
            match result {
                Ok(next) => serde_json::json!({"schedule_revision":next}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::AutomaticScene { revision, take_now } => {
            let permit = room.standby.permit().ok();
            let outcome = room
                .scenes
                .as_ref()
                .filter(|_| room.supports_scene_controls() && !*stop.borrow())
                .ok_or("automatic take unavailable")
                .and_then(|s| {
                    s.control_auto(revision, take_now, permit.as_ref().map(|p| p.revision()))
                });
            match outcome {
                Ok(()) => serde_json::json!({"schedule_revision":revision}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::MuteNarration { run } => {
            match room
                .scenes
                .as_ref()
                .filter(|_| room.cards.is_some())
                .ok_or("playlist unavailable")
                .and_then(|s| s.mute_narration(Some(run)))
            {
                Ok(()) => serde_json::json!({"muted":true}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::HideSceneCard { run, version } => {
            match room
                .scenes
                .as_ref()
                .filter(|_| room.cards.is_some())
                .ok_or("playlist unavailable")
                .and_then(|s| s.dismiss_card(run, version))
            {
                Ok(()) => serde_json::json!({"dismissed":true}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::EditPlaylist {
            run,
            revision,
            operation,
        } => {
            let permit = room.standby.permit().ok();
            match room
                .scenes
                .as_ref()
                .filter(|_| room.supports_scene_controls() && !*stop.borrow())
                .ok_or("playlist unavailable")
                .and_then(|s| {
                    s.control_playlist(
                        run,
                        revision,
                        operation,
                        permit.as_ref().map(|p| p.revision()),
                    )
                }) {
                Ok(()) => serde_json::json!({"playlist_run":run}),
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::StartPlaylist { .. }
        | Command::ArmScene { .. }
        | Command::PreloadScene { .. }
        | Command::ReleasePreload { .. }
        | Command::TakeScene {
            mix_recall: Some(_),
            ..
        }
        | Command::TakeScene {
            preload: Some(_), ..
        } => serde_json::json!({"error":"local control required"}),
        Command::TakeScene {
            preload: None,
            mix_recall: None,
            expected,
            mut scene,
            transition,
            captures,
        } => {
            match room
                .scenes
                .as_ref()
                .ok_or("not a scene programme")
                .and_then(|s| {
                    scene.bind(captures)?;
                    s.request(expected, scene, transition)
                }) {
                Ok(version) => serde_json::json!({"accepted":version}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::ProgrammeStill { .. } | Command::MonitorFeed { .. } => {
            serde_json::json!({"error":"use authenticated session management"})
        }
        Command::ViewerCheck { .. } => {
            serde_json::json!({"error":"use authenticated session management"})
        }
        Command::TakeDraft {
            generation,
            comment,
        } => {
            let result = check_comment(room, comment).and_then(|()| {
                let voice = room.voice.as_ref().ok_or("voice unavailable")?;
                voice.take_draft(generation, comment)
            });
            match result {
                Ok(()) => serde_json::json!({"draft_taken": generation}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::MaterialQuestion {
            request_id,
            guide,
            draft,
        } => {
            if *stop.borrow()
                || request_id.len() != 32
                || !request_id.bytes().all(|c| c.is_ascii_hexdigit())
                || room.mixer.snapshot()["question_input"]["ticket"]
                    .as_u64()
                    .is_some_and(|id| id != 0)
            {
                return serde_json::json!({"error":"material question changed"});
            }
            let result = live_voice::guided::with_presenter(
                room,
                &guide,
                standby_permit.as_ref().map(|p| p.revision()),
                host_revision,
                |v| {
                    let id = v.submit(
                        request_id,
                        live_voice::Prompt::Guided {
                            guide: guide.clone(),
                            draft,
                        },
                        false,
                    )?;
                    if v.waiting_for_approval(id)
                        && let Some(p) = &room.script
                    {
                        p.release_input_hold();
                    }
                    Ok(id)
                },
            );
            match result {
                Ok(id) => serde_json::json!({"generation":id}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::TakeMaterialDraft { generation, guide } => {
            let result = live_voice::guided::with_presenter(
                room,
                &guide,
                standby_permit.as_ref().map(|p| p.revision()),
                host_revision,
                |v| v.take_material_draft(generation, &guide),
            );
            match result {
                Ok(()) => serde_json::json!({"draft_taken":generation}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::Review {
            generation,
            text,
            guide,
        } => {
            let result = if let Some(guide) = &guide {
                if *stop.borrow() {
                    return serde_json::json!({"error":"material question changed"});
                }
                live_voice::guided::with_presenter(
                    room,
                    guide,
                    standby_permit.as_ref().map(|p| p.revision()),
                    host_revision,
                    |v| v.review(generation, text, Some(guide)),
                )
            } else {
                room.voice
                    .as_ref()
                    .ok_or("not a character programme")
                    .and_then(|v| v.review(generation, text, None))
            };
            match result {
                Ok(()) => serde_json::json!({"reviewed":generation}),
                Err(e) => serde_json::json!({"error":e}),
            }
        }
        Command::TeamMediaFade { .. }
        | Command::TeamReturnMedia { .. }
        | Command::TeamReply { .. }
        | Command::TeamProgramme { .. } => {
            serde_json::json!({"error":"supervisor required"})
        }
        Command::Script {
            request_id,
            revision,
            operation,
        } => match room
            .script
            .as_ref()
            .ok_or("no programme")
            .and_then(|p| p.command(request_id, revision, operation))
        {
            Ok(ack) => serde_json::json!({"revision":ack}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::RenewComment {
            request_id,
            number,
            generation,
            issued_ms,
        } => {
            let renewed = room.local_handoff
                && !*stop.borrow()
                && room
                    .voice
                    .as_ref()
                    .is_some_and(|v| v.renew_comment(&request_id, generation, number, issued_ms));
            serde_json::json!({"renewed":renewed})
        }
        Command::WithdrawComment { number } => {
            if let Some(v) = &room.voice {
                v.withdraw(number);
            }
            serde_json::json!({"withdrawn":number})
        }
        Command::PrepareAnswer {
            watch_ms,
            sources,
            request_id,
            comment,
        } => match room
            .voice
            .as_ref()
            .filter(|_| room.local_handoff && !*stop.borrow())
            .ok_or("no live presenter")
            .and_then(|v| {
                check_comment(room, comment)?;
                let id = v.submit_checked(
                    request_id,
                    live_voice::Prompt::Manual(comment, sources),
                    false,
                    None,
                    None,
                    watch_ms,
                )?;
                if v.waiting_for_approval(id)
                    && let Some(p) = &room.script
                {
                    p.release_input_hold();
                }
                Ok(id)
            }) {
            Ok(id) => serde_json::json!({"generation":id}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::Ask {
            watch_ms,
            sources,
            comment,
            audience,
            dictation,
            typed_at_ms,
            context_revision,
            request_id,
            model,
            question,
        } => match room
            .voice
            .as_ref()
            .ok_or("not a character programme")
            .and_then(|v| {
                if let Some(tag) = comment {
                    check_comment(room, tag)?;
                }
                if context_revision.is_some() && typed_at_ms.is_none() {
                    return Err("invalid question timing");
                }
                if typed_at_ms.is_some()
                    && (!room.local_handoff
                        || comment.is_some()
                        || dictation.is_some()
                        || sources.is_some()
                        || watch_ms.is_some())
                {
                    return Err("invalid question timing");
                }
                if sources.is_some()
                    && (!room.local_handoff
                        || comment.is_none()
                        || audience
                        || dictation.is_some()
                        || *stop.borrow())
                {
                    return Err("invalid answer sources");
                }
                let prompt = live_voice::Prompt::Ask {
                    sources,
                    model,
                    question,
                    origin: if let Some(tag) = comment {
                        live_voice::Origin::Studio(tag)
                    } else if audience {
                        live_voice::Origin::Audience
                    } else {
                        live_voice::Origin::Operator
                    },
                };
                let id = if let Some(d) = dictation {
                    if !room.local_handoff
                        || comment.is_some()
                        || standby_permit.as_deref().map(|s| s.revision())
                            != Some(d.standby_revision)
                    {
                        return Err("dictation changed");
                    }
                    let submit =
                        || v.submit_checked(request_id, prompt, false, Some(d), None, watch_ms);
                    if let Some(s) = &room.scenes {
                        s.with_host(d.scene_version, d.renderer_pid, submit)?
                    } else if question_source(room, d.scene_version, Some(d.renderer_pid)) {
                        submit()?
                    } else {
                        return Err("dictation changed");
                    }
                } else {
                    let typed = typed_at_ms.map(|submitted| live_voice::Typed {
                        submitted,
                        context_revision,
                    });
                    v.submit_checked(request_id, prompt, false, None, typed, watch_ms)?
                };
                if v.waiting_for_approval(id)
                    && let Some(p) = &room.script
                {
                    p.release_input_hold();
                }
                Ok(id)
            }) {
            Ok(id) => serde_json::json!({"generation":id}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::Speak { request_id, text } => match room
            .voice
            .as_ref()
            .ok_or("not a character programme")
            .and_then(|v| v.submit(request_id, live_voice::Prompt::Say(text), false))
        {
            Ok(id) => serde_json::json!({"generation":id}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::SkipFollowup { ticket } => match room
            .voice
            .as_ref()
            .filter(|_| room.local_handoff && !*stop.borrow())
            .ok_or("no live presenter")
            .and_then(|voice| voice.skip_followup(ticket))
        {
            Ok(()) => serde_json::json!({"skipped":true}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::PrepareFollowups {
            expected,
            enabled,
            delay_ms,
        } => match room
            .voice
            .as_ref()
            .filter(|_| room.local_handoff && !*stop.borrow())
            .ok_or("no live presenter")
            .and_then(|voice| voice.prepare_followups(expected, enabled, delay_ms))
        {
            Ok(()) => serde_json::json!({"updated":true}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::SetDialogueContext { expected, limit } => match room
            .voice
            .as_ref()
            .filter(|_| room.local_handoff && !*stop.borrow())
            .ok_or("no live presenter")
            .and_then(|voice| voice.set_context(expected, limit))
        {
            Ok(()) => serde_json::json!({"updated":true}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::ClearDialogue { expected } => match room
            .voice
            .as_ref()
            .filter(|_| room.local_handoff)
            .ok_or("no live presenter")
            .and_then(|v| v.clear_memory(expected))
        {
            Ok(()) => serde_json::json!({"cleared":true}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::FinishQuestionInput { ticket } => {
            // Cleanup is valid after a scene change or an emergency cover.
            // It only removes the interlock. Both mute locks remain set.
            let finished =
                room.local_handoff && room.local_standby && room.mixer.finish_question(ticket);
            serde_json::json!({"finished":finished})
        }
        Command::ProtectQuestion {
            scene_version,
            renderer_pid,
            generation,
            standby_revision,
            interrupt,
        } => {
            if room.config.mix.is_none()
                || room.config.session.is_none()
                || *stop.borrow()
                || standby_permit
                    .as_ref()
                    .is_none_or(|s| s.revision() != standby_revision)
                || !question_source(room, scene_version, renderer_pid)
            {
                return serde_json::json!({"error":"question input unavailable"});
            }
            let Some(voice) = &room.voice else {
                return serde_json::json!({"error":"no live presenter"});
            };
            let accepted = room.mixer.protect_question(|| {
                if interrupt {
                    voice.interrupt_for_question(generation, || {
                        if let Some(script) = &room.script {
                            script.hold();
                        }
                    })
                } else {
                    (monitor::cue_generation() == generation).then_some(generation)
                }
            });
            match accepted {
                Ok((next, ticket)) => {
                    if !interrupt {
                        voice.yield_for_question(next);
                    }
                    if interrupt && let Some(s) = &room.scenes {
                        let _ = s.mute_narration(None);
                    }
                    serde_json::json!({"interrupted":interrupt,"generation":next,"question_ticket":ticket})
                }
                Err(error) => serde_json::json!({"error":error}),
            }
        }
        Command::BeginQuestion {
            scene_version,
            renderer_pid,
            generation,
        } => {
            let Some(voice) = room.voice.as_ref().filter(|_| room.local_handoff) else {
                return serde_json::json!({"error":"no live presenter"});
            };
            if *stop.borrow() || !question_source(room, scene_version, renderer_pid) {
                return serde_json::json!({"error":"scene changed"});
            }
            match voice.interrupt_for_question(generation, || {
                if let Some(script) = &room.script {
                    script.hold();
                }
            }) {
                Some(next) => {
                    if let Some(s) = &room.scenes {
                        let _ = s.mute_narration(None);
                    }
                    serde_json::json!({"interrupted":true,"generation":next})
                }
                None => serde_json::json!({"error":"cue changed"}),
            }
        }
        Command::Interrupt => {
            if let Some(v) = &room.voice {
                if let Some(script) = &room.script {
                    script.hold();
                }
                if let Some(s) = &room.scenes {
                    let _ = s.mute_narration(None);
                }
                let generation = v.interrupt();
                serde_json::json!({"interrupted":true,"generation":generation})
            } else {
                serde_json::json!({"error":"not a character programme"})
            }
        }
        Command::RoomMonitor {
            room_id,
            picture_policy,
            health,
        } => {
            if independent()
                || supervisor::has_lease()
                || room.config.preview_only()
                || *stop.borrow()
            {
                serde_json::json!({"error":"room monitor unavailable"})
            } else {
                room_monitor::snapshot(room, room_id, picture_policy, health)
                    .unwrap_or_else(|| serde_json::json!({"error":"room monitor unavailable"}))
            }
        }
        Command::Snapshot {
            preview,
            canvas,
            compare,
        } => match &room.publication {
            Some(controller) => controller.snapshot(|| snapshot(room, preview, canvas, compare)),
            None => snapshot(room, preview, canvas, compare),
        },
        Command::SchedulePublication {
            expected,
            targets,
            permit,
            at,
            until,
        } => match &room.publication {
            Some(controller) if !*stop.borrow() => controller
                .schedule(room, expected, targets, permit, at, until)
                .unwrap_or_else(|error| serde_json::json!({"error":error})),
            _ => serde_json::json!({"error":"publication unavailable"}),
        },
        Command::RetimePublication {
            expected,
            schedule,
            previous,
            until,
            permit,
        } => match &room.publication {
            Some(controller) if !*stop.borrow() => controller
                .retime(room, expected, schedule, previous, until, permit)
                .unwrap_or_else(|error| serde_json::json!({"error":error})),
            _ => serde_json::json!({"error":"publication unavailable"}),
        },
        Command::CancelPublication {
            expected,
            schedule,
            stop_now,
        } => match &room.publication {
            Some(controller) if !*stop.borrow() => controller
                .cancel_schedule(room, expected, schedule, stop_now)
                .unwrap_or_else(|error| serde_json::json!({"error":error})),
            _ => serde_json::json!({"error":"publication unavailable"}),
        },
        Command::PublishSelection {
            expected,
            targets,
            permit,
        } => match &room.publication {
            Some(controller) if !*stop.borrow() => controller
                .apply(room, expected, targets, permit)
                .unwrap_or_else(|error| serde_json::json!({"error":error})),
            _ => serde_json::json!({"error":"publication unavailable"}),
        },
        Command::SetEndTimer { edit } => match &room.end_timer {
            Some(timer) if !*stop.borrow() => match timer.edit(edit) {
                Ok(version) => serde_json::json!({"timer_revision":version}),
                Err(error) => serde_json::json!({"error":error}),
            },
            _ => serde_json::json!({"error":"end timer unavailable"}),
        },
        Command::Shutdown => {
            stop.send_replace(true);
            serde_json::json!({"stopping":true})
        }
        Command::ReconnectOutput { id, connection } => {
            if room.local_reconnect
                && !*stop.borrow()
                && let Some(index) = room.config.destinations.iter().position(|d| d.id == id)
                && room.switches[index].reconnect(connection)
            {
                serde_json::json!({"reconnecting":connection})
            } else {
                serde_json::json!({"error":"reconnect changed"})
            }
        }
        Command::RetryOutput { id, expected } => {
            if let Some(index) = room.config.destinations.iter().position(|d| d.id == id)
                && room.switches[index].retry(expected)
            {
                serde_json::json!({"retry_accepted":expected})
            } else {
                serde_json::json!({"error":"retry changed"})
            }
        }
        Command::SetEnabled { id, enabled } => {
            if room.publication.is_some() {
                return serde_json::json!({"error":"publication review required"});
            }
            let Some(i) = room.config.destinations.iter().position(|d| d.id == id) else {
                return serde_json::json!({"error":"unknown destination ID"});
            };
            room.switches[i].set(enabled);
            let event = serde_json::json!({"destination":id,"enabled":enabled});
            monitor::report(event.clone());
            event
        }
    }
}

async fn management(
    mut socket: TcpStream,
    room: Arc<Room>,
    background: Option<Arc<background::Service>>,
    stop: watch::Sender<bool>,
) -> io::Result<()> {
    let mut buf = Vec::new();
    const SCENE_COMMAND_LIMIT: u64 = 64 * 1024;
    const MAX_CONTROL: u64 = orange_program::scene::playlist::MAX_COMMAND;
    let count = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        BufReader::new((&mut socket).take(MAX_CONTROL + 1)).read_until(b'\n', &mut buf),
    )
    .await??;
    if count > MAX_CONTROL as usize || buf.last() != Some(&b'\n') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut value: serde_json::Value =
        serde_json::from_slice(&buf).map_err(|_| io::ErrorKind::InvalidInput)?;
    let object = value.as_object_mut().ok_or(io::ErrorKind::InvalidInput)?;
    let token = object
        .remove("token")
        .ok_or(io::ErrorKind::PermissionDenied)?;
    if token.as_str().is_none() || token.as_str() != room.config.control_token.as_deref() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let large = match object.get("command").and_then(|v| v.as_str()) {
        Some("start_playlist") => room.supports_scene_controls(),
        Some("backup_voice") => {
            room.local_handoff
                && room.local_standby
                && count <= orange_program::backup_voice::MAX_COMMAND
        }
        _ => false,
    };
    if count > SCENE_COMMAND_LIMIT as usize && !large {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let expected = object.remove("session_id");
    if let Some(op @ ("keep_studio" | "resume_studio")) =
        object.get("command").and_then(serde_json::Value::as_str)
    {
        let session = expected
            .as_ref()
            .and_then(serde_json::Value::as_str)
            .ok_or(io::ErrorKind::PermissionDenied)?
            .to_owned();
        let keep = if op == "keep_studio" {
            Some(
                object
                    .get("host_enabled")
                    .and_then(serde_json::Value::as_bool)
                    .ok_or(io::ErrorKind::InvalidInput)?,
            )
        } else {
            None
        };
        let service = background.ok_or(io::ErrorKind::PermissionDenied)?;
        let response = tokio::task::spawn_blocking(move || {
            let reply = service.handle(&room.config, &session, keep)?;
            if keep.is_some()
                && let Some(cards) = &room.cards
            {
                if let Some(controller) = &room.publication {
                    controller.detach_cards(cards);
                } else {
                    let _ = cards.detach();
                }
            }
            if keep.is_some()
                && let Some(s) = &room.scenes
            {
                s.release_preload(None);
                s.detach_cards();
            }
            Ok::<_, &'static str>(reply)
        })
        .await
        .map_err(io::Error::other)?
        .unwrap_or_else(|reason| serde_json::json!({"error":reason}));
        socket.write_all(format!("{response}\n").as_bytes()).await?;
        return Ok(());
    }
    let host_revision = match object.remove("host_revision") {
        None => 0,
        Some(n) => n.as_u64().ok_or(io::ErrorKind::InvalidInput)?,
    };
    let cmd = serde_json::from_value(value).map_err(|_| io::ErrorKind::InvalidInput)?;
    if count > 8192
        && !matches!(
            cmd,
            Command::StartPlaylist { .. }
                | Command::ScheduleRecording { .. }
                | Command::BackupVoice { .. }
                | Command::TakeScene { .. }
                | Command::PreloadScene { .. }
                | Command::ArmScene { .. }
                | Command::ReplaceBackup { .. }
        )
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if !matches!(cmd, Command::Snapshot { compare: None, .. })
        && let Some(spec) = &room.config.session
        && expected.as_ref().and_then(serde_json::Value::as_str) != Some(spec.id.as_str())
    {
        socket.write_all(b"{\"error\":\"stale session\"}\n").await?;
        return Ok(());
    }
    if let Command::ProgrammeStill { request } = cmd {
        return listen::still::serve(socket, &room, request, &stop).await;
    }
    if let Command::MonitorFeed { canvas, tap } = cmd {
        use orange_program::monitor_feed::Tap;
        if let Some(spec) = &room.config.session
            && room.config.has_canvas(canvas)
        {
            let allowed = match tap {
                Tap::Monitor => true,
                Tap::Stream => {
                    room.local_standby
                        && room
                            .config
                            .destinations
                            .iter()
                            .any(|d| d.canvas.unwrap_or_default() == canvas)
                }
                Tap::Recording { .. } => {
                    room.local_standby && room.recorder.monitor_tap(canvas) == Some(tap)
                }
            };
            if !allowed {
                return socket
                    .write_all(b"{\"error\":\"monitor route unavailable\"}\n")
                    .await;
            }
            let Some(subscription) = room.mixer.monitor() else {
                return socket.write_all(b"{\"error\":\"monitor busy\"}\n").await;
            };
            return room
                .listen
                .serve(
                    socket,
                    &spec.id,
                    canvas,
                    subscription.loopback.as_deref(),
                    tap,
                    &room.recorder,
                )
                .await;
        }
        return socket
            .write_all(b"{\"error\":\"no native monitor feed\"}\n")
            .await;
    }
    let deadline = if matches!(
        cmd,
        Command::TakeScene { .. }
            | Command::ArmScene { .. }
            | Command::PreloadScene { .. }
            | Command::ReplaceBackup { .. }
    ) {
        15
    } else {
        3
    };
    tokio::time::timeout(
        std::time::Duration::from_secs(deadline),
        management_reply(socket, room, stop, cmd, host_revision),
    )
    .await?
}
async fn management_reply(
    mut socket: TcpStream,
    room: Arc<Room>,
    stop: watch::Sender<bool>,
    cmd: Command,
    host_revision: u64,
) -> io::Result<()> {
    if let Command::SceneText { edit } = cmd {
        let result = async {
            if !room.local_standby || room.config.session.is_none() || *stop.borrow() {
                return Err("scene text unavailable");
            }
            let switcher = room.scenes.as_ref().ok_or("scene text unavailable")?;
            let gate = room.standby.permit()?.revision();
            if gate != edit.target.gate {
                return Err("standby changed");
            }
            let worker = room.clone();
            let prepared = tokio::task::spawn_blocking(move || {
                worker.scenes.as_ref().unwrap().prepare_text(edit)
            })
            .await
            .map_err(|_| "scene text unavailable")??;
            let permit = room.standby.permit()?;
            if *stop.borrow() || permit.revision() != gate {
                return Err("standby changed");
            }
            switcher.enqueue_text(prepared)
        }
        .await;
        let reply = match result {
            Ok(revision) => serde_json::json!({"text_revision":revision}),
            Err(error) => serde_json::json!({"error":error}),
        };
        return socket.write_all(format!("{reply}\n").as_bytes()).await;
    }
    if let Command::ShowCard { edit } = cmd {
        let response = match cards::Controller::show(&room, edit, &stop).await {
            Ok(revision) => serde_json::json!({"card_revision":revision}),
            Err(reason) => serde_json::json!({"error":reason}),
        };
        return socket.write_all(format!("{response}\n").as_bytes()).await;
    }
    if let Command::EditCardDeck {
        id,
        expected,
        operation,
    } = cmd
    {
        let updated = room
            .cards
            .as_ref()
            .is_some_and(|c| c.edit(&id, expected, operation));
        let reply = if updated {
            serde_json::json!({"deck_updated":true})
        } else {
            serde_json::json!({"error":"card changed"})
        };
        return socket.write_all(format!("{reply}\n").as_bytes()).await;
    }
    let update = match &cmd {
        Command::HideCard { id } => Some((id, None)),
        Command::RenewCard { id, issued_ms } => Some((id, Some(*issued_ms))),
        _ => None,
    };
    if let Some((id, renew)) = update {
        let updated = room
            .cards
            .as_ref()
            .is_some_and(|cards| cards.update(id, renew));
        return socket
            .write_all(format!("{{\"card_updated\":{updated}}}\n").as_bytes())
            .await;
    }
    if let Command::ReplaceBackup { expected, backup } = cmd {
        let result = if !room.local_standby {
            Err("standby unavailable")
        } else {
            match room.standby.reserve_backup(expected) {
                Err(reason) => Err(reason),
                Ok(permit) => {
                    let profile = room.config.video.clone();
                    let (permit, staged) = tokio::task::spawn_blocking(move || {
                        let result = match backup {
                            BackupChoice::Builtin => Ok(standby::Replacement::Builtin),
                            BackupChoice::Scene { scene } => {
                                native::backup::prepare(&scene, &profile)
                                    .map(|air| standby::Replacement::Scene(Box::new(air)))
                                    .map_err(|_| "invalid standby scene")
                            }
                        };
                        (permit, result)
                    })
                    .await
                    .map_err(io::Error::other)?;
                    staged.and_then(|prepared| room.standby.replace_backup(prepared, permit))
                }
            }
        };
        let response = match result {
            Ok(revision) => serde_json::json!({"accepted":revision}),
            Err(error) => serde_json::json!({"error":error}),
        };
        return socket.write_all(format!("{response}\n").as_bytes()).await;
    }
    if let Command::ReleasePreload { slot } = cmd {
        if let Some(s) = &room.scenes {
            s.release_preload(Some(&slot));
        }
        return socket.write_all(b"{\"released\":true}\n").await;
    }
    if let Command::StartPlaylist { mut playlist } = cmd {
        let result = async {
            if !room.supports_scene_controls() || *stop.borrow() {
                return Err("playlist unavailable");
            }
            let s = room.scenes.as_ref().ok_or("not a scene programme")?;
            playlist.validate(
                room.config
                    .scene_host
                    .as_ref()
                    .and_then(|h| h.asset.content_digest().ok()),
            )?;
            playlist.rasterize(&room).await?;
            let permit = room.standby.permit()?;
            if permit.revision() != playlist.gate || *stop.borrow() {
                return Err("standby changed");
            }
            if let Some(expected) = playlist.fade_revision {
                let status = room.mixer.fade_status();
                if status.pending || status.revision != expected {
                    return Err("media fade changed");
                }
            }
            let _host_guard = playlist
                .speech_revision()
                .map(|rev| room.handoff.role_command(rev))
                .transpose()?;
            s.start_playlist(playlist)
        }
        .await;
        let response = match result {
            Ok(run) => serde_json::json!({"playlist_run":run}),
            Err(error) => serde_json::json!({"error":error}),
        };
        return socket.write_all(format!("{response}\n").as_bytes()).await;
    }
    if let Command::ArmScene {
        slot,
        mix_recall,
        plan,
        mut scene,
        captures,
    } = cmd
    {
        let run = async {
            if !room.supports_scene_controls() || *stop.borrow() {
                return Err("automatic take unavailable");
            }
            let switcher = room.scenes.as_ref().ok_or("not a scene programme")?;
            scene.bind(captures)?;
            let (reservation, assets) = {
                let permit = room.standby.permit()?;
                if permit.revision() != plan.gate {
                    return Err("standby changed");
                }
                if let Some(edit) = mix_recall {
                    if room.config.mix.is_none() {
                        return Err("linked mix unavailable");
                    }
                    room.mixer.check_take(edit, permit.revision())?;
                }
                switcher.reserve_auto(&slot, plan, &scene)?
            };
            let worker = room.clone();
            let mut ready = tokio::task::spawn_blocking(move || {
                worker.scenes.as_ref().unwrap().activate(assets)
            })
            .await
            .map_err(|_| "automatic take unavailable")??;
            let permit = room.standby.permit()?;
            if permit.revision() != plan.gate || *stop.borrow() {
                return Err("standby changed");
            }
            if let Some(edit) = mix_recall {
                room.mixer.check_take(edit, permit.revision())?;
                ready.mix_recall = Some(edit);
            }
            reservation.schedule(plan, ready)
        };
        let result = match run.await {
            Ok(r) => serde_json::json!({"armed":r}),
            Err(e) => serde_json::json!({"error":e}),
        };
        return socket.write_all(format!("{result}\n").as_bytes()).await;
    }
    if let Command::PreloadScene {
        expected,
        gate,
        slot,
        mut scene,
        captures,
    } = cmd
    {
        let frame = room.standby.frame();
        let reply = if room.supports_scene_controls()
            && !*stop.borrow()
            && frame.revision() == gate
            && let Some(switcher) = &room.scenes
        {
            switcher.expire_preload(gate);
            match room.standby.stage(frame, || {
                switcher.reserve_preload(slot.clone(), expected, gate)
            }) {
                Ok(reservation) => {
                    let worker = room.clone();
                    let loaded = tokio::task::spawn_blocking(move || {
                        scene.bind(captures)?;
                        worker.scenes.as_ref().unwrap().load_assets(scene)
                    })
                    .await
                    .map_err(io::Error::other)?;
                    match loaded.and_then(|prepared| {
                        room.standby.stage(frame, || reservation.install(prepared))
                    }) {
                        Ok(()) => serde_json::json!({"preloaded":slot}),
                        Err(e) => serde_json::json!({"error":e}),
                    }
                }
                Err(e) => serde_json::json!({"error":e}),
            }
        } else {
            serde_json::json!({"error":"standby changed"})
        };
        return socket.write_all(format!("{reply}\n").as_bytes()).await;
    }
    if let Command::TakeScene {
        preload,
        mix_recall,
        expected,
        mut scene,
        transition,
        captures,
    } = cmd
    {
        let reply = if let Some(edit) = mix_recall
            && (preload.is_none()
                || !room.supports_scene_controls()
                || room.config.mix.is_none()
                || edit.action != orange_program::mix::memory::Action::Recall
                || *stop.borrow())
        {
            serde_json::json!({"error":"linked mix unavailable"})
        } else if scene.guards_capture() && !room.local_standby && !room.config.preview_only() {
            serde_json::json!({"error":"standby unavailable"})
        } else if let Some(switcher) = &room.scenes {
            let frame = room.standby.frame();
            let worker = room.clone();
            // The cancellable part only prepares data. A timed-out load cannot
            // put a scene on air after the control request has been dropped.
            let stage = tokio::task::spawn_blocking(move || {
                scene.bind(captures)?;
                let switcher = worker.scenes.as_ref().unwrap();
                match preload {
                    Some(id) => {
                        if let Some(edit) = mix_recall
                            && (frame.active || frame.revision() != edit.gate)
                        {
                            return Err("standby changed");
                        }
                        switcher.consume_for_take(
                            &id,
                            expected,
                            frame.revision(),
                            scene,
                            transition,
                            mix_recall,
                        )
                    }
                    None => switcher.prepare(expected, scene, transition),
                }
            })
            .await
            .map_err(io::Error::other)?;
            match stage.and_then(|p| {
                room.standby.stage(frame, || {
                    if let Some(edit) = mix_recall
                        && matches!(p, scenes::Stage::Ready(_))
                    {
                        room.mixer.check_take(edit, frame.revision())?;
                    }
                    switcher.enqueue(expected, p)
                })
            }) {
                Ok(version) => serde_json::json!({"accepted":version}),
                Err(e) => serde_json::json!({"error":e}),
            }
        } else {
            serde_json::json!({"error":"not a scene programme"})
        };
        return socket.write_all(format!("{reply}\n").as_bytes()).await;
    }
    if let Command::ViewerCheck { check } = cmd {
        let reply = if let Some(spec) = room.config.session.clone() {
            tokio::task::spawn_blocking(move || {
                match user_data().and_then(|dir| {
                    orange_sessions::observe_viewer(&dir, spec.room_id, &spec.id, &check, || {
                        monitor::connection_is_sending(&check.destination, check.connection)
                    })
                }) {
                    Ok(entry) => {
                        monitor::viewed(&entry);
                        serde_json::json!({"observation":entry})
                    }
                    Err(_) => serde_json::json!({"error":"核验未保存，请刷新连接后重试"}),
                }
            })
            .await
            .map_err(io::Error::other)?
        } else {
            serde_json::json!({"error":"该场次没有持久记录"})
        };
        socket.write_all(format!("{reply}\n").as_bytes()).await?;
        return Ok(());
    }
    let shutdown = matches!(cmd, Command::Shutdown);
    if shutdown {
        // Acknowledge before stopping the listener and cancelling its in-flight handlers.
        socket.write_all(b"{\"stopping\":true}\n").await?;
        stop.send_replace(true);
    } else {
        let reply = control(cmd, &room, &stop, host_revision);
        socket.write_all(format!("{reply}\n").as_bytes()).await?;
    }
    Ok(())
}

fn line(input: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    let size = input.take(256 * 1024 + 1).read_line(&mut line)?;
    if size > 256 * 1024 {
        return Err(io::Error::other("control message too large"));
    }
    Ok((size > 0).then_some(line))
}

fn independent() -> bool {
    std::env::args_os()
        .skip(1)
        .any(|arg| arg == "--studio-output")
}

// The capture broker and mixer run without visible windows. Keep their
// scheduling latency low while serving media, without blocking system sleep.
#[cfg(target_os = "macos")]
mod realtime {
    use objc2::{
        rc::Retained,
        runtime::{NSObjectProtocol, ProtocolObject},
    };
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    pub struct Activity(Retained<ProtocolObject<dyn NSObjectProtocol>>);
    impl Activity {
        pub fn start() -> Self {
            let flags = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep
                | NSActivityOptions::LatencyCritical;
            Self(
                NSProcessInfo::processInfo().beginActivityWithOptions_reason(
                    flags,
                    &NSString::from_str("Real-time Orange Streaming audio and video"),
                ),
            )
        }
    }
    impl Drop for Activity {
        fn drop(&mut self) {
            // SAFETY: this is the exact token returned for this activity.
            unsafe {
                NSProcessInfo::processInfo().endActivity(&self.0);
            }
        }
    }
}
fn user_data() -> orange_sessions::Result<std::path::PathBuf> {
    let root = orange_sessions::user_data()?;
    Ok(if independent() {
        root.join("SceneStudio")
    } else {
        root
    })
}
fn main() -> io::Result<()> {
    let result = run_app();
    if let Err(problem) =
        orange_capture::wait_for_capture_shutdown(std::time::Duration::from_secs(3))
    {
        eprintln!("{problem}");
    }
    result
}

fn run_app() -> io::Result<()> {
    #[cfg(target_os = "macos")]
    if std::env::args().nth(1).as_deref() == Some("--voices") {
        let voices = apple_speech::installed().map_err(io::Error::other)?;
        println!("{}", serde_json::to_string(&voices)?);
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--scene-protocol") {
        println!(
            "{}",
            serde_json::json!({"protocol":1,"node_capture":1,"lease_protocol":1,"publish_lease_ms":orange_program::team::PUBLISH_LEASE_MS,"version":env!("CARGO_PKG_VERSION")})
        );
        return Ok(());
    }
    #[cfg(any(windows, unix))]
    if let Some(mode @ ("--check-audio" | "--check-microphone")) =
        std::env::args().nth(1).as_deref()
    {
        let token = line(&mut io::stdin().lock())?.ok_or(io::ErrorKind::InvalidInput)?;
        let token = token.trim();
        if token.len() != 32 || !token.bytes().all(|n| n.is_ascii_hexdigit()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(target_os = "macos")]
        let _activity = realtime::Activity::start();
        if mode == "--check-microphone" {
            return mixer::diagnose_microphone(token);
        }
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(mixer::diagnose(token));
    }
    #[cfg(any(windows, unix))]
    if std::env::args().nth(1).as_deref() == Some("--capture-source") {
        let raw = line(&mut io::stdin().lock())?.ok_or(io::ErrorKind::InvalidInput)?;
        #[cfg(target_os = "macos")]
        let _activity = realtime::Activity::start();
        return tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(orange_capture::shared::serve(&raw));
    }
    worker()
}
#[tokio::main]
async fn worker() -> io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--encoders") {
        let choices = encode::encoders().map_err(|_| io::Error::other("无法枚举视频编码器"))?;
        println!("{}", serde_json::to_string(&choices)?);
        return Ok(());
    }
    let raw = line(&mut io::stdin().lock())?
        .ok_or(io::Error::other("expected configuration on stdin"))?;
    let supervised = std::env::args().nth(1).as_deref() == Some("--supervised");
    let invalid = |_| io::Error::other("invalid worker configuration");
    let raw = raw.trim_start_matches('\u{feff}');
    if std::env::args().nth(1).as_deref() == Some("--preflight") {
        let report = preflight::inspect(raw);
        println!("{}", serde_json::to_string(&report)?);
        return Ok(());
    }
    let (mut config, lease) = if supervised {
        let first: supervisor::Initial = serde_json::from_str(raw).map_err(invalid)?;
        if first.lease_protocol.is_some_and(|n| n != 1) {
            return Err(io::Error::other("incompatible publishing lease"));
        }
        (
            first.config,
            Some(supervisor::watchdog(first.lease_until_ms)?),
        )
    } else {
        (serde_json::from_str::<Config>(raw).map_err(invalid)?, None)
    };
    config.validate().map_err(io::Error::other)?;
    if config.defer_publish && (supervised || !independent()) {
        return Err(io::Error::other(
            "deferred publication requires studio control",
        ));
    }
    if supervised && config.end_after_secs.is_some() {
        return Err(io::Error::other("local end timer requires desktop control"));
    }
    if supervised && config.opening_inputs.active() {
        return Err(io::Error::other(
            "opening input protection requires desktop control",
        ));
    }
    if supervised && config.local_backup.is_some() {
        return Err(io::Error::other("local standby requires desktop control"));
    }
    if !supervised && config.team_programme().is_some() {
        return Err(io::Error::other("team programme requires a supervisor"));
    }
    if !supervised && config.team_switch.is_some() {
        return Err(io::Error::other("scene control requires supervisor"));
    }
    let granted = supervised
        && std::env::args().nth(2).as_deref() == Some("--node-capture")
        && config.team_switch.as_ref().is_some_and(|s| s.start_covered);
    if !config.captures.is_empty() && ((supervised && !granted) || config.scene.is_none()) {
        return Err(io::Error::other("capture requires a local scene"));
    }
    if let Some(scene) = config.scene.as_mut() {
        scene
            .bind(std::mem::take(&mut config.captures))
            .map_err(io::Error::other)?;
    }
    if supervised && (config.recording.is_some() || config.mix.is_some()) {
        return Err(io::Error::other(
            "local recording and capture require a desktop worker",
        ));
    }
    #[cfg(target_os = "macos")]
    let _activity = config.generated().then(realtime::Activity::start);
    let listener = TcpListener::bind(config.listen).await?;
    let admin = if config.control_token.is_some() {
        Some(
            TcpListener::bind(
                config
                    .control_listen
                    .unwrap_or_else(|| "127.0.0.1:0".parse().unwrap()),
            )
            .await?,
        )
    } else {
        None
    };
    let control_addr = admin.as_ref().map(TcpListener::local_addr).transpose()?;
    let (_publishers, _profile);
    let mut history = if let Some(spec) = &config.session {
        _profile = orange_sessions::profile::access(
            &orange_sessions::user_data().map_err(io::Error::other)?,
            false,
        )
        .map_err(io::Error::other)?;
        let mut targets = Vec::new();
        for d in &config.destinations {
            let url = d.url().map_err(io::Error::other)?;
            let mut target = orange_sessions::Target::new(
                d.id.clone(),
                url.host_str().unwrap_or_default().into(),
                url.as_str(),
                &d.stream_key,
            );
            target.canvas = config.generated().then(|| d.canvas.unwrap_or_default());
            target.platform = d.platform;
            target.ca_sha256 = d
                .trust_anchor
                .as_ref()
                .map(|a| a.fingerprint())
                .transpose()
                .map_err(io::Error::other)?;
            targets.push(target);
        }
        _publishers = orange_sessions::reserve_outputs(
            &orange_sessions::user_data().map_err(io::Error::other)?,
            &targets,
        )
        .map_err(io::Error::other)?;
        Some(
            orange_sessions::Journal::begin_programme(
                &user_data().map_err(io::Error::other)?,
                spec,
                config.mode(),
                config.host().map_or("", |s| s.opening.as_str()),
                config
                    .host()
                    .map(|s| &s.rundown)
                    .unwrap_or(&orange_program::rundown::Rundown::default()),
                &targets,
            )
            .map_err(io::Error::other)?,
        )
    } else {
        None
    };
    monitor::init(
        config.destinations.iter().map(|d| d.id.as_str()),
        config.session.as_ref().map(|s| s.id.clone()),
        history.as_ref().map(|s| s.reporter()),
        !config.defer_publish,
    );
    let switches = config
        .destinations
        .iter()
        .map(|_| {
            let switch = output::Switch::default();
            if config.defer_publish {
                switch.set(false);
            }
            switch
        })
        .collect();
    let publication = config.defer_publish.then(|| {
        monitor::report(serde_json::json!({"studio_publication":"armed"}));
        publication::Controller::default()
    });
    let (script, voice) = if let Some(source) = config.speaking_host() {
        let profile = source
            .rundown
            .presenters
            .get(source.asset.content_digest().map_err(io::Error::other)?)
            .cloned()
            .unwrap_or_default();
        (
            playout::Player::new(
                &source.opening,
                &source.rundown,
                profile.voice.clone(),
                source.team_programme == Some(orange_program::team::programme::Start::AwaitSegment),
            ),
            Some(live_voice::Voice::start(
                source.name.clone(),
                std::time::Duration::from_secs(u64::from(source.rundown.insert_wait_secs)),
                source.rundown.materials.clone(),
                source.rundown.review_answers,
                profile,
                source.model_threads,
            )?),
        )
    } else {
        (None, None)
    };
    let recorder = Arc::new(recording::Recorder::new(
        history.as_ref().map(|s| s.reporter()),
    ));
    if let Some(spec) = config.recording.clone() {
        recorder.start(spec).map_err(io::Error::other)?;
    }
    let room = Arc::new(Room {
        live_captions: config
            .speaking_host()
            .filter(|host| {
                !supervised
                    && !config.preview_only()
                    && config.control_token.is_some()
                    && config.session.is_some()
                    && host.rundown.show_captions
            })
            .map(|host| {
                caption_control::Controller::new(
                    host.rundown.caption_layout,
                    history.as_ref().map(|h| h.reporter()),
                )
            }),
        gestures: Default::default(),
        cards: (!supervised
            && config.session.is_some()
            && config.scene.is_some()
            && !config.preview_only()
            && config.control_token.is_some())
        .then(|| cards::Controller::for_local_session(independent())),
        end_timer: history
            .as_ref()
            .filter(|_| !supervised && !config.preview_only() && config.control_token.is_some())
            .map(|journal| end_timer::Timer::new(journal.reporter(), config.end_after_secs)),
        local_reconnect: !supervised
            && config.session.is_some()
            && config.control_token.is_some()
            && !config.preview_only(),
        local_standby: !supervised
            && config.session.is_some()
            && config.generated()
            && !config.preview_only(),
        standby: Default::default(),
        local_handoff: !supervised
            && voice.is_some()
            && !config.preview_only()
            && config.session.is_some(),
        handoff: handoff::Handoff::default(),
        picture_watch: native::picture::Watch::new(&config, history.as_ref().map(|s| s.reporter())),
        mixer: mixer::Mixer::new(config.mix.as_ref())
            .in_scope(config.control_token.as_deref())
            .with_history(history.as_ref().map(|s| s.reporter())),
        recorder,
        scenes: config.scene.as_ref().map(|_| {
            scenes::Switcher::new(&config).with_history(history.as_ref().map(|j| j.reporter()))
        }),
        listen: listen::Hub::new(),
        script,
        voice,
        config,
        switches,
        publication,
        publisher: Semaphore::new(1),
    });
    // Install the mute before any mixer, control or output task can run.
    if let Some(input) = room.config.opening_inputs.mute() {
        room.mixer
            .input_mute(orange_program::mix::input_mute::Edit::Mute { input }, None)
            .map_err(io::Error::other)?;
    }
    rehearsal::bind(&room);
    let background = if independent()
        && !supervised
        && room.config.session.is_some()
        && !room.config.preview_only()
        && let Some(addr) = control_addr
    {
        Some(Arc::new(background::Service::new(
            user_data().map_err(io::Error::other)?,
            addr,
            listener.local_addr()?,
        )))
    } else {
        None
    };
    let owner = background.clone();
    let controls = Arc::clone(&room);
    let (stop, mut stopped) = watch::channel(false);
    // Independent output requires an explicit background handoff to survive EOF.
    let keepalive = stop.clone();
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(Some(message)) = line(&mut input) {
            if let Some(lease) = &lease
                && let Ok(renew) = serde_json::from_str::<supervisor::Renew>(&message)
            {
                supervisor::renew(lease, renew);
                continue;
            }
            if supervised
                && let Ok(stop_answer) =
                    serde_json::from_str::<orange_program::team::answers::Withdrawal>(&message)
            {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64;
                if stop_answer.current(now)
                    && !*stop.borrow()
                    && let Some(voice) = &controls.voice
                {
                    voice.withdraw_team(stop_answer.withdraw_team_answer);
                }
                continue;
            }
            if supervised && let Ok(msg) = serde_json::from_str::<OperatorCommand>(&message) {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                if now < u128::from(msg.valid_until_ms)
                    && let Command::SetStandby {
                        expected,
                        active,
                        scene_version: None,
                    } = &msg.operator_command
                    && controls
                        .standby
                        .team_change(*expected, *active, msg.receipt, || {
                            if *active {
                                if let Some(voice) = &controls.voice {
                                    voice.cancel();
                                }
                            } else if controls.config.scene_host.is_some()
                                && !controls.scenes.as_ref().is_some_and(|s| s.host_ready())
                            {
                                return false;
                            }
                            true
                        })
                {
                    // The periodic status carries the receipt only after all
                    // output variants have submitted the requested frame.
                    continue;
                }
                if let Command::TeamReply { text } = msg.operator_command {
                    let accepted = now < u128::from(msg.valid_until_ms)
                        && msg.receipt > 0
                        && !*stop.borrow()
                        && controls.standby.permit().is_ok_and(|_cover| {
                            controls.handoff.role_command(0).is_ok_and(|_role| {
                                monitor::accepts_native_cues()
                                    && controls.scenes.as_ref().is_none_or(|s| s.host_ready())
                                    && controls.voice.as_ref().is_some_and(|v| {
                                        v.submit(
                                            format!("team-{}", msg.receipt),
                                            live_voice::Prompt::TeamReply {
                                                receipt: msg.receipt,
                                                text,
                                            },
                                            false,
                                        )
                                        .is_ok()
                                    })
                            })
                        });
                    monitor::report(
                        serde_json::json!({"operator_ack":{"id":msg.receipt,"accepted":accepted}}),
                    );
                    continue;
                }
                if let Command::TeamReturnMedia { edit } = msg.operator_command {
                    let request = standby::MediaReturn {
                        id: msg.receipt,
                        edit,
                        expires: msg.valid_until_ms,
                    };
                    if !*stop.borrow()
                        && controls.config.team_switch.is_some()
                        && supervisor::allows_command(msg.valid_until_ms)
                        && controls.standby.team_return(request, || {
                            controls.mixer.team_level().is_some_and(|r| {
                                !r.pending
                                    && r.revision == edit.revision
                                    && r.scene_revision == edit.scene_revision
                                    && r.remaining_ms == 0
                            })
                        })
                    {
                        continue;
                    }
                    monitor::report(
                        serde_json::json!({"operator_ack":{"id":msg.receipt,"accepted":false}}),
                    );
                    continue;
                }
                if let Command::TeamMediaFade { edit } = msg.operator_command {
                    let accepted = msg.receipt > 0
                        && !*stop.borrow()
                        && controls.config.team_switch.is_some()
                        && controls
                            .config
                            .scene
                            .as_ref()
                            .is_some_and(|s| s.tone || s.clips().next().is_some())
                        && supervisor::allows_command(msg.valid_until_ms)
                        && controls
                            .standby
                            .programme_permit(Some(edit.scene_revision))
                            .is_ok_and(|_permit| {
                                controls
                                    .mixer
                                    .team_fade(msg.receipt, edit, msg.valid_until_ms)
                            });
                    if !accepted {
                        monitor::report(
                            serde_json::json!({"operator_ack":{"id":msg.receipt,"accepted":false}}),
                        );
                    }
                    continue;
                }
                if let Command::TeamProgramme {
                    expected,
                    scene_revision,
                    operation,
                } = msg.operator_command
                {
                    let accepted = now < u128::from(msg.valid_until_ms)
                        && msg.receipt > 0
                        && controls.config.team_programme().is_some()
                        && controls
                            .standby
                            .programme_permit(scene_revision)
                            .is_ok_and(|_guard| {
                                controls
                                    .script
                                    .as_ref()
                                    .is_some_and(|p| p.team_command(expected, operation))
                            });
                    monitor::report(
                        serde_json::json!({"operator_ack":{"id":msg.receipt,"accepted":accepted}}),
                    );
                    continue;
                }
                let fresh = now < u128::from(msg.valid_until_ms)
                    && matches!(
                        msg.operator_command,
                        Command::RetryOutput { .. }
                            | Command::Ask { .. }
                            | Command::PresenterGesture { .. }
                            | Command::Speak { .. }
                            | Command::Review { .. }
                            | Command::Interrupt
                    );
                let accepted = fresh
                    && control(msg.operator_command, &controls, &stop, 0)
                        .get("error")
                        .is_none();
                monitor::report(
                    serde_json::json!({"operator_ack":{"id":msg.receipt,"accepted":accepted}}),
                );
                continue;
            }
            match serde_json::from_str(&message) {
                Ok(cmd) => {
                    let _ = control(cmd, &controls, &stop, 0);
                }
                Err(_) => eprintln!("invalid worker command"),
            }
        }
        if controls.config.preview_only()
            || (independent() && !owner.as_ref().is_some_and(|s| s.active()))
        {
            // Default owner loss remains fail-closed. Only a confirmed
            // handoff with a registered locator can keep the show running.
            stop.send_replace(true);
        } else if supervised {
            std::process::exit(75);
        }
    });
    monitor::report(
        serde_json::json!({"listening":listener.local_addr()?.to_string(),"control":control_addr}),
    );
    let metered = supervised && room.config.generated();
    let mut resources = (history.is_some() || metered)
        .then(|| resources::Sampler::new(history.as_ref().map(|h| h.reporter())));
    let mut sample_clock = tokio::time::interval(std::time::Duration::from_secs(5));
    sample_clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    if metered {
        meter::init(
            room.config.destinations.iter().map(|d| d.id.as_str()),
            room.config.video.rate,
        );
    }
    let usage_task = metered.then(|| {
        let live = room.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                meter::publish(false, &live);
            }
        })
    });
    let loader = room
        .supports_scene_controls()
        .then(|| tokio::spawn(scenes::playlist::load(room.clone(), stopped.clone())));
    let mut clients = JoinSet::new();
    let mut upstreams = JoinSet::new();
    let native_session = if room.config.generated() {
        monitor::report(serde_json::json!({"mode":room.config.mode(),"source":"preparing"}));
        Some(tokio::spawn(native::run(
            Arc::clone(&room),
            stopped.clone(),
        )))
    } else {
        None
    };
    let slots = Arc::new(Semaphore::new(8));
    let admin_slots = Arc::new(Semaphore::new(8));
    let mut publication_tick = tokio::time::interval(std::time::Duration::from_millis(100));
    publication_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut health = tokio::time::interval(std::time::Duration::from_secs(1));
    let reason = loop {
        tokio::select! {
            _ = sample_clock.tick(), if resources.is_some() => {
                if let Some(r) = &mut resources { r.sample(); }
            }
            _ = publication_tick.tick(), if room.publication.is_some() => {
                if let Some(controller)=&room.publication{controller.tick(&room,&stopped);}
            }
            _ = health.tick(), if background.is_some() => {
                if let Some(s)=&room.scenes{s.expire_preload(room.standby.frame().revision());}
                // No desktop may be polling a detached show. Do not leave
                // capture devices open after the sole output has failed.
                if background.as_ref().is_some_and(|s|s.active()) &&
                    (native_session.as_ref().is_some_and(|job|job.is_finished()) ||
                    room.config.destinations.is_empty() && room.recorder.status()["state"]=="failed"){
                    break "worker_error";
                }
            }
            clean = async {
                match &room.scenes {
                    Some(scenes) => scenes.playlist_stop.wait().await,
                    None => std::future::pending::<bool>().await,
                }
            } => {
                if !clean || room.recorder.status()["state"]=="failed" {break "worker_error";}
                break "playlist_stop";
            }
            _ = room.recorder.wait_for_start(), if room.end_timer.is_some() && !room.config.destinations.is_empty() => {
                if !*stopped.borrow() && !native_session.as_ref().is_some_and(|job| job.is_finished())
                    && !room.end_timer.as_ref().is_some_and(|t| t.snapshot().remaining_ms == Some(0)) {
                    room.recorder.start_due();
                } else {
                    room.recorder.end_start();
                }
            }
            _ = room.recorder.wait_for_timer(), if room.end_timer.is_some() && !room.config.destinations.is_empty() => {}
            _ = end_timer::Timer::wait(room.end_timer.as_ref()) => {
                if native_session.as_ref().is_some_and(|job|job.is_finished()) || room.recorder.status()["state"]=="failed" {
                    break "worker_error";
                }
                break "timer_stop";
            }
            _ = stopped.changed() => break "operator_stop",
            _ = tokio::signal::ctrl_c() => break "process_stop",
            Some(_) = clients.join_next() => (),
            Some(_) = upstreams.join_next() => (),
            accepted = async {
                match &admin {
                    Some(listener)=>listener.accept().await,
                    None=>std::future::pending().await,
                }
            } => {
                let Ok((socket,_)) = accepted else{break "listener_error";};
                if let Ok(slot)=Arc::clone(&admin_slots).try_acquire_owned() {
                    let room=Arc::clone(&room);
                    let stop=keepalive.clone();
                    let service=background.clone();
                    clients.spawn(async move {
                        let _slot=slot;
                        let _=management(socket,room,service,stop).await;
                    });
                }
            }
            conn = listener.accept() => {
                let Ok((socket,_)) = conn else{break "listener_error";};
                if native_session.is_some(){drop(socket);continue;}
                if let Ok(slot) = Arc::clone(&slots).try_acquire_owned() {
                    let room = Arc::clone(&room);
                    let end=stopped.clone();
                    upstreams.spawn(async move {
                        let _slot = slot;
                        let result = ingest::receive(socket,room,end).await;
                        monitor::report(serde_json::json!({"ingest_connection":"closed","error_kind":result.err().map(|e|format!("{:?}",e.kind()))}));
                    });
                }
            }
        }
    };
    keepalive.send_replace(true);
    if let Some(controller) = &room.publication {
        controller.finish_schedule();
    }
    if let Some(mut sampler) = resources {
        sampler.sample();
    }
    clients.shutdown().await;
    if let Some(loader) = loader {
        loader.abort();
        let _ = loader.await;
    }
    if tokio::time::timeout(std::time::Duration::from_millis(1300), async {
        while upstreams.join_next().await.is_some() {}
    })
    .await
    .is_err()
    {
        upstreams.shutdown().await;
    }
    let native_ok = match native_session {
        Some(job) => matches!(job.await, Ok(true)),
        None => true,
    };
    if let Some(scenes) = &room.scenes {
        scenes.finish_auto();
    }
    if let Some(script) = &room.script {
        script.shutdown();
    }
    let recording_ok = room.recorder.finish();
    if let Some(service) = background {
        service.close();
    }
    if let Some(journal) = history.as_mut() {
        let reason = if !native_ok
            || (independent() || matches!(reason, "timer_stop" | "playlist_stop")) && !recording_ok
        {
            "worker_error"
        } else {
            reason
        };
        journal.close(reason).map_err(io::Error::other)?;
    }
    if let Some(task) = usage_task {
        task.abort();
        meter::publish(true, &room);
    }
    if independent() && !native_ok {
        return Err(io::Error::other("native programme did not finish cleanly"));
    }
    if independent() && !recording_ok {
        return Err(io::Error::other("recording did not finish cleanly"));
    }
    Ok(())
}
