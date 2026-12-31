use super::*;
use rusqlite::Connection;
use serde_json::json;

#[test]
fn network_path_survives_reconnect_and_redacts_untrusted_fields() {
    let mut db = Connection::open_in_memory().unwrap();
    let tx = db.transaction().unwrap();
    tx.execute_batch("CREATE TABLE broadcast_targets(session TEXT,id TEXT,PRIMARY KEY(session,id));
        INSERT INTO broadcast_targets VALUES('one','route'),('two','route');
        CREATE TABLE viewer_checks(seq INTEGER PRIMARY KEY, at INTEGER, contents TEXT,session TEXT,target TEXT);").unwrap();
    tx.execute_batch(SCHEMA).unwrap();
    let path = json!({"ipv6":false,"attempts":2,"selected":2,"lookup_ms":3,"tcp_ms":257});
    let first = Sample::read(&json!({"connection":1,"state":"sending","quality":{"network":path}}))
        .unwrap();
    assert_eq!(first.save(&tx, "one", "route", 300, 4096).unwrap(), 4096);
    let mut other = path.clone();
    other["ipv6"] = true.into();
    let close = Sample::read(
        &json!({"completed_bytes":5012,"completed_connection":1,"completed_network":other}),
    )
    .unwrap();
    // The first accepted observation belongs to the connection for life.
    assert_eq!(close.save(&tx, "one", "route", 900, 5012).unwrap(), 916);
    assert_eq!(close.save(&tx, "one", "route", 900, 5012).unwrap(), 0);
    close.save(&tx, "two", "route", 900, 5012).unwrap();
    // Recover from the final count when the first report was missed.
    Sample::read(&json!({"completed_bytes":31,"completed_connection":2,"completed_network":other}))
        .unwrap()
        .save(&tx, "one", "route", 950, 31)
        .unwrap();
    let mut injected = path.clone();
    injected["peer"] = "private-host".into();
    let mut invalid = path.clone();
    invalid["selected"] = 3.into();
    for (number, value) in [(3, injected), (4, invalid), (5, Value::Null)] {
        let sample = Sample::read(
            &json!({"connection":number,"state":"sending","quality":{"network":value}}),
        )
        .unwrap();
        sample.save(&tx, "one", "route", 1000, 42).unwrap();
    }
    let summary = load(&tx, "one", "route").unwrap();
    assert_eq!(summary.total, 5);
    assert_eq!(summary.unchecked, 5);
    assert!(summary.recent[..3].iter().all(|s| s.network.is_none()));
    assert!(summary.recent[3].network.unwrap().ipv6);
    assert_eq!(
        serde_json::to_value(summary.recent[4].network).unwrap(),
        path
    );
    assert!(
        load(&tx, "two", "route").unwrap().recent[0]
            .network
            .unwrap()
            .ipv6
    );
    let mut out = vec![];
    export(&tx, "one", "route", "masked", &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert_eq!(text.matches("\"network\"").count(), 2);
    assert!(!text.contains("private-host") && !text.contains("route"));
    // A previous database version has the connection rows alone.
    tx.execute_batch("DROP TABLE output_network_paths;")
        .unwrap();
    tx.execute_batch(SCHEMA).unwrap();
    let older = load(&tx, "one", "route").unwrap();
    assert_eq!(older.total, 5);
    assert!(older.recent.iter().all(|c| c.network.is_none()));
}
