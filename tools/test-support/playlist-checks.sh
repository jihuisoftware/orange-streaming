#!/bin/sh
# Run from the workspace root with a packaged worker and a fresh output path.
# Keep the default Mac package independent of Node and external decoders.
set -eu
mode=${1:-}
home=${2:?expected a new directory for playlist checks}
target=${3:-}
echo 'Orange check > worker lookup' >&2
: "${ORANGE_TEST_MEDIA_WORKER:?expected the packaged media worker}"
test -x "$ORANGE_TEST_MEDIA_WORKER"
prefix=production::tests::rotation::
controls='color_tour_requires_confirmation_and_applies_the_saved_palette_on_the_programme_clock
slide_tour_executes_all_eight_slides_only_after_confirmation
zoom_tour_executes_all_four_corner_moves_after_confirmation
operator_can_hold_advance_and_abort_without_leaking_a_late_load
a_full_list_invalidates_route_review_and_obeys_the_session_timer
finish::operator_reviews_cancels_then_ends_at_the_last_timed_hold
finish::session_timer_still_ends_a_paused_final_hold'
receivers='finish::trimmed_last_item_ends_both_senders_and_seals_the_recording
timing::scheduled_playlist_runs_two_rounds_after_studio_detaches
timing::operator_holds_survive_detachment_and_require_a_fresh_release_each_round
timing::retimed_visits_change_both_outputs_and_restore_the_next_round'
# The extended media boundary trial has its own independent packet audit.
boundaries=two_passes_run_in_background_with_exact_media_boundaries

case "$mode" in
    controls) cases=$controls ;;
    receivers)
        cases=$receivers
        echo 'Orange check > decoder lookup' >&2
        : "${FFMPEG_BIN:?expected the directory with ffmpeg and ffprobe}"
        for tool in ffmpeg ffprobe; do
            "$FFMPEG_BIN/$tool" -version >/dev/null
        done
        ;;
    *) echo 'Expected controls or receivers' >&2; exit 2 ;;
esac

run_tests() {
    if [ -n "$target" ]; then
        set -- --target "$target" -- "$@"
    else
        set -- -- "$@"
    fi
    cargo test --locked -p orange-streaming --bin orange-streaming "$@"
}

# Rust accepts a filter that matches zero tests. Reject stale names and make
# new ignored cases declare whether they need external tools before running.
export LC_ALL=C
mkdir "$home"
export ORANGE_OUTPUT_TEST_HOME="$home"
echo 'Orange check > inventory' >&2
run_tests --ignored --list "$prefix" >"$home/inventory.txt"
actual=$(sed -n "s/^$prefix\\([^ ]*\\): test.*/\\1/p" "$home/inventory.txt" | sort)
expected=$(printf '%s\n' "$controls" "$receivers" "$boundaries" | sort)
if [ "$actual" != "$expected" ]; then
    echo 'Playlist test inventory changed. Check the control and receiver groups.' >&2
    cat "$home/inventory.txt" >&2
    exit 1
fi
set --
for name in $cases; do set -- "$@" "$prefix$name"; done
log="$home/tests.log"
echo 'Orange check > playlist execution' >&2
if ! run_tests --ignored --exact --test-threads=1 --nocapture "$@" >"$log" 2>&1; then
    cat "$log" >&2
    exit 1
fi
cat "$log"
grep -Fq "test result: ok. $# passed; 0 failed;" "$log"
if [ "$mode" = controls ]; then
    echo 'Orange check > control reports' >&2
    grep -Fq 'Zoom tour evidence {' "$log"
    test -s "$home/playlist-controls/verified.json"
    test -s "$home/playlist-full/verified.json"
else
    echo 'Orange check > receiver reports' >&2
    test "$(grep -c 'Playlist end evidence {' "$log")" -eq 3
    test "$(grep -c 'Timed list evidence {' "$log")" -eq 2
    test "$(grep -c 'Operator hold evidence {' "$log")" -eq 2
    test "$(grep -c 'Retimed list evidence {' "$log")" -eq 2
fi
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    printf 'Playlist %s on %s (%s) passed %s tests.\n\n' "$mode" "$(uname -s)" "$(uname -m)" "$#" >>"$GITHUB_STEP_SUMMARY"
fi
