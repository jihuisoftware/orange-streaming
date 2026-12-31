#!/bin/sh
# Native timers do not require a decoder. Receiver cases require both FFmpeg tools.
set -eu
group=${1:?expected local or receivers}
home=${2:?expected a new disposable directory}
target=${3:-}
echo 'Orange check > worker lookup'
: "${ORANGE_TEST_MEDIA_WORKER:?expected packaged worker}"
test -x "$ORANGE_TEST_MEDIA_WORKER"
prefix=production::tests::timed::
local_cases='an_idle_external_input_expires_without_creating_a_recording
cancelling_the_live_countdown_keeps_recording_until_manual_stop
external_input_wait_and_rejoin_use_the_worker_deadline
start::scheduled_recording_ends_with_the_idle_session_without_starting
pause_and_deferred_routes_do_not_suspend_the_countdown'
receivers='window::recording_window_starts_and_seals_without_a_controller
window::recording_window_late_upstream_cannot_reopen_an_expired_run
detached_scene_seals_recording_and_both_outputs_without_a_desktop
recording::detached_recording_timer_closes_only_the_file_and_preserves_both_publishers
start::scheduled_recording_starts_while_detached_without_reconnecting
start::scheduled_recording_on_relay_waits_for_upstream_headers_after_expiry
recording::recording_deadline_while_waiting_does_not_close_the_relay_or_record_a_late_input'
case "$group" in
    local) cases=$local_cases ;;
    receivers)
        echo 'Orange check > decoder lookup'
        : "${FFMPEG_BIN:?expected directory with ffmpeg and ffprobe}"
        for tool in ffmpeg ffprobe; do
            "$FFMPEG_BIN/$tool" -version >/dev/null
        done
        cases=$receivers ;;
    *) echo "Expected local or receivers" >&2; exit 2 ;;
esac

run_tests() {
    if [ -n "$target" ]; then
        set -- --target "$target" -- "$@"
    else
        set -- -- "$@"
    fi
    cargo test --locked -p orange-streaming --bin orange-streaming "$@"
}

export LC_ALL=C
mkdir "$home"
export ORANGE_OUTPUT_TEST_HOME="$home"
echo 'Orange check > inventory'
run_tests --ignored --list "$prefix" > "$home/inventory.txt"
actual=$(sed -n "s/^$prefix\\([^ ]*\\): test.*/\\1/p" "$home/inventory.txt" | sort)
expected=$(printf '%s\n' "$local_cases" "$receivers" | sort)
if [ "$actual" != "$expected" ]; then
    echo "Timer inventory changed. Assign every ignored case to a group." >&2
    cat "$home/inventory.txt" >&2
    exit 1
fi
set --
for name in $cases; do set -- "$@" "$prefix$name"; done
echo 'Orange check > timer execution'
log="$home/tests.log"
if ! run_tests --exact --ignored --nocapture --test-threads=1 "$@" > "$log" 2>&1; then
    cat "$log" >&2
    exit 1
fi
cat "$log"
echo 'Orange check > timer reports'
grep -Fq "test result: ok. $# passed; 0 failed;" "$log"
if [ "$group" = local ]; then
    for trial in timer-cancel timed-external timed-paused; do
        test -s "$home/$trial/verified.json"
    done
    grep -Fq 'Idle scheduled recording {' "$log"
    grep -Fq 'Idle timer {' "$log"
else
    test -s "$home/timed-dual/verified.json"
    grep -Fq 'Recording deadline evidence {' "$log"
    grep -Fq 'Recording window evidence {' "$log"
    grep -Fq 'Idle recording window {' "$log"
    grep -Fq 'Recording start evidence {' "$log"
    grep -Fq 'Scheduled relay evidence {' "$log"
    grep -Fq 'Idle recording deadline {' "$log"
    node tools/test-support/end-timer.mjs "$home" --detached
fi
