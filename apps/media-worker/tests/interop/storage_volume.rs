//! Native encoder, two loopback RTMP receivers, real storage changes.
//! Never fill a host filesystem. The full-volume case requires a new,
//! verified, bounded Mac disk image. Other hosts only cross a high reserve.
use super::*;
#[path = "../../../../tools/test-support/encoder-observation.rs"]
mod observation;
use crate::pattern::start_executable;
use orange_program::recording::{Fault, MIB, recovery};
use orange_sessions::storage::available;
use std::fs;

fn decoded_frames(file: &Path) -> u64 {
    let mut review = orange_capture::player::Review::open(file, 0).unwrap();
    let mut pictures = 0;
    let mut previous = None;
    while let Some(block) = review.read().unwrap() {
        // Review holds the last decoded image for audio blocks that extend
        // beyond the video track. Count each native picture only once.
        if let Some(image) = block.image
            && previous
                .as_ref()
                .is_none_or(|old| !std::sync::Arc::ptr_eq(old, &image))
        {
            pictures += 1;
            previous = Some(image);
        }
    }
    assert!(pictures > 0);
    pictures
}

fn movie(dir: &Path) -> Value {
    let entries = fs::read_dir(dir)
        .unwrap()
        .map(|p| p.unwrap().path())
        .filter(|p| p.extension().is_some_and(|s| s == "mp4"))
        .collect::<Vec<_>>();
    assert_eq!(entries.len(), 1);
    let path = &entries[0];
    let info = recovery::inspect(path).unwrap();
    assert!(info.indexed && info.discarded() == 0 && info.frames > 125 && info.audio_packets > 200);
    let sync = orange_capture::player::measure_sync(path, |_| true).unwrap();
    assert!(
        !sync.truncated && sync.missing == 0 && sync.abs_p95_ms <= 100. && sync.pairs.len() >= 5,
        "sync mismatch: {sync:?}"
    );
    json!({"frames":info.frames,"audio":info.audio_packets,"duration_ms":sync.duration_ms,
        "pairs":sync.pairs.len(),"abs_p95_ms":sync.abs_p95_ms,"change_ms":sync.change_ms})
}

fn receive(exe: &Path, home: &Path) -> (Process, String, String) {
    let address = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let (child, control) = start_executable(
        exe,
        home,
        json!([]),
        json!({
            "session":session(),"listen":address.to_string(),
            "recording":{"directory":home,"canvas":null,"container":"mp4","segment_seconds":120}
        }),
    );
    (child, control, format!("rtmp://{address}/live"))
}

fn writing(snapshot: &Value, run: u64) -> bool {
    let r = &snapshot["recording"];
    r["run"] == run && r["state"] == "recording" && r["duration_ms"].as_u64().unwrap_or(0) > 7350
}
fn links(snapshot: &Value) -> Vec<u64> {
    observation::report(snapshot);
    let targets = snapshot["destinations"].as_array().unwrap();
    assert_eq!(targets.len(), 2);
    targets
        .iter()
        .map(|d| {
            assert_eq!(d["state"], "sending");
            assert_eq!(d["quality"]["skipped_frames"], 0);
            d["connection"].as_u64().unwrap()
        })
        .collect()
}

// Use ordinary writes, including on compression-capable volumes. The upper
// bound applies even if another task removes files during the test.
fn consume(file: &mut File, limit: usize) -> std::io::Result<()> {
    let mut bits = 0x3bc7eae5u32;
    let mut block = vec![0u8; MIB as usize];
    for word in block.as_chunks_mut::<4>().0 {
        bits = bits.wrapping_mul(1664525).wrapping_add(1013904223);
        word.copy_from_slice(&bits.to_ne_bytes());
    }
    for _ in 0..limit {
        file.write_all(&block)?;
    }
    file.sync_all()
}

