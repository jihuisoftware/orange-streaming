#!/bin/sh
# Local ad-hoc by default. Only --distribute permits use of a signing identity and an Apple upload.
set -eu
if [ "$(uname -s)" != Darwin ]; then
    echo "Run on a Mac with a native Rust toolchain." >&2
    exit 2
fi
distribute=0
if [ "${1:-}" = --distribute ]; then
    distribute=1
    shift
fi
if [ "$#" -gt 1 ] || { [ "$#" -eq 1 ] && { [ ! -f "$1" ] || [ "${1#/}" = "$1" ]; }; }; then
    echo 'Expected one absolute scene file path or no arguments' >&2
    exit 2
fi
cd "$(dirname "$0")/../.."
if [ "$distribute" = 1 ]; then
    . ./packaging/macos/distribution.sh
    check_distribution_config
fi
# Development baseline for ScreenCaptureKit and modern device discovery.
export MACOSX_DEPLOYMENT_TARGET=14.0
export CARGO_TARGET_DIR="$PWD/target/mac-native"
arch=$(uname -m)
case "$arch" in
    arm64) target=aarch64-apple-darwin ;;
    x86_64) target=x86_64-apple-darwin ;;
    *) echo "Unsupported architecture $arch" >&2; exit 2 ;;
esac
version=$(awk '/^\[workspace.package\]/{p=1;next}p && /^version = /{gsub(/"/,"",$3);print $3;exit}' Cargo.toml)
echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'
mkdir -p "$CARGO_TARGET_DIR"
export ORANGE_NATIVE_MEDIA_REPORT
ORANGE_NATIVE_MEDIA_REPORT=$(mktemp -d "$CARGO_TARGET_DIR/media.XXXXXXXX")
export ORANGE_TEST_SOUND_DESK="$ORANGE_NATIVE_MEDIA_REPORT/mixer"
# Do not schedule the shared camera timing check beside the CPU-heavy
# decoder tests. Preserve failures even when the ad-hoc build can continue.
echo 'Orange check > workspace tests' >&2
suite_ok=1
if ! RUST_TEST_THREADS=1 cargo test --locked --no-fail-fast --target "$target" -p orange-program -p orange-avatar -p orange-capture -p orange-streaming -p orange-avatar-worker -p orange-media-worker -p orange-sessions; then
    suite_ok=0
    if [ "$distribute" = 1 ]; then exit 1; fi
fi
echo 'Orange check > release build' >&2
cargo build --release --locked --target "$target" -p orange-streaming -p orange-avatar-worker -p orange-media-worker
bin="$CARGO_TARGET_DIR/$target/release"
echo 'Orange check > package layout' >&2
mkdir -p target/installer
out=$(mktemp -d "$PWD/target/installer/mac-$version-$arch.XXXXXXXX")
app="$out/Orange Streaming.app"
cp -R "$ORANGE_NATIVE_MEDIA_REPORT" "$out/media"
for report in sync movie stereo.mp3 stereo.m4a; do
    test -s "$out/media/$report.json"
done
for mixfile in result.json stream.wav recording.wav monitor.wav; do
    test -s "$out/media/mixer/$mixfile"
done
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
sed "s/VERSION_TO_REPLACE/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
for tool in orange-streaming orange-avatar-worker orange-media-worker; do
    lipo "$bin/$tool" -verify_arch "$arch"
    install -m 755 "$bin/$tool" "$app/Contents/MacOS/$tool"
done
cp docs/scene-studio.md docs/native-capture.md docs/native-media.md docs/sound-desk.md docs/studio-output.md docs/team-scenes.md "$app/Contents/Resources/"
cargo xtask notices "$target" "$app/Contents/Resources"
test -s "$app/Contents/Resources/THIRD-PARTY-NOTICES.txt"
test -s "$app/Contents/Resources/components.json"
echo 'Orange check > app signing' >&2
if [ "$distribute" = 1 ]; then
    sign_distribution
