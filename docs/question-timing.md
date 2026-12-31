# Timing presenter answers

The independent studio and Windows room controls show separate results for typed questions and [automatic press-to-talk questions](voice-input.md). Start a local recording with a visible presenter and a local question model. Keep the presenter audible on a programme or recording send. You can rehearse without an external destination.

## What the numbers mean

Submit a question from **本机模型问答** in the studio or **直播问答** in a room. The newest measured question appears first. Look for **文字提问** or **松键提问** and check its generation number. The last result stays visible until a new audible answer of that input type replaces it or you clear the conversation.

- **节目首音** starts at the desk submission for text, or at release for automatic speech input. It ends when the worker has submitted a block containing audible presenter speech to a local output. An encoder miss, muted role, unrelated announcer line or cancelled generation cannot supply an onset. The programme sample position uses the existing voice activity detector on the 48 kHz clock.
- **转写** is included only on automatic speech input. Text entered or corrected in the question box starts a new text measurement when you click to ask. Time spent editing beforehand is outside the measurement.
- **传递** includes the local handoff to the worker. A typed request with a missing, future or more than two seconds old submission clock can still be answered. It leaves the previous timing result unchanged. Older workers receive a normal question without the new timestamp.
- **首句生成** runs from worker admission to first synthesis preparation for a direct answer. For a reviewed answer, **生成草稿** ends when the draft is available, **等待审核** runs to worker acceptance of the approved text and **批准后启动** measures the time until synthesis starts. The middle interval includes local control and display delays. These three parts replace the combined generation and approval figure.
- **合成** runs to the first prepared audio clip. **等待播出** includes buffering, programme alignment and local encoder submission. Viewer playback and platform delay require independent measurements.

Changing [the number of prior exchanges](answer-history.md) resets both input windows. The report includes the selected limit and actual number of exchanges sent. The analyser refuses a series mixing different limits.

Each input type keeps a separate rolling window of the latest 30 direct audible answers for the same model. A model change on the next measured answer resets that input's window. P50 and P95 use nearest rank. Reviewed answers have their own timing and never add a direct sample. Below 30 direct answers, the desk shows **不足 30 轮**. The three-second target applies to warmed voice questions. A small sample, a text result or a mixed cold and warm run cannot establish that target.

The measurement adds no saved question, model name, audio or reply to the timing report. Clearing conversation memory clears both windows. Team replies, comment selections and material drafts retain their separate approval paths.

If [follow-up preparation](answer-preparation.md) is enabled, compare its separate cost with post-submission latency. The initial [idle delay](answer-preparation.md#leave-room-for-a-quick-question) is outside both preparation time and response time. A completed preparation is recorded only for a matching operator request. Review and background time stay out of direct-answer onset calculations.

## Reproduce the Windows recording trial

Use an already installed local model, a matching packaged worker and avatar worker, a Mandarin system voice, and FFmpeg. Keep the question model on loopback. The default trial runs two direct prompts and one reviewed answer per built-in presenter. Set `ORANGE_TEST_TEXT_SERIES=1` for 30 direct answers each. The trial writes local recordings and timing files to a new scratch directory.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.193-followup-delay/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_MODEL = 'gemma4:26b'
$env:ORANGE_TEST_DESK_THREADS = '12'
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --workspace --locked --bin orange-streaming -- --ignored --exact --nocapture production::tests::host::typed::operator_questions_measure_only_delivered_text_answers
```

To check the timing sums and ranks independently, run `node tools/test-support/question-timing.mjs PATH` on one presenter's `timings.json` or the speech trial's `timing.json`. The report gives each stage's P50 and P95. To explain a slow answer, use the `at_onset_p95` values from the same observed turn. Adding individual stage percentiles mixes different questions. The final reviewed answer is reported separately. The file contains one trial, so its percentiles do not describe a whole platform.

The [integration trial](../apps/desktop/src/production/tests/host/typed.rs) submits through the desktop's authenticated control channel. It verifies each stage total, review exclusion, independent rank calculations, duplicate submissions, clearing memory and non-silent recorded audio near each reported sample. It does not measure time to playback on a viewer's device.