fn exercise(
    target: &Path,
    reserve: u64,
    pressure: impl FnOnce(&mut File, &Value) -> Option<File>,
) -> Value {
    let exe = PathBuf::from(std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").unwrap());
    let home = tempfile::tempdir().unwrap();
    let wide = tempfile::tempdir().unwrap();
    let tall = tempfile::tempdir().unwrap();
    let mut pad = tempfile::NamedTempFile::new_in(target).unwrap();
    eprintln!("Orange check > initial recording");
    let (mut a, wide_addr, wide_url) = receive(&exe, wide.path());
    let (mut b, tall_addr, tall_url) = receive(&exe, tall.path());
    let (mut sender, control) = start_executable(
        &exe,
        home.path(),
        json!([{"id":"wide","server":wide_url,"stream_key":"unused","canvas":"landscape"},
        {"id":"tall","server":tall_url,"stream_key":"unused","canvas":"portrait"}]),
        json!({"session":session(),"test_pattern":{"tone":true},
        "recording":{"directory":target,"canvas":"landscape","reserve_mib":reserve,
            "segment_seconds":5,"container":"mp4"}}),
    );
    let start = wait(&control, |s| {
        writing(s, 1) || s["recording"]["state"] == "failed"
    });
    assert!(
        writing(&start, 1),
        "recording failed before pressure: {}",
        start["recording"]["fault"]
    );
    assert!(start["recording"]["parts"].as_u64().unwrap() >= 2);
    let original = links(&start);
    let prior = available(target).unwrap();
    assert!(prior >= reserve * MIB);
    eprintln!("Orange check > storage pressure");
    let locked = pressure(pad.as_file_mut(), &start);
    let low = available(target).unwrap();
    if locked.is_none() {
        assert!(low < reserve * MIB, "reserve not crossed");
    }
    eprintln!("Orange check > recording failure");
    let failed = wait(&control, |s| {
        s["recording"]["state"] == "failed" && s["recording"]["can_restart"] == true
    });
    assert_eq!(links(&failed), original);
    let fault: Fault = serde_json::from_value(failed["recording"]["fault"].clone()).unwrap();
    if locked.is_some() {
        assert_eq!(fault, Fault::Sync);
        assert_eq!(failed["recording"]["parts"], 3);
    } else {
        assert!(matches!(fault, Fault::Reserve | Fault::DiskFull));
    }
    drop(locked);
    assert!(
        failed["recording"]["peak_queued_bytes"].as_u64().unwrap()
            <= failed["recording"]["byte_limit"].as_u64().unwrap()
    );
    eprintln!("Orange check > recording restart");
    let mut next = settings(home.path(), "portrait", 120);
    next["container"] = "mp4".into();
    command(
        &control,
        json!({"command":"start_recording","expected_run":1,"recording":next}),
    );
    let active = wait(&control, |s| writing(s, 2));
    assert_eq!(links(&active), original);
    assert_eq!(active["recording"]["canvas"], "portrait");
    eprintln!("Orange check > sender shutdown");
    command(&control, json!({"command":"shutdown"}));
    wait_exit(&mut sender);
    for (child, addr) in [(&mut a, &wide_addr), (&mut b, &tall_addr)] {
        let received = wait(addr, |s| s["source"] == "idle");
        assert_eq!(received["ingest"]["connections"], 1);
        command(addr, json!({"command":"shutdown"}));
        wait_exit(child);
    }
    pad.close().unwrap();
    eprintln!("Orange check > recording history");
    let log = orange_sessions::record(&home.path().join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(log.lost, 0);
    assert_eq!(log.recording_runs.len(), 2);
    assert!(
        log.recording_runs
            .iter()
            .any(|r| r.number == 1 && r.fault == Some(fault) && r.closed)
    );
    assert!(
        log.recording_runs
            .iter()
            .any(|r| r.number == 2 && r.fault.is_none() && r.closed)
    );
    assert_eq!(log.outputs.len(), 2);
    for output in log.outputs {
        assert_eq!(output.retries, 0);
        assert!(
            output
                .minutes
                .iter()
                .all(|m| m.skipped_frames == 0 && m.lagged_packets == 0)
        );
    }
    eprintln!("Orange check > part decoding");
    let mut complete = 0;
    let mut rollover = None;
    for part in &log.recordings {
        let file = Path::new(&part.path);
        if fault == Fault::Sync && !part.complete {
            assert_eq!(
                Some(part.path.as_str()),
                start["recording"]["path"].as_str()
            );
            let bytes = fs::read(file).unwrap();
            let copy = recovery::save_copy(file, target).unwrap();
            assert_eq!(fs::read(file).unwrap(), bytes);
            let recovered = recovery::inspect(&copy.path).unwrap();
            assert!(recovered.indexed && recovered.frames >= 125 && recovered.audio_packets > 200);
            assert_eq!(decoded_frames(&copy.path), recovered.frames);
            rollover = Some(recovered.frames);
        }
        if part.complete {
            let inspected = recovery::inspect(file).unwrap();
            assert!(inspected.indexed && inspected.frames > 0 && inspected.discarded() == 0);
            let decoded = decoded_frames(file);
            if fault == Fault::Sync {
                assert!(inspected.audio_packets > 0);
                assert_eq!(decoded, inspected.frames);
                println!(
                    "Verified segment: {decoded} frames, {} AAC packets",
                    inspected.audio_packets
                );
            }
            complete += 1;
        }
    }
    assert!(complete >= 2);
    if fault == Fault::Sync {
        assert_eq!((complete, log.recordings.len()), (3, 4));
        println!(
            "Recovered {} frames from the locked segment",
            rollover.unwrap()
        );
    }
    eprintln!("Orange check > receiver sync");
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "reserve_mib":reserve,"free_before_mib":prior/MIB,"free_under_pressure_mib":low/MIB,"fault":fault,
        "complete_parts":complete,"parts":log.recordings.len(),"retries":0,
        "wide":movie(wide.path()),"tall":movie(tall.path()),"resumed":movie(home.path())});
    println!("Storage isolation {report}");
    report
}

