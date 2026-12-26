//! Exercise the remote-player branch with synthetic rows only. There is
//! no remote endpoint. The other lane never sends a single video frame.
use super::*;

pub(super) async fn verify(
    db: &tokio_postgres::Client,
    client: &Client,
    url: &str,
    key: &str,
    outsider: &str,
    show: i64,
) {
    db.execute(
        "INSERT INTO os_recovery_targets(schedule,generation,destination,canvas,loopback)
        VALUES($1,2,'first','landscape',false),($1,2,'second','portrait',false)",
        &[&show],
    )
    .await
    .unwrap();
    db.execute("UPDATE os_schedules SET state='sending',heartbeat=floor(extract(epoch FROM now())),ends=floor(extract(epoch FROM now()))+180 WHERE id=$1",&[&show]).await.unwrap();
    let mut status = json!({"delivery":[{"destination":"first","connection":1,"state":"sending",
        "transport":"rtmp","platform":"custom","video_age_ms":null}]});
    let request = json!({"operation":"viewer_check","generation":2,"id":show,
        "recognition":{"picture":"presenter","revision":null},
        "check":{"request_id":"a".repeat(32),"destination":"first","connection":1,
        "receiver":"platform_player","picture":true,"sound":true}});
    let query = json!({"operation":"console","id":show});
    for (video, status_age, expected) in [
        (None, 0, false),
        (Some(3200), 0, false),
        (Some(10), 4, false),
        (Some(1800), 2, false),
        (Some(7), 0, true),
    ] {
        status["delivery"][0]["video_age_ms"] = json!(video);
        db.execute("UPDATE os_control_status SET generation=2,value=$2::text::jsonb,received_at=clock_timestamp()-$3::integer*interval '1 second' WHERE schedule=$1",
            &[&show,&status.to_string(),&status_age]).await.unwrap();
        let console = ok(client, url, key, query.clone()).await;
        let r = &console["recovery"];
        assert_eq!(r["origin"], "unknown");
        let first = &r["targets"][0];
        assert_eq!(first["video_reported"], video.is_some());
        assert!(first["first_video_report_ms"].is_null());
        assert_eq!(first["offer"].is_object(), expected);
        assert_eq!(r["targets"][1]["video_reported"], false);
        assert!(r["targets"][1]["offer"].is_null());
        if !expected {
            assert_eq!(
                call(client, url, key, request.clone()).await.0,
                StatusCode::CONFLICT
            );
        }
    }
    assert_eq!(
        call(client, url, outsider, request.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    let platform = ok(client, url, key, request.clone()).await;
    let lane = &platform["recovery"]["targets"][0];
    assert!(lane["controlled"].is_null());
    assert_eq!(lane["platform"]["recognized"]["picture"], "presenter");
    assert!(lane["platform"]["elapsed_ms"].is_null());
    let mut local = request.clone();
    local["check"]["request_id"] = json!("b".repeat(32));
    local["check"]["receiver"] = json!("controlled_receiver");
    let both = ok(client, url, key, local).await;
    let both = &both["recovery"]["targets"][0];
    assert_eq!(both["platform"], lane["platform"]);
    assert_ne!(both["controlled"]["sequence"], both["platform"]["sequence"]);
    db.execute(
        "UPDATE os_schedules SET state='ended',ends=946685000 WHERE id=$1",
        &[&show],
    )
    .await
    .unwrap();
    let retry = ok(client, url, key, request).await;
    assert_eq!(
        retry["recovery"]["targets"][0]["platform"],
        lane["platform"]
    );
    assert!(retry["recovery"]["targets"][0]["offer"].is_null());
}