else
    codesign --force --sign - "$app/Contents/MacOS/orange-avatar-worker"
    codesign --force --sign - "$app/Contents/MacOS/orange-media-worker"
    codesign --force --sign - "$app"
fi
codesign --verify --deep --strict --verbose=2 "$app"

echo 'Orange check > profile round trip' >&2
"$app/Contents/MacOS/orange-streaming" --check-notices
ORANGE_TEST_PROFILE_EXE="$app/Contents/MacOS/orange-streaming" \
    cargo test --locked --target "$target" -p orange-streaming --test profile_package -- --ignored --nocapture

# Exercise both packaged processes and the shared Unix-domain PCM endpoint.
# The probe never enumerates, prompts for or opens a user device.
echo 'Orange check > shared audio' >&2
audio_ok=1
if ! "$app/Contents/MacOS/orange-streaming" --check-audio "$out/audio-check.json"; then
    audio_ok=0
fi
# A failure before the first mixer reply can leave no counters. Preserve
# the failed gate below, but still run the independent programme checks.
if [ -s "$out/audio-check.json" ] && plutil -extract programme json -o - "$out/audio-check.json"; then
    printf '\n'
else
    echo "Audio check did not return programme counters" >&2
    audio_ok=0
fi

# Exercise the installed application layout with no user profile, account
# or input device. Preserve a failing result, but let the separate local
# rehearsal and recording checks run before enforcing the release gate.
echo 'Orange check > synthetic programme' >&2
programme_ok=1
if ! "$app/Contents/MacOS/orange-streaming" --check-programme "$out/programme.json"; then
    programme_ok=0
    if [ -s "$out/programme.json" ]; then
        plutil -extract issue raw -o - "$out/programme.json" >&2 || true
    fi
fi
if [ ! -s "$out/programme.json" ]; then programme_ok=0; fi

# With a Windows handoff supplied, import and modify it in a clean native profile.
# Without one this just generates a local fixture; neither case asserts a round trip.
echo 'Orange check > scene exchange' >&2
export ORANGE_EXCHANGE_OUT="$out/exchange"
export ORANGE_EXCHANGE_WORKER="$app/Contents/MacOS/orange-avatar-worker"
if [ "$#" -eq 0 ]; then
    export ORANGE_EXCHANGE_STAGE=send
else
    export ORANGE_EXCHANGE_STAGE=edit
    export ORANGE_EXCHANGE_IN="$1"
fi
cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming scene_studio::tests::native_scene_exchange -- --exact --ignored --nocapture
# Optional edit of a Windows room fixture. Only the fixed test room is accepted.
if [ -n "${ORANGE_TEST_ROOM_IN:-}" ]; then
    test -f "$ORANGE_TEST_ROOM_IN"
    ORANGE_ROOM_STAGE=edit ORANGE_ROOM_IN="$ORANGE_TEST_ROOM_IN" ORANGE_ROOM_OUT="$out/edit" \
        cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming scene_studio::transfer::tests::native_room_handoff -- --exact --ignored --nocapture
    test -s "$out/edit/room.orange-room"
    test -s "$out/edit/room.json"
fi