#[test]
#[ignore = "temporary files, at most 32 MiB of pressure on a volume with over 1 GiB free"]
fn native_reserve_stops_only_the_recording() {
    let output = tempfile::tempdir().unwrap();
    let free = available(output.path()).unwrap() / MIB;
    assert!(
        (1024..=u64::from(orange_program::recording::MAX_RESERVE_MIB)).contains(&free),
        "use a temporary volume with between 1 GiB and 1 TiB available"
    );
    let report = exercise(output.path(), free - 12, |f, _| {
        consume(f, 32).unwrap();
        None
    });
    assert_eq!(report["fault"], "reserve");
    assert_eq!(report["complete_parts"], report["parts"]);
}

#[cfg(windows)]
#[test]
#[ignore = "lock just the MP4 duration field of a temporary segment during rollover"]
fn failed_duration_patch_preserves_the_next_segment() {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::LockFile};
    let output = tempfile::tempdir().unwrap();
    exercise(output.path(), 32, |_, start| {
        assert_eq!(start["recording"]["parts"], 2);
        let path = Path::new(start["recording"]["path"].as_str().unwrap())
            .canonicalize()
            .unwrap();
        assert_eq!(
            path.parent().unwrap(),
            output.path().canonicalize().unwrap()
        );
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let mut header = [0u8; 2048];
        std::io::Read::read_exact(&mut file, &mut header).unwrap();
        let offset = header
            .windows(4)
            .position(|chunk| chunk == b"mehd")
            .unwrap()
            + 8;
        assert_eq!(&header[offset..offset + 4], &[0; 4]);
        // SAFETY: this handle is owned by the test until the recording stops.
        // Only the duration patch overlaps these bytes. Appends are unaffected.
        unsafe { LockFile(HANDLE(file.as_raw_handle()), offset as u32, 0, 4, 0).unwrap() };
        Some(file)
    });
}

