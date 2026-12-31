//! This path must finish before server startup or any database connection.
use serde_json::Value;
use std::{fs, io::ErrorKind, net::TcpListener, process::Command};

#[test]
fn node_check_never_connects_or_reflects_private_paths() {
    let db = TcpListener::bind("127.0.0.1:0").unwrap();
    db.set_nonblocking(true).unwrap();
    let root = tempfile::tempdir().unwrap();
    let private = root.path().join("private staging folder");
    fs::create_dir(&private).unwrap();
    fs::write(private.join("private-config.json"), "private-key").unwrap();
    let run = |flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_orange-team-server"))
            .arg("check-node-package")
            .arg(&private)
            .args(flags)
            .env(
                "ORANGE_DATABASE_URL",
                format!(
                    "postgresql://user:private-password@{}/db?connect_timeout=1",
                    db.local_addr().unwrap()
                ),
            )
            .output()
            .unwrap()
    };
    for flags in [&[][..], &["--match-local"][..]] {
        let out = run(flags);
        assert!(!out.status.success());
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["status"], "unexpected_contents");
        assert_eq!(report["files_verified"], 0);
        assert_eq!(report["matched_local"], false);
        assert!(report["component"].is_null() && report["manifest_sha256"].is_null());
        assert!(!report.to_string().contains("private"));
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
    }
    let invalid = run(&["--match-local", "--match-local"]);
    assert!(!invalid.status.success() && invalid.stdout.is_empty());
    assert_eq!(db.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    assert_eq!(fs::read_dir(&private).unwrap().count(), 1);
    assert_eq!(
        fs::read(private.join("private-config.json")).unwrap(),
        b"private-key"
    );
}