# Verify the packaged native codecs and worker without opening real devices
# or contacting platforms. The optional RTMP listeners use loopback only.
export ORANGE_OUTPUT_TEST_HOME="$out/output"
mkdir "$ORANGE_OUTPUT_TEST_HOME"
export ORANGE_TEST_MEDIA_WORKER="$app/Contents/MacOS/orange-media-worker"
echo 'Orange check > local rehearsal' >&2
mkdir "$out/rehearsal"
ORANGE_OUTPUT_TEST_HOME="$out/rehearsal" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::only_record_then_restore_requires_a_fresh_launch -- --ignored --exact --nocapture
test -s "$out/rehearsal/only-record/result.json"
echo 'Orange check > deferred publishing' >&2
mkdir "$out/deferred"
ORANGE_OUTPUT_TEST_HOME="$out/deferred" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::deferred::record_then_select_routes_without_restarting_the_programme -- --ignored --exact --nocapture
test -s "$out/deferred/staged/verified.json"
echo 'Orange check > automatic scenes' >&2
mkdir "$out/auto-take"
ORANGE_OUTPUT_TEST_HOME="$out/auto-take" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::automatic::control_release_cover_and_dormant_presenter -- --ignored --exact --nocapture
test -s "$out/auto-take/auto-operator/verified.json"
echo 'Orange check > playlist controls' >&2
sh tools/test-support/playlist-checks.sh controls "$out/rotation" "$target"
echo 'Orange check > end timers' >&2
sh tools/test-support/timer-checks.sh local "$out/timers" "$target"
echo 'Orange check > native encoding' >&2
if ! cargo test --release --locked --target "$target" -p orange-media-worker --bin orange-media-worker encode::apple::audio::calibrate::raw_aac_timing -- --exact --ignored --nocapture; then
    suite_ok=0
    if [ "$distribute" = 1 ]; then exit 1; fi
fi
cargo test --release --locked --target "$target" -p orange-media-worker --bin orange-media-worker encode::tests::produces_avc_aac_headers_and_periodic_keyframes -- --exact --ignored --nocapture
echo 'Orange check > recordings' >&2
cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming -- production::tests::independent_local_recording production::tests::independent_owner_loss production::tests::independent_portable_assets production::tests::interrupted_studio_history_and_copy --ignored --nocapture --test-threads=1
test -s "$out/output/local/sync.json"
test -s "$out/output/interrupted/result.json"
cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::local_recording_review -- --exact --ignored --nocapture
test -s "$out/output/review/verified.json"
if [ "${ORANGE_TEST_STUDIO_SPEECH:-0}" = 1 ]; then
    if [ -n "${ORANGE_TEST_ROOM_IN:-}" ]; then
        mkdir "$out/room-playback"
        ORANGE_OUTPUT_TEST_HOME="$out/room-playback" ORANGE_ROOM_IN="$out/edit/room.orange-room" ORANGE_ROOM_EDITED=1 \
            cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::host::migrated_room_plays_only_after_explicit_binding -- --exact --ignored --nocapture
    fi
    cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::host::studio_script_handoff -- --ignored --exact --nocapture
    for actor in orange-duck studio-fox seed-san; do
        test -s "$out/output/host-script-$actor/result.json"
    done
    if [ -n "${ORANGE_TEST_NATIVE_MODEL:-}" ]; then
        cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::host::studio_review_handoff -- --ignored --exact --nocapture
        test -s "$out/output/host-ai-orange-duck/result.json"
    fi
