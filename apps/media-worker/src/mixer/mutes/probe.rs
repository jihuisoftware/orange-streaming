//! A synthetic input uses the real source service and the live mixer's
//! timed release controller. It has no device endpoint, sink or room.
use super::*;
use orange_program::mix::input_mute::{
    Outcome, TimedMicrophone,
    check::{Check, Report, Stage},
};
use std::{io, path::Path};

pub(crate) fn diagnose_microphone(token: &str) -> io::Result<()> {
    let report = exercise(token, &std::env::current_exe()?);
    println!("{}", serde_json::to_string(&report)?);
    if !report.passed() {
        return Err(io::Error::other("microphone protection check failed"));
    }
    Ok(())
}

pub(super) fn exercise(token: &str, worker: &Path) -> Report {
    Report {
        version: env!("CARGO_PKG_VERSION").into(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        checks: [check::<1920>(token, worker), check::<1600>(token, worker)],
    }
}
fn check<const N: usize>(token: &str, worker: &Path) -> Check {
    let fps = 48000 / N as u32;
    let scope = orange_capture::Scope::new(&format!("{token}-{fps}"), worker.to_owned());
    let mut row = Check {
        fps,
        ..Default::default()
    };
    let finished = crate::native::programme_runtime()
        .is_ok_and(|runtime| runtime.block_on(run::<N>(&scope, &mut row)).is_some());
    // Even an early failure must release its reader before the next rate.
    if scope
        .wait_audio_probe_released(Duration::from_secs(5))
        .is_ok()
        && finished
    {
        row.stage = Stage::Released;
    }
    row
}

fn observe(
    row: &mut Check,
    stage: Stage,
    sources: &Sources<'_>,
) -> Option<orange_capture::audio::Health> {
    let h = sources.mic.as_ref()?.as_ref().ok()?.health();
    row.stage = stage;
    row.buffered_ms = h.buffered_ms;
    row.reconnects = h.reconnects;
    row.gaps = h.gaps;
    row.space_waits = h.space_waits;
    row.space_timeouts = h.space_timeouts;
    row.max_delivery_gap_us = sources
        .mic
        .as_ref()?
        .as_ref()
        .ok()?
        .delivery_gap()
        .as_micros() as u64;
    #[cfg(test)]
    eprintln!(
        "Mic check {} {} {} {} {} {} {} {} {} {} {} {} {}",
        row.fps,
        format!("{stage:?}").to_ascii_lowercase(),
        u8::from(h.active),
        h.buffered_ms,
        h.signal_breaks,
        h.reconnects,
        h.gaps,
        h.dropped,
        h.recovery_dropped,
        row.space_waits,
        row.space_timeouts,
        row.max_late_us,
        row.max_delivery_gap_us
    );
    Some(h)
}

async fn run<const N: usize>(scope: &orange_capture::Scope, row: &mut Check) -> Option<()> {
    let mixer = Mixer::new(None);
    let mut sources = mixer.open(None);
    sources.mic = Some(Ok(orange_capture::audio::Track::probe(scope).ok()?));
    let result = trial::<N>(&mixer, &mut sources, row).await;
    // Save the final observation even if a gate fails between stages.
    // This fresh probe has no breaks or waits inherited from another show.
    let stage = row.stage;
    let final_health = observe(row, stage, &sources)?;
    row.new_breaks = final_health.signal_breaks;
    if result.is_none() {
        row.dropped = final_health.dropped;
        row.recovery_dropped = final_health.recovery_dropped;
    }
    result
}

async fn tick(clock: &mut tokio::time::Interval, row: &mut Check) {
    let scheduled = clock.tick().await;
    row.max_late_us = row.max_late_us.max(scheduled.elapsed().as_micros() as u64);
}

async fn trial<const N: usize>(
    mixer: &Mixer,
    sources: &mut Sources<'_>,
    row: &mut Check,
) -> Option<()> {
    let standby = crate::standby::Standby::default();
    let status = || mixer.state.lock().unwrap().mutes.controller.status();
    let step = |sources: &mut Sources<'_>| {
        let sample = status().through_48k;
        sources.begin();
        sources.input_release_gate(&standby, standby.frame());
        let out = sources.mix_scene(sample, &[[125; N]; 3], &[0; N]);
        [out.stream, out.recording, out.monitor].map(|bus| {
            (
                *bus.pcm.iter().min().unwrap(),
                *bus.pcm.iter().max().unwrap(),
            )
        })
    };
    let release = |capture| {
        let s = status();
        Edit::TimedMicrophone(TimedMicrophone {
            capture,
            seconds: 15,
            gate: 0,
            mix: 0,
            revision: s.revision(),
            through_48k: s.through_48k,
        })
    };
    let timed = || {
        status()
            .last
            .is_some_and(|e| e.outcome == Outcome::Timed { seconds: 15 })
    };
    let mut clock = crate::native::programme_clock::<N>();
    let background = [(125, 125); 3];
    mixer
        .input_mute(
            Edit::Mute {
                input: Input::Microphone,
            },
            None,
        )
        .ok()?;
    observe(row, Stage::Opening, sources)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let prior = loop {
        tick(&mut clock, row).await;
        if step(sources) != background {
            return None;
        }
        if let Some(capture) = Capture::current(&mixer.snapshot()["microphone"]) {
            break capture;
        }
        if Instant::now() >= deadline {
            return None;
        }
    };
    observe(row, Stage::Ready, sources)?;
    mixer.input_mute(release(prior), Some(0)).ok()?;
    tick(&mut clock, row).await;
    if step(sources) != background || !timed() {
        return None;
    }
    observe(row, Stage::Priming, sources)?;
    let audible = |peaks: [(i16, i16); 3]| peaks.into_iter().all(|(_, high)| high > 500);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        tick(&mut clock, row).await;
        let peaks = step(sources);
        if !timed() || Instant::now() >= deadline {
            return None;
        }
        if audible(peaks) {
            break;
        }
    }
    let before = observe(row, Stage::Voiced, sources)?;
    // Stall only this reader, keeping the producer and the programme
    // position intact. Resume after a real discontinuity, never on a timer.
    let deadline = Instant::now() + Duration::from_secs(3);
    while sources.mic.as_ref()?.as_ref().ok()?.health().signal_breaks == prior.signal_breaks {
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    row.cut_48k = status().through_48k;
    observe(row, Stage::Stalled, sources)?;
    // The deliberate stall ends here. Start a new live cadence rather
    // than trying to mix ticks that elapsed while this reader was paused.
    clock = crate::native::programme_clock::<N>();
    tick(&mut clock, row).await;
    let mut last_read = Instant::now();
    let protected = step(sources);
    let recovered = observe(row, Stage::Resumed, sources)?;
    row.breaks_at_block[0] = recovered.signal_breaks;
    row.background_peaks = protected.map(|(_, peak)| peak);
    row.new_breaks = recovered.signal_breaks.checked_sub(prior.signal_breaks)?;
    row.recovery_dropped = recovered
        .recovery_dropped
        .checked_sub(before.recovery_dropped)?;
    row.dropped = recovered.dropped.checked_sub(before.dropped)?;
    let event = status().last?;
    row.relocked = event.outcome == Outcome::Relocked
        && event.sample_48k == row.cut_48k
        && event.locks.microphone
        && !event.locks.system;
    if protected != background
        || !row.relocked
        || row.recovery_dropped == 0
        || row.dropped <= row.recovery_dropped
    {
        return None;
    }
    row.protected_blocks = 1;
    for block in 1..=8 {
        tick(&mut clock, row).await;
        let now = Instant::now();
        row.protected_gaps_us[block - 1] = now.duration_since(last_read).as_micros() as u64;
        last_read = now;
        let peaks = step(sources);
        row.breaks_at_block[block] = sources.mic.as_ref()?.as_ref().ok()?.health().signal_breaks;
        if peaks != background {
            return None;
        }
        row.protected_blocks += 1;
    }
    observe(row, Stage::Protected, sources)?;
    let after = Capture::current(&mixer.snapshot()["microphone"])?;
    row.same_connection = prior.instance == after.instance && prior.reconnects == after.reconnects;
    row.new_breaks = after.signal_breaks.checked_sub(prior.signal_breaks)?;
    if !row.same_connection || row.new_breaks != 1 {
        return None;
    }
    row.stale_rejected = mixer.input_mute(release(prior), Some(0)) == Err("input mute changed");
    if !row.stale_rejected {
        return None;
    }
    observe(row, Stage::Rejected, sources)?;
    mixer.input_mute(release(after), Some(0)).ok()?;
    tick(&mut clock, row).await;
    row.confirmed_again = step(sources) == background && timed();
    if !row.confirmed_again {
        return None;
    }
    observe(row, Stage::Rearmed, sources)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        tick(&mut clock, row).await;
        let peaks = step(sources);
        if !timed() || Instant::now() >= deadline {
            return None;
        }
        if audible(peaks) {
            break;
        }
    }
    let returned = observe(row, Stage::Returned, sources)?;
    row.new_breaks = returned.signal_breaks.checked_sub(prior.signal_breaks)?;
    row.same_connection =
        returned.instance == Some(prior.instance) && returned.reconnects == prior.reconnects;
    row.voice_returned = true;
    Some(())
}
