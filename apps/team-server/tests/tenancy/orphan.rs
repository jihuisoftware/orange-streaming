//! With no workers left on the affected team, service-side maintenance
//! must release the old output claims, but only after the safety interval.
use super::*;
pub(super) async fn verify(
    dsn: &str,
    c: &Client,
    url: &str,
    tmp: &Path,
    tools: &Path,
    root: &Path,
) {
    let (db, driver) = tokio_postgres::connect(dsn, tokio_postgres::NoTls)
        .await
        .unwrap();
    let pump = tokio::spawn(driver);
    let policy = db
        .query_one(
            "SELECT os_publisher_live(t-29,NULL),os_publisher_live(t-32,NULL),
        os_publisher_live(t,clock_timestamp()-interval '8 seconds'),
        os_publisher_live(t,clock_timestamp()-interval '10 seconds')
        FROM (SELECT floor(extract(epoch FROM clock_timestamp()))::bigint t) p",
            &[],
        )
        .await
        .unwrap();
    for (i, expected) in [true, false, true, false].into_iter().enumerate() {
        assert_eq!(policy.get::<_, bool>(i), expected);
    }
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let mut receivers = receivers(tools, root, &servers, "orphan");
    let mut f = fixture(dsn, c, url, tmp, 32, &servers).await;
    let main = publish(c, url, &f.token, SAMPLE).await;
    let pick =
        json!({"operation":"choose_scenes","id":f.room,"revision":1,"scene":main,"backup":null});
    ok(c, url, &f.token, pick).await;
    let mut book = booking(&f, 0, 75, 320);
    book["booking"]["revision"] = json!(2);
    let show = ok(c, url, &f.token, book).await;
    let id = &show["id"];
    let key = id.as_i64().unwrap();
    wait_state(c, url, &f, id, "sending").await;
    wait_outputs(c, url, &f, id, None).await;
    sleep(Duration::from_millis(1250)).await;
    let lost = Instant::now();
    f._agents.clear();
    let mut saw_held = false;
    loop {
        let row=db.query_one("SELECT state,(SELECT count(*) FROM os_live_outputs WHERE schedule=$1),
            (SELECT count(*) FROM os_previews WHERE schedule=$1),
            (SELECT count(*) FROM os_control_status WHERE schedule=$1),
            (SELECT floor(extract(epoch FROM lost_at-last_grant_at)*1000)::bigint FROM os_playout_runs WHERE schedule=$1 AND generation=1)
            FROM os_schedules WHERE id=$1",&[&key]).await.unwrap();
        let state = row.get::<_, &str>(0);
        let count = row.get::<_, i64>(1);
        if state == "queued" {
            assert!(saw_held);
            assert_eq!(count, 0);
            assert_eq!(row.get::<_, i64>(2), 0);
            assert_eq!(row.get::<_, i64>(3), 0);
            let elapsed = row.get::<_, i64>(4);
            assert!((9000..20000).contains(&elapsed));
            eprintln!(
                "No-runner recovery: three claims kept until expiry, released at {elapsed} ms, legacy grace verified"
            );
            break;
        }
        assert_eq!(state, "sending");
        assert_eq!(count, 3);
        if lost.elapsed() > Duration::from_secs(5) {
            saw_held = true;
        }
        assert!(
            lost.elapsed() < Duration::from_secs(20),
            "orphaned outputs were not released"
        );
        sleep(Duration::from_millis(200)).await;
    }
    end(&mut receivers).await;
    let stopped = ok(
        c,
        url,
        &f.token,
        json!({"operation":"stop_booking","id":id}),
    )
    .await;
    assert_eq!(stopped["state"], "interrupted");
    pump.abort();
}
