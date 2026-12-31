use super::*;
use std::sync::atomic::AtomicBool;

#[test]
fn cancellation_never_produces_a_pass() {
    let stop = AtomicBool::new(true);
    let result = run(&stop, |_| panic!("cancelled check began decoding"));
    assert!(!result.passed() && result.rows.is_empty());
    assert_eq!(result.issue, Some(Issue::Cancelled));
}

#[test]
fn failure_reports_preserve_format_without_paths_and_never_clobber() {
    let dir = tempfile::tempdir().unwrap();
    let mut row = Row {
        format: "mp4",
        ..Default::default()
    };
    row.issue = test_file(
        dir.path(),
        b"invalid file",
        &mut row,
        &AtomicBool::new(false),
    )
    .err();
    assert_eq!(row.issue, Some(Issue::Import));
    let report = Report {
        rows: vec![row],
        issue: None,
    };
    let dest = dir.path().join("private.json");
    report.save(&dest).unwrap();
    let bytes = std::fs::read(&dest).unwrap();
    let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(data["passed"], false);
    assert_eq!(data["checks"][0]["issue"], "import");
    assert_eq!(data["checks"][0]["format"], "mp4");
    assert!(!data.to_string().contains("private") && !data.to_string().contains("calibration."));
    assert!(report.save(&dest).is_err());
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);
}

#[test]
fn cli_rejects_missing_extra_wrong_extension_and_reused_paths() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("report.json");
    assert!(check(std::iter::empty()).is_err());
    assert!(check([path.clone().into_os_string(), "extra".into()].into_iter()).is_err());
    assert!(check([path.with_extension("exe").into_os_string()].into_iter()).is_err());
    assert!(!path.exists());
    std::fs::write(&path, b"preserve").unwrap();
    assert!(check([path.clone().into_os_string()].into_iter()).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"preserve");
}