#[cfg(target_os = "macos")]
mod disk_image {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::io::AsRawFd;

    // No caller-provided mount path. Only the newly created, verified volume
    // can receive the bounded padding write. Keep the directory on an
    // uncertain detach so a recursive cleanup cannot traverse a live mount.
    struct Mounted {
        base: Option<tempfile::TempDir>,
        volume: PathBuf,
        device: u64,
    }
    impl Mounted {
        fn create() -> Self {
            let root = tempfile::tempdir().unwrap();
            let image = root.path().join("pressure.dmg");
            let mount = root.path().join("storage");
            fs::create_dir(&mount).unwrap();
            let host = fs::metadata(root.path()).unwrap().dev();
            assert!(available(root.path()).unwrap() >= 1024 * MIB);
            assert!(
                Command::new("/usr/bin/hdiutil")
                    .args([
                        "create",
                        "-type",
                        "UDIF",
                        "-layout",
                        "NONE",
                        "-size",
                        "96m",
                        "-fs",
                        "HFS+",
                        "-volname",
                        "OrangeStorage"
                    ])
                    .arg(&image)
                    .status()
                    .unwrap()
                    .success()
            );
            let mut guard = Self {
                base: Some(root),
                volume: mount,
                device: host,
            };
            assert!(
                Command::new("/usr/bin/hdiutil")
                    .args(["attach", "-nobrowse", "-noautoopen", "-mountpoint"])
                    .arg(&guard.volume)
                    .arg(image)
                    .status()
                    .unwrap()
                    .success()
            );
            let device = fs::metadata(&guard.volume).unwrap().dev();
            assert_ne!(device, host);
            guard.device = device;
            guard
        }
        fn fill(&self, file: &mut File) {
            assert_eq!(file.metadata().unwrap().dev(), self.device);
            let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
            // SAFETY: inspect the already opened test file. fstatvfs fills
            // the caller-provided structure on success.
            assert_eq!(
                unsafe { libc::fstatvfs(file.as_raw_fd(), info.as_mut_ptr()) },
                0
            );
            let info = unsafe { info.assume_init() };
            let capacity = info.f_frsize.checked_mul(info.f_blocks as u64).unwrap();
            assert!((48 * MIB..=100 * MIB).contains(&capacity));
            let error = consume(file, 101).expect_err("test filesystem did not return ENOSPC");
            assert_eq!(error.raw_os_error(), Some(libc::ENOSPC));
            println!(
                "Disposable volume reached ENOSPC at {} bytes of padding",
                file.metadata().unwrap().len()
            );
        }
        fn detach(&mut self) -> bool {
            if self.base.is_none() {
                return true;
            }
            let base = self.base.take().unwrap();
            let attached = fs::metadata(&self.volume).is_ok_and(|m| m.dev() == self.device)
                && fs::metadata(base.path()).is_ok_and(|m| m.dev() != self.device);
            let detached = attached
                && Command::new("/usr/bin/hdiutil")
                    .arg("detach")
                    .arg(&self.volume)
                    .status()
                    .is_ok_and(|s| s.success());
            if !detached {
                eprintln!(
                    "Temporary image not removed. Inspect {}",
                    base.keep().display()
                );
            }
            detached
        }
    }
    impl Drop for Mounted {
        fn drop(&mut self) {
            self.detach();
        }
    }

    #[test]
    #[ignore = "creates a 96 MiB disposable HFS+ image, real ENOSPC and two local RTMP receivers"]
    fn isolated_full_volume_preserves_both_destinations() {
        eprintln!("Orange check > image creation");
        let mut mounted = Mounted::create();
        exercise(&mounted.volume, 32, |file, _| {
            mounted.fill(file);
            None
        });
        eprintln!("Orange check > image detach");
        assert!(mounted.detach());
    }
}
