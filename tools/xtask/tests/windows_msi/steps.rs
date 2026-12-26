//! Timings for the disposable installer trial. The heartbeat names a
//! hard-coded phase, never a command line, MSI property or user path.
use super::Result;
use std::{
    os::windows::process::CommandExt,
    process::{Child, Command, ExitStatus},
    sync::mpsc,
    time::{Duration, Instant},
};

fn trace(phase: &'static str, state: &'static str, start: Instant) {
    eprintln!(
        "Installer phase {}",
        serde_json::json!({
            "phase":phase,"state":state,"elapsed_ms":start.elapsed().as_millis()
        })
    );
}

pub(super) fn observe<T>(phase: &'static str, operation: impl FnOnce() -> Result<T>) -> Result<T> {
    let start = Instant::now();
    trace(phase, "started", start);
    let (done, rx) = mpsc::channel::<()>();
    // A slow Windows Installer transaction must not be cancelled by this
    // test helper. Its caller can tell exactly which step is still running.
    let heartbeat = std::thread::Builder::new()
        .name("installer-progress".into())
        .spawn(move || {
            while matches!(
                rx.recv_timeout(Duration::from_secs(20)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                trace(phase, "waiting", start);
            }
        })?;
    let result = operation();
    drop(done);
    let _ = heartbeat.join();
    trace(
        phase,
        if result.is_ok() { "returned" } else { "error" },
        start,
    );
    result
}

pub(super) fn child(phase: &'static str, cmd: &mut Command, limit: Duration) -> Result<ExitStatus> {
    observe(phase, || {
        let mut child = cmd.creation_flags(0x08000000).spawn()?;
        wait(&mut child, limit)
    })
}

fn wait(child: &mut Child, limit: Duration) -> Result<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if start.elapsed() >= limit {
            // Only a CLI child launched by this test. No process discovery,
            // shared services or installer process handles are involved.
            if let Err(error) = child.kill()
                && child.try_wait()?.is_none()
            {
                return Err(error.into());
            }
            let until = Instant::now() + Duration::from_secs(5);
            while child.try_wait()?.is_none() {
                if Instant::now() >= until {
                    return Err("test child did not exit after cancellation".into());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            return Err("installer test child exceeded its deadline".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn expired_test_child_is_reaped_before_cleanup() -> Result<()> {
    const FLAG: &str = "ORANGE_MSI_SLEEP_FIXTURE";
    if std::env::var_os(FLAG).is_some() {
        std::thread::sleep(Duration::from_secs(60));
        return Ok(());
    }
    let mut sleeper = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "steps::expired_test_child_is_reaped_before_cleanup",
        ])
        .env(FLAG, "1")
        .creation_flags(0x08000000)
        .stdout(std::process::Stdio::null())
        .spawn()?;
    let error = wait(&mut sleeper, Duration::from_millis(450)).unwrap_err();
    assert!(error.to_string().contains("deadline"));
    assert!(sleeper.try_wait()?.is_some());
    Ok(())
}
