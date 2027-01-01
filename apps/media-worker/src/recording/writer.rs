//! Both containers share the same segment clock, space checks, recovery
//! boundaries and journal. Never copy external metadata or publishing keys.
mod clock;
mod fallback;
use super::{Fault, Headers, Issue, Item, Message, Recording, Shared};
use fallback::Backup;
use orange_program::recording::split::Phase;
use orange_program::recording::{Container, mp4::Mux};
use orange_sessions::RecordingFile;
use std::{
    fs::File,
    io,
    path::PathBuf,
    sync::{atomic::Ordering, mpsc::Receiver},
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Issue>;
fn tag(out: &mut Vec<u8>, kind: u8, ts: u32, data: &[u8]) {
    let len = data.len() as u32;
    out.push(kind);
    out.extend_from_slice(&len.to_be_bytes()[1..]);
    let [ext, a, b, c] = ts.to_be_bytes();
    out.extend_from_slice(&[a, b, c, ext, 0, 0, 0]);
    out.extend_from_slice(data);
    out.extend_from_slice(&(11 + len).to_be_bytes());
}

struct Part {
    number: u32,
    has_audio: bool,
    mux: Option<Mux>,
    config: Headers,
    file: File,
    path: PathBuf,
    origin: u32,
    clock: clock::Clock,
    duration: u32,
    bytes: u64,
}
impl Part {
    fn open(
        spec: &Recording,
        origin: u32,
        headers: &Headers,
        part: u32,
        buf: &mut Vec<u8>,
    ) -> Result<Self> {
        let video = headers.video.as_deref().ok_or("缺少视频配置")?;
        let audio = headers.audio.as_deref().ok_or("缺少音频配置")?;
        let mux = match spec.container {
            Container::Flv => {
                buf.extend_from_slice(b"FLV\x01\x05\0\0\0\x09\0\0\0\0");
                tag(buf, 9, 0, video);
                tag(buf, 8, 0, audio);
                None
            }
            Container::Mp4 => Some(Mux::open(video, audio, buf)?),
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "系统时钟不可用")?
            .as_millis();
        let mut available = None;
        for suffix in 0..100 {
            let path = spec.directory.join(format!(
                "Orange-{now}-{}-{part:04}-{suffix:02}.{}",
                std::process::id(),
                spec.container.extension()
            ));
            // Keep the original, non-replaceable handle for opt-in retention.
            // No directory scan, filename-based deletion or previous run is involved.
            let mut create = std::fs::OpenOptions::new();
            create.write(true).create_new(true);
            #[cfg(windows)]
            if spec.keep_recent.is_some() {
                use std::os::windows::fs::OpenOptionsExt;
                use windows::Win32::Storage::FileSystem::{
                    DELETE, FILE_GENERIC_WRITE, FILE_SHARE_READ,
                };
                create
                    .access_mode(FILE_GENERIC_WRITE.0 | DELETE.0)
                    .share_mode(FILE_SHARE_READ.0);
            }
            match create.open(&path) {
                Ok(file) => {
                    // Windows recovery uses file sharing flags. On Unix an
                    // advisory lock prevents our recovery tool reading a live file.
                    #[cfg(unix)]
                    file.try_lock().map_err(|_| Fault::Directory)?;
                    available = Some((file, path));
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(Issue::io(e, Fault::Directory)),
            }
        }
        let (file, path) = available.ok_or(Fault::Directory)?;
        Ok(Self {
            number: part,
            has_audio: false,
            mux,
            config: headers.clone(),
            file,
            path,
            origin,
            clock: clock::Clock::default(),
            duration: 0,
            bytes: 0,
        })
    }
    fn journal(&self, shared: &Shared, spec: &Recording, complete: bool) {
        self.report(shared, spec, complete, false);
    }
    fn report(&self, shared: &Shared, spec: &Recording, complete: bool, expired: bool) {
        if let Some(history) = &shared.history {
            let clock = shared
                .run
                .as_ref()
                .and_then(|(run, _)| self.clock.sealed(*run, self.number, complete && !expired));
            history.recording(RecordingFile {
                clock,
                kept: false,
                expired,
                path: self.path.to_string_lossy().into_owned(),
                canvas: spec.canvas.map_or("source", |c| c.key()).into(),
                bytes: self.bytes,
                duration_ms: self.duration.into(),
                complete,
            });
        }
    }
    fn encode(&mut self, kind: u8, elapsed: u32, payload: &[u8], buf: &mut Vec<u8>) -> Result<()> {
        if let Some(mux) = self.mux.as_mut() {
            mux.packet(kind, elapsed, payload, buf)?;
        } else {
            tag(buf, kind, elapsed, payload);
        }
        Ok(())
    }
    fn store(&mut self, buf: &[u8], _shared: &Shared) -> Result<()> {
        #[cfg(test)]
        let written = _shared.injection.write(_shared, &mut self.file, buf);
        #[cfg(not(test))]
        let written = std::io::Write::write_all(&mut self.file, buf);
        if let Err(e) = written {
            let _ = self.file.set_len(self.bytes);
            return Err(Issue::io(e, Fault::Write));
        }
        self.bytes += buf.len() as u64;
        Ok(())
    }
    fn write(&mut self, buf: &[u8], spec: &Recording, shared: &Shared) -> Result<()> {
        self.store(buf, shared).inspect_err(|_| {
            self.journal(shared, spec, false);
            shared.progress.lock().unwrap().writing = false;
        })
    }
    /// Commit the candidate's headers and first keyframe before replacing
    /// the old part. A failed destination must not consume that keyframe.
    fn relocate(
        spec: &Recording,
        shared: &Shared,
        ts: u32,
        headers: &Headers,
        sequence: u32,
        payload: &[u8],
        buf: &mut Vec<u8>,
    ) -> Result<Self> {
        let mut next = Self::open(spec, ts, headers, sequence, buf)?;
        next.encode(9, 0, payload, buf)
            .and_then(|_| next.store(buf, shared))
            .inspect_err(|_| {
                next.journal(shared, spec, false);
            })?;
        Ok(next)
    }
    fn finish_previous(
        self,
        spec: &Recording,
        shared: &Shared,
        retained: &mut std::collections::VecDeque<Self>,
    ) -> Result<()> {
        self.finish(spec, shared, retained)?;
        let mut p = shared.progress.lock().unwrap();
        p.draining_directory = None;
        if p.split.phase == Phase::Sealing && !p.recovering() {
            p.split.phase = Phase::Complete;
            let moved = p.move_target.is_some();
            drop(p);
            shared.event(if moved {
                "recording_move_complete"
            } else {
                "recording_split_complete"
            });
        }
        Ok(())
    }
    fn finish(
        mut self,
        spec: &Recording,
        shared: &Shared,
        retained: &mut std::collections::VecDeque<Self>,
    ) -> Result<()> {
        if let Some(mux) = self.mux.take() {
            let mut buf = vec![];
            let duration = mux.finish(&mut buf);
            self.write(&buf, spec, shared)?;
            if let Err(e) = duration.apply(&mut self.file) {
                self.journal(shared, spec, false);
                return Err(Issue::io(e, Fault::Sync));
            }
            shared.progress.lock().unwrap().bytes += buf.len() as u64;
        }
        let result = self.file.sync_all();
        let healthy = {
            let p = shared.progress.lock().unwrap();
            p.failure.is_none() && !p.recovering()
        };
        // A failure before the new segment's first AAC packet leaves a
        // salvageable video prefix, not a playable two-track recording.
        let complete = result.is_ok() && (healthy || self.has_audio);
        self.journal(shared, spec, complete);
        result.map_err(|e| Issue::io(e, Fault::Sync))?;
        if let Some(limit) = spec.keep_recent {
            let (closed, victim) = {
                let mut progress = shared.progress.lock().unwrap();
                // A producer can report queue overflow during the disk flush.
                // Recheck under the same lock used to choose the victim.
                if progress.failure.is_some() || progress.recovering() {
                    return Ok(());
                }
                progress
                    .retention
                    .seal(self.number, self.has_audio && self.duration > 0, limit)
            };
            retained.push_back(self);
            // Drop handles to protected files without deleting them. A pin
            // arriving after this snapshot takes effect at the next rotation.
            retained.retain(|file| {
                Some(file.number) == victim || closed.binary_search(&file.number).is_ok()
            });
            if let Some(victim) = victim {
                // Fail closed on any disagreement between the two lists.
                let removed = retained
                    .iter()
                    .position(|file| file.number == victim)
                    .and_then(|i| retained.remove(i))
                    .filter(|old| expire(&old.file).is_ok());
                if let Some(old) = removed {
                    old.report(shared, spec, true, true);
                    shared.progress.lock().unwrap().expired += 1;
                    shared.event("recording_expired");
                } else {
                    shared.progress.lock().unwrap().retention_failed = true;
                    shared.event("retention_failed");
                }
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
fn expire(file: &File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle,
        },
    };
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the original File is alive for the call. Windows removes
    // precisely that file on close, even if the containing path has changed.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfo,
            (&raw const disposition).cast(),
            std::mem::size_of_val(&disposition) as u32,
        )
    }
    .map_err(io::Error::other)
}
#[cfg(not(windows))]
fn expire(_: &File) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

use orange_sessions::storage::available;

// Validate the destination at the actual boundary. A successful earlier
// desktop probe cannot guarantee the folder or space is still available.
fn destination_space(
    current: &Recording,
    candidate: &Recording,
    plan: Option<&orange_program::recording::split::Plan>,
    space: &mut impl FnMut(&std::path::Path) -> Option<u64>,
) -> Result<Option<u64>> {
    let canonical = |p: &std::path::Path| p.canonicalize().map_err(|_| Fault::Directory);
    let destination = canonical(&candidate.directory)?;
    if destination == canonical(&current.directory)?
        || plan.is_some_and(|p| p.canonical != destination)
    {
        return Err(Fault::Directory.into());
    }
    let free = space(&candidate.directory);
    candidate.check_space(free)?;
    if let Some(limit) = plan.and_then(|p| p.trigger.threshold(candidate.reserve_mib)) {
        let n = free.ok_or(Fault::SpaceUnknown)?;
        if n <= limit {
            return Err(Fault::Reserve.into());
        }
    }
    Ok(free)
}

pub(super) fn run(spec: &Recording, shared: &Shared, rx: &Receiver<Item>) -> Result<()> {
    run_with_space(spec, shared, rx, available)
}

#[derive(Default)]
struct Segments {
    active: Option<Part>,
    // AAC may arrive after the next keyframe while still belonging to the
    // preceding segment. Both files can contain unflushed media.
    draining: Option<Part>,
    retained: std::collections::VecDeque<Part>,
}

fn run_with_space(
    spec: &Recording,
    shared: &Shared,
    rx: &Receiver<Item>,
    mut space: impl FnMut(&std::path::Path) -> Option<u64>,
) -> Result<()> {
    if !spec.directory.is_dir() {
        return Err(Fault::Directory.into());
    }
    let mut spec = spec.clone();
    let mut backup = None;
    loop {
        let mut segments = Segments::default();
        let mut result = write_packets(
            &mut spec,
            shared,
            rx,
            &mut space,
            &mut segments,
            backup.take(),
        );
        let _work = shared.begin_write();
        shared.progress.lock().unwrap().writing = false;
        if let Err(issue) = result {
            backup = Backup::claim(shared, issue);
            if backup.is_none() {
                shared.fail(issue);
            }
        }
        // A failed mux or write already journaled and removed its part.
        // Seal any surviving sibling separately, with expiration suspended.
        for (previous, pending) in [(true, segments.draining), (false, segments.active)] {
            let Some(pending) = pending else {
                continue;
            };
            let closed = if previous {
                pending.finish_previous(&spec, shared, &mut segments.retained)
            } else {
                pending.finish(&spec, shared, &mut segments.retained)
            };
            if let Err(issue) = closed
                && backup.is_none()
            {
                shared.fail(issue);
                result = result.and(Err(issue));
            }
        }
        if backup.is_none() {
            return result;
        }
    }
}

fn write_packets(
    spec: &mut Recording,
    shared: &Shared,
    rx: &Receiver<Item>,
    mut space: impl FnMut(&std::path::Path) -> Option<u64>,
    segments: &mut Segments,
    mut backup: Option<Backup>,
) -> Result<()> {
    let Segments {
        active: part,
        draining,
        retained,
    } = segments;
    let mut buf = Vec::new();
    let mut sequence = backup.as_ref().map_or(0, |b| b.from_part);
    let mut last_check = None;
    let mut since_check = 0usize;
    let mut checked_at = std::time::Instant::now();
    let mut final_audio = Vec::new().into_iter();
    loop {
        // Consume replayed packets in order before the following boundary.
        // They use the same mux, rollover logic, error and space checks.
        let (item, queued) = if let Some(packet) = final_audio.next() {
            (Item::Media(packet, None, None, None), false)
        } else if let Ok(next) = rx.recv() {
            (next, true)
        } else {
            break;
        };
        let _work = shared.begin_write();
        if queued {
            shared.queued_packets.fetch_sub(1, Ordering::Relaxed);
            shared
                .queued_bytes
                .fetch_sub(item.size(), Ordering::Relaxed);
        }
        if let Some(next) = &backup {
            // Already queued pictures predate the fault. Wait for the
            // first complete keyframe tagged by admission after the fault.
            if !next.enter(spec, shared, &item)? {
                continue;
            }
            backup = None;
        }
        if let Item::AudioTail(tail) = item {
            if let Some(header) = part
                .as_ref()
                .and_then(|active| active.config.audio.as_deref())
            {
                final_audio = tail.finish(header).map_err(|_| Fault::Audio)?.into_iter();
            }
            continue;
        }
        let Item::Media(msg, headers, split, stamp) = item else {
            {
                let mut p = shared.progress.lock().unwrap();
                p.writing = false;
                if p.recovering() {
                    return Err(p.recovery.as_ref().unwrap().report.cause.into());
                }
            }
            if let Some(old) = draining.take() {
                old.finish_previous(spec, shared, retained)?;
            }
            if let Some(old) = part.take() {
                old.finish(spec, shared, retained)?;
            }
            let mut progress = shared.progress.lock().unwrap();
            if matches!(item, Item::Pause) {
                progress.pending_pauses -= 1;
            } else {
                progress.pending_boundaries = progress.pending_boundaries.saturating_sub(1);
            }
            continue;
        };
        let (kind, ts, payload) = match msg {
            Message::Audio(ts, data) => (8, ts, data),
            Message::Video(ts, data) => (9, ts, data),
            Message::Metadata(_) => continue,
        };
        if last_check.is_none_or(|t| ts.wrapping_sub(t) as i32 >= 1000)
            || checked_at.elapsed() >= std::time::Duration::from_secs(1)
            || since_check >= 4 * 1024 * 1024
        {
            checked_at = std::time::Instant::now();
            let free = space(&spec.directory);
            #[cfg(test)]
            let free = shared.injection.free(shared, free);
            let mut p = shared.progress.lock().unwrap();
            p.free_bytes = free;
            if p.recovering() && free.is_none() {
                return Err(Fault::SpaceUnknown.into());
            }
            drop(p);
            spec.check_space(free)?;
            last_check = Some(ts);
            since_check = 0;
        }
        buf.clear();
        let mut manual = part.is_some()
            && split.is_some_and(|tag| {
                tag == sequence || shared.progress.lock().unwrap().follows_rollover(tag)
            });
        let mut moved = false;
        if let Some(h) = headers
            && h.audio.is_some()
            && h.video.is_some()
        {
            let automatic = part.as_ref().is_none_or(|p| {
                ts.wrapping_sub(p.origin) >= spec.segment_seconds * 1000
                    || p.config.video != h.video
                    || p.config.audio != h.audio
            });
            if manual || automatic {
                // An AAC packet belonging to a later part must never validate
                // the first, video-only backup. Keep it available for recovery.
                if part.is_some() && shared.progress.lock().unwrap().recovering() {
                    return Err("备用录像到达下一分段时仍未收到匹配的音频，请检查音频源".into());
                }
                if let Some(old) = draining.take() {
                    old.finish_previous(spec, shared, retained)?;
                }
                let target = if manual {
                    let progress = shared.progress.lock().unwrap();
                    progress.move_target.clone().map(|folder| {
                        (
                            folder,
                            progress.move_plan.as_ref().map(|armed| armed.plan.clone()),
                        )
                    })
                } else {
                    None
                };
                if let Some((directory, plan)) = target {
                    let candidate = Recording {
                        directory,
                        ..spec.clone()
                    };
                    let prepared = destination_space(spec, &candidate, plan.as_ref(), &mut space)
                        .and_then(|free| {
                            Part::relocate(
                                &candidate,
                                shared,
                                ts,
                                &h,
                                sequence + 1,
                                &payload,
                                &mut buf,
                            )
                            .map(|first| (first, free))
                        });
                    match prepared {
                        Ok((next, free)) => {
                            moved = true;
                            let mut p = shared.progress.lock().unwrap();
                            p.draining_directory = Some(spec.directory.clone());
                            p.free_bytes = free;
                            drop(p);
                            *spec = candidate;
                            *draining = part.replace(next);
                            sequence += 1;
                            last_check = Some(ts);
                            checked_at = std::time::Instant::now();
                            since_check = 0;
                        }
                        Err(issue) => {
                            manual = false;
                            buf.clear();
                            let mut p = shared.progress.lock().unwrap();
                            if p.split.phase == Phase::Queued {
                                p.split.phase = Phase::Refused;
                                p.move_fault = Some(issue.code);
                                drop(p);
                                shared.event("recording_move_refused");
                            }
                        }
                    }
                }
                // A refused relocation still honours rotation due to the clock
                // or codec configuration on the original volume.
                if !moved && (manual || automatic) {
                    sequence += 1;
                    // External publishers may not send a keyframe until
                    // long after the deadline. Check the approved path again.
                    if sequence == 1
                        && let Some(approved) = &shared.approved_directory
                    {
                        super::start::check_folder(spec, approved)?;
                        spec.directory.clone_from(approved);
                    }
                    let next = Part::open(spec, ts, &h, sequence, &mut buf)?;
                    *draining = part.replace(next);
                }
            }
        }
        let Some(active) = part.as_ref() else {
            continue;
        };
        let trailing_audio = kind == 8 && (ts.wrapping_sub(active.origin) as i32) < 0;
        let slot = if trailing_audio {
            &mut *draining
        } else {
            &mut *part
        };
        let Some(current) = slot.as_mut() else {
            continue;
        };
        let elapsed = ts.wrapping_sub(current.origin);
        // The AAC encoder can emit an older sample after a keyframe.
        if (elapsed as i32) < 0 {
            continue;
        }
        let first = moved || current.bytes == 0;
        if !moved {
            if let Err(e) = current.encode(kind, elapsed, &payload, &mut buf) {
                current.journal(shared, spec, false);
                // A failed mux or partial write must never be finalized as
                // a complete recording, even if its sibling is recoverable.
                slot.take();
                return Err(e);
            }
            if let Err(issue) = current.write(&buf, spec, shared) {
                slot.take();
                return Err(issue);
            }
        }
        if kind == 9 {
            current.clock.written(stamp, ts, &payload);
        }
        current.has_audio |= kind == 8;
        since_check += buf.len();
        let previous = current.duration;
        current.duration = current.duration.max(elapsed);
        if first || previous / 1000 != current.duration / 1000 {
            current.journal(shared, spec, false);
        }
        if first {
            shared.event("recording_started");
        }
        let mut p = shared.progress.lock().unwrap();
        let superseded = first
            && !manual
            && p.move_plan.is_none()
            && matches!(p.split.phase, Phase::Waiting | Phase::Queued);
        if first {
            p.path = Some(current.path.clone());
            if spec.keep_recent.is_some() {
                p.retention.open(current.number, current.path.clone());
            }
            let recovering = p.recovering();
            if recovering && p.failure.is_none() {
                let interval = p
                    .last_written_dts
                    .map(|last| ts.wrapping_sub(last))
                    .filter(|delta| *delta <= i32::MAX as u32);
                p.recovery.as_mut().unwrap().report.video_interval_ms = interval;
            }
            p.new_part(sequence, manual || recovering);
            p.parts = sequence;
            p.latest_video_ms = None;
            p.latest_video_at = None;
            p.writing = !recovering;
        }
        let mut resumed = None;
        if kind == 8 && !trailing_audio {
            p.has_audio = true;
            if p.recovering() && p.failure.is_none() {
                resumed = Some(p.recovery.as_mut().unwrap().finish(Ok(sequence)));
                p.split.phase = Phase::Complete;
                p.move_plan = None;
                p.writing = true;
            }
        }
        if kind == 9 {
            p.last_written_dts = Some(ts);
            // Late AAC can still belong to the preceding file. Only the
            // active video's presentation clock can advance a bookmark.
            let time = if let Some(mux) = &current.mux {
                mux.last_picture_ms()
            } else {
                super::marks::flv_picture_ms(elapsed, &payload)
            };
            if time > p.latest_video_ms {
                p.latest_video_ms = time;
                p.latest_video_at = Some(std::time::Instant::now());
            }
        }
        if spec.keep_recent.is_some() {
            p.retention.update(current.number, current.duration);
        }
        p.bytes += buf.len() as u64;
        p.duration_ms += u64::from(current.duration - previous);
        drop(p);
        if let Some(receipt) = resumed {
            shared.report_recovery(receipt);
            shared.event("recording_backup_resumed");
        }
        if superseded {
            shared.event("recording_split_superseded");
        }
        if first || resumed.is_some() || previous / 1000 != current.duration / 1000 {
            shared.report(false);
        }
        // Commit the first matching AAC packet before closing the prior
        // segment. A duration-patch error there must not strand the new MP4
        // with an empty audio track that native playback cannot open.
        if kind == 8
            && !trailing_audio
            && let Some(old) = draining.take()
        {
            old.finish_previous(spec, shared, retained)?;
        }
    }
    let p = shared.progress.lock().unwrap();
    if p.recovering() {
        return Err(p.recovery.as_ref().unwrap().report.cause.into());
    }
    Ok(())
}

#[cfg(test)]
mod rollover;

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;
    use std::sync::mpsc;
    #[test]
    fn capacity_loss_finishes_the_last_complete_tag() {
        let dir = tempfile::tempdir().unwrap();
        let spec = Recording {
            clean: false,
            reserve_mib: orange_program::recording::MIN_RESERVE_MIB,
            keep_recent: None,
            container: Container::Flv,
            directory: dir.path().into(),
            canvas: None,
            segment_seconds: 60,
        };
        let shared = Shared::default();
        let (tx, rx) = mpsc::channel();
        for t in [0, 40, 1000] {
            let msg = Item::Media(
                Message::Video(t, Bytes::from_static(&[0x17, 1, 0, 0, 0, 1])),
                Some(Box::new(Headers {
                    video: Some(Bytes::from_static(&[0x17, 0, 0, 0, 0, 1])),
                    audio: Some(Bytes::from_static(&[0xaf, 0, 0x11, 0x88])),
                    metadata: None,
                })),
                None,
                None,
            );
            shared.queued_bytes.fetch_add(msg.size(), Ordering::Relaxed);
            shared.queued_packets.fetch_add(1, Ordering::Relaxed);
            tx.send(msg).unwrap();
        }
        drop(tx);
        let mut checks = [100_000_000, 0].into_iter();
        assert_eq!(
            run_with_space(&spec, &shared, &rx, |_| checks.next())
                .unwrap_err()
                .code,
            Fault::Reserve
        );
        let p = shared.progress.lock().unwrap();
        assert_eq!(p.duration_ms, 40);
        assert!(!p.writing);
        let data = std::fs::read(p.path.as_ref().unwrap()).unwrap();
        assert_eq!(data.len() as u64, p.bytes);
        assert_eq!(&data[data.len() - 4..], &17u32.to_be_bytes());
    }
}