fi
if [ "${ORANGE_TEST_STUDIO_LOOPBACK:-0}" = 1 ]; then
    test -x "$FFMPEG_BIN/ffmpeg"
    sh tools/test-support/timer-checks.sh receivers "$out/timer-receivers" "$target"
    sh tools/test-support/playlist-checks.sh receivers "$out/rotation-receivers" "$target"
    ORANGE_OUTPUT_TEST_HOME="$out/auto-take" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::automatic::dual_outputs_follow_the_programme_clock_and_real_media_end -- --ignored --exact --nocapture
    node tools/test-support/automatic-scenes.mjs "$out/auto-take" > "$out/automatic-scenes.json"
    ORANGE_OUTPUT_TEST_HOME="$out/rotation" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::rotation::two_passes_run_in_background_with_exact_media_boundaries -- --ignored --exact --nocapture
    node tools/test-support/scene-playlist.mjs "$out/rotation" > "$out/scene-playlist.json"
    mkdir "$out/restored-lists"
    ORANGE_OUTPUT_TEST_HOME="$out/restored-lists" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::rooms::restored_playlists_require_confirmation_then_follow_the_transferred_media -- --ignored --exact --nocapture
    node tools/test-support/scene-playlist.mjs "$out/restored-lists" restored > "$out/restored-playlists.json"
    cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::independent_dual_output -- --exact --ignored --nocapture --test-threads=1
    test -s "$out/output/dual/result.json"
    cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::passthrough::external_relay_reconnects_and_preserves_original_packets -- --exact --ignored --nocapture
    test -s "$out/output/passthrough/verified.json"
    mkdir "$out/background"
    ORANGE_OUTPUT_TEST_HOME="$out/background" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::background::background_continues_and_rejoins -- --exact --ignored --nocapture
    test -s "$out/background/background.flv"
    mkdir "$out/preload"
    ORANGE_OUTPUT_TEST_HOME="$out/preload" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::preload:: -- --ignored --nocapture --test-threads=1
    mkdir "$out/rooms"
    ORANGE_OUTPUT_TEST_HOME="$out/rooms" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::rooms::studio_rooms_keep_outputs_and_history_separate -- --exact --ignored --nocapture
    test -s "$out/rooms/rooms-verified.json"
    mkdir "$out/rescue" "$out/rescue-rtmp"
    ORANGE_OUTPUT_TEST_HOME="$out/rescue" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::rooms::emergency_cover_and_stop_without_opening_the_damaged_draft -- --exact --ignored --nocapture
    test -s "$out/rescue/rooms-verified.json"
    ORANGE_OUTPUT_TEST_HOME="$out/rescue-rtmp" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::passthrough::external_relay_recognizes_emergency_shutdown -- --exact --ignored --nocapture
    test -s "$out/rescue-rtmp/passthrough/verified.json"
fi
# Programme monitoring uses the packaged worker. The local renderer is
# simulated unless the silent hardware check is requested separately.
if [ "${ORANGE_TEST_STUDIO_LISTENING:-0}" = 1 ]; then
    test -x "$FFMPEG_BIN/ffmpeg"
    test -x "$FFMPEG_BIN/ffprobe"
    node tools/test-support/recording-review.mjs "$out/output/review" > "$out/recording-review.json"
    node tools/test-support/staged-output.mjs "$out/deferred" > "$out/staged-output.json"
    mkdir "$out/listening"
    ORANGE_OUTPUT_TEST_HOME="$out/listening" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::listening::session_bound_monitor_playback -- --exact --ignored --nocapture --test-threads=1
    if [ "${ORANGE_TEST_SILENT_CLOCK:-0}" = 1 ]; then
        ORANGE_OUTPUT_TEST_HOME="$out/listening" cargo test --locked --target "$target" -p orange-streaming --bin orange-streaming production::tests::listening::muted_default_endpoint_clock -- --exact --ignored --nocapture --test-threads=1
        node tools/test-support/studio-listening-report.mjs "$out/listening" "$out/listening" > "$out/listening.json"
    else
        node tools/test-support/studio-listening-report.mjs "$out/listening" > "$out/listening.json"
    fi
    test -s "$out/listening.json"
fi
# Optional loopback team service with disposable accounts and database.
if [ "${ORANGE_TEST_STUDIO_TEAM:-0}" = 1 ]; then
    node tools/test-support/team-studio.mjs "$out/team.json" "$target"
    test -s "$out/team.json"
fi
if [ "$suite_ok" != 1 ]; then
    echo "Native regression suite failed" >&2
    exit 1
fi
if [ "$programme_ok" != 1 ]; then
    echo "Synthetic programme trial failed" >&2
    exit 1
fi
if [ "$audio_ok" != 1 ]; then
    echo "Audio continuity check failed" >&2
    exit 1
fi
if [ "$distribute" = 1 ]; then
    notarize_distribution
    exit 0
fi
echo 'Orange check > archive' >&2
archive="OrangeStreaming-SceneStudio-$version-$arch.zip"
ditto -c -k --keepParent "$app" "$out/$archive"
(cd "$out" && shasum -a 256 "$archive" > "$archive.sha256")
printf 'Local ad-hoc build and native evidence: %s\n' "$out"
