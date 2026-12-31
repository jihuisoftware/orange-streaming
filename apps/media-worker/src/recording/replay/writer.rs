//! Save from the frozen packet set. This thread never calls the live
//! encoder or opens the rolling files, even if they have already expired.
use super::*;
use orange_program::recording::{MIB, mp4::Mux, recovery};
use std::{
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const IO: &str = "回放无法写入，请核对录像目录、可用空间和权限";
const FORMAT: &str = "回放音视频包不完整或格式不受支持，请等下个关键帧再试";
const SPACE: &str = "保存回放后可能侵占录像预留空间，已停止另存";

fn check_space(free: Option<u64>, reserve: u64, payload: u64) -> Result<(), &'static str> {
    // Include room for the live writer's entire queue, a partial fragment,
    // MP4 boxes, the seek index and the last few AAC packets.
    let needed = reserve + super::super::MAX_BYTES as u64 + 8 * MIB + payload;
    if free.is_none_or(|v| v < needed) {
        return Err(SPACE);
    }
    Ok(())
}

pub(super) fn write(cut: Cut, history: &Reporter) -> Outcome {
    let clip = publish(cut, orange_sessions::storage::available)?;
    let registered = history
        .saved_clip(clip.clone())
        .is_some_and(|rx| rx.recv_timeout(Duration::from_secs(3)) == Ok(true));
    Ok(Saved { clip, registered })
}

/// External sources have no recording PCM tail to flush. Bound the clip
/// by the received AAC and retain a contiguous prefix in decode order.
/// A B picture can depend on an earlier decoded reference with a later
/// presentation time. Never skip that reference and resume with dependents.
fn align_external(w: &mut Window, base: u32, rate: u32) -> Result<(), &'static str> {
    let rate = u64::from(rate);
    let final_audio = w.audio.back().ok_or(FORMAT)?.ts.wrapping_sub(base);
    let audio_end = u64::from(final_audio) * rate + 1_024_000;
    let mut first = None;
    let mut end = 0;
    let mut count = 0;
    let mut duration = 40;
    for (i, p) in w.video.iter().enumerate() {
        let pts =
            super::super::marks::flv_picture_ms(p.ts.wrapping_sub(base), &p.data).ok_or(FORMAT)?;
        if pts < *first.get_or_insert(pts) {
            return Err(FORMAT);
        }
        if let Some(next) = w.video.get(i + 1) {
            duration = u64::from(next.ts.wrapping_sub(p.ts));
        }
        if (pts + duration) * rate > audio_end {
            break;
        }
        end = end.max(pts + duration);
        count += 1;
    }
    let start = first.ok_or(FORMAT)?;
    w.video.truncate(count);
    w.audio.retain(|a| {
        let at = u64::from(a.ts.wrapping_sub(base));
        at >= start && at < end
    });
    if count < 2 || w.audio.is_empty() {
        return Err(FORMAT);
    }
    Ok(())
}

pub(super) fn publish(
    mut cut: Cut,
    mut free: impl FnMut(&Path) -> Option<u64>,
) -> Result<Clip, &'static str> {
    let directory = &cut.spec.directory;
    let w = &mut cut.window;
    let start = w.video.front().ok_or(FORMAT)?.ts;
    let reserve = cut.spec.reserve_bytes();
    check_space(free(directory), reserve, w.bytes as u64)?;
    let mut out = Vec::new();
    let mut mux = Mux::open(&w.avc, &w.aac, &mut out).map_err(|_| FORMAT)?;
    if cut.spec.canvas.is_none() {
        align_external(w, start, mux.audio_rate())?;
    } else if cut.tail.pending() {
        for packet in cut.tail.finish(&w.aac).map_err(|_| FORMAT)? {
            if let Message::Audio(ts, data) = packet
                && (ts.wrapping_sub(start) as i32) >= 0
            {
                w.audio.push_back(Packet {
                    ts,
                    data,
                    key: false,
                });
            }
        }
    }
    let frames = w.video.len() as u64;
    let audio_packets = w.audio.len() as u64;
    let mut tmp = tempfile::Builder::new()
        .prefix(".orange-replay-")
        .tempfile_in(orange_program::local_media::directory(directory).map_err(|_| IO)?)
        .map_err(|_| IO)?;
    let mut remaining = w.bytes as u64;
    let mut since = 0;
    while !w.video.is_empty() || !w.audio.is_empty() {
        // Audio packets may arrive behind a video keyframe. Preserve each
        // track's decode order, including unsigned RTMP clock rollover.
        let video = match (w.video.front(), w.audio.front()) {
            (Some(v), Some(a)) => v.ts.wrapping_sub(start) <= a.ts.wrapping_sub(start),
            (Some(_), None) => true,
            _ => false,
        };
        let p = if video {
            w.video.pop_front()
        } else {
            w.audio.pop_front()
        }
        .ok_or(FORMAT)?;
        let stamp = p.ts.wrapping_sub(start);
        if stamp > cut.seconds * 1000 + 500 {
            return Err(FORMAT);
        }
        mux.packet(if video { 9 } else { 8 }, stamp, &p.data, &mut out)
            .map_err(|_| FORMAT)?;
        remaining = remaining.saturating_sub(p.data.len() as u64);
        since += out.len();
        if since >= 4 * 1024 * 1024 {
            check_space(free(directory), reserve, remaining)?;
            since = 0;
        }
        tmp.write_all(&out).map_err(|_| IO)?;
        out.clear();
    }
    let mux_rate = mux.audio_rate();
    let patch = mux.finish(&mut out);
    tmp.write_all(&out).map_err(|_| IO)?;
    patch.apply(tmp.as_file_mut()).map_err(|_| IO)?;
    tmp.as_file().sync_all().map_err(|_| IO)?;
    let info = recovery::inspect_staged_mp4(tmp.as_file_mut()).map_err(|_| FORMAT)?;
    let timing = &info.timing;
    if info.frames != frames
        || info.audio_packets != audio_packets
        || timing.tail_us().is_none_or(|tail| {
            !(-3000..=(1_024_000_000i64.div_euclid(i64::from(mux_rate)) + 3000)).contains(&tail)
        })
        || timing
            .video
            .first_pts_us
            .is_none_or(|at| !(0..=500_000).contains(&at))
        || timing
            .audio
            .first_pts_us
            .is_none_or(|at| !(0..=500_000).contains(&at))
    {
        return Err(FORMAT);
    }
    let end = timing
        .video
        .end_us
        .ok_or(FORMAT)?
        .max(timing.audio.end_us.ok_or(FORMAT)?);
    let duration_ms = u64::try_from(end).map_err(|_| FORMAT)?.div_ceil(1000);
    if duration_ms > u64::from(cut.seconds) * 1000 + 500 {
        return Err(FORMAT);
    }
    check_space(free(directory), reserve, 0)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| IO)?
        .as_millis();
    for suffix in 0..100 {
        let path = directory.join(format!(
            "Orange-Replay-{now}-{}-{:04}-{suffix:02}.mp4",
            std::process::id(),
            cut.number
        ));
        let name = path.to_str().ok_or(IO)?.to_owned();
        match tmp
            .persist_noclobber(orange_program::local_media::destination(&path).map_err(|_| IO)?)
        {
            Ok(_) => {
                return Ok(Clip {
                    number: cut.number,
                    run: cut.run,
                    path: name,
                    bytes: info.file_bytes,
                    frames,
                    duration_ms,
                    requested_seconds: cut.seconds,
                });
            }
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => tmp = e.file,
            Err(_) => return Err(IO),
        }
    }
    Err(IO)
}
