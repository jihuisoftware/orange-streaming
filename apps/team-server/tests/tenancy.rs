use rand::{RngCore, rngs::OsRng};
#[path = "tenancy/assets.rs"]
mod assets;
#[path = "tenancy/maintenance.rs"]
mod maintenance;
#[path = "tenancy/packages.rs"]
mod packages;
#[path = "tenancy/preflight.rs"]
mod preflight;
#[path = "tenancy/queued_check.rs"]
mod queued_check;
#[path = "tenancy/scheduling.rs"]
mod scheduling;
#[path = "tenancy/shortlist.rs"]
mod shortlist;
#[path = "tenancy/usage_guard.rs"]
mod usage_guard;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    io::{BufRead, BufReader},
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command, Stdio},
};

fn run(cmd: &mut Command) {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
struct Cluster {
    bin: PathBuf,
    data: PathBuf,
}
impl Drop for Cluster {
    fn drop(&mut self) {
        let _ = Command::new(self.bin.join("pg_ctl"))
            .arg("-D")
            .arg(&self.data)
            .args(["-m", "fast", "-w", "stop"])
            .output();
    }
}
struct Service(Child);
fn server() -> Command {
    Command::new(
        std::env::var_os("ORANGE_TEST_TEAM_SERVER")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_orange-team-server").into()),
    )
}
impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn start(dsn: &str) -> (Service, String) {
    start_with(dsn, server())
}
fn start_with(dsn: &str, mut command: Command) -> (Service, String) {
    let mut child = command
        .env("ORANGE_DATABASE_URL", dsn)
        .env("ORANGE_TEAM_LISTEN", "127.0.0.1:0")
        .arg("serve")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let address = serde_json::from_str::<Value>(&line).unwrap()["listening"]
        .as_str()
        .unwrap()
        .to_owned();
    (Service(child), format!("http://{address}/v1/team"))
}
fn admin(dsn: &str, name: &str) -> Value {
    bootstrap(dsn, name, server())
}
fn bootstrap(dsn: &str, name: &str, mut bootstrap: Command) -> Value {
    let out = bootstrap
        .env("ORANGE_DATABASE_URL", dsn)
        .args(["create-team", name, "主管"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
async fn call(client: &Client, url: &str, token: &str, op: Value) -> (StatusCode, Value) {
    let response = client
        .post(url)
        .bearer_auth(token)
        .json(&op)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.bytes().await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
async fn ok(client: &Client, url: &str, token: &str, op: Value) -> Value {
    let method = op["operation"].as_str().unwrap_or("unknown").to_owned();
    let (status, body) = call(client, url, token, op).await;
    assert_eq!(status, StatusCode::OK, "team operation {method}");
    body["data"].clone()
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "starts a disposable password-authenticated PostgreSQL cluster and two successive real HTTP services"]
async fn postgres_membership_revocation_and_draft_isolation() {
    isolated_database(Exercise::Membership).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "explicit two-team endurance trial with local model, Mandarin voice, disposable PostgreSQL and FFmpeg receivers"]
async fn sustained_two_team_playout() {
    isolated_database(Exercise::Endurance).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "two packaged services, disposable PostgreSQL cluster and local synthetic comment collector"]
async fn postgres_shortlist_upgrade_concurrency_and_moderation() {
    isolated_database(Exercise::Shortlist).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "disposable PostgreSQL, packaged team playout, local Windows speech and two FFmpeg receivers"]
async fn postgres_team_reply_approval_without_model_calls() {
    isolated_database(Exercise::Replies).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "disposable PostgreSQL, local Ollama model, Mandarin speech, two loopback receivers"]
async fn postgres_model_answer_history_rejects_withdrawn_approval() {
    isolated_database(Exercise::AnswerHistory).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "isolated PostgreSQL, synthetic comments, Mandarin voice, looping tone and two FFmpeg receivers"]
async fn postgres_team_withdrawal_releases_only_the_selected_answer() {
    isolated_database(Exercise::Withdrawals).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "isolated PostgreSQL, packaged service and loopback supervisors"]
async fn postgres_programme_versions_are_scoped_and_reusable() {
    isolated_database(Exercise::Versions).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "isolated PostgreSQL, two local playout supervisors and FFmpeg receivers"]
async fn postgres_team_media_fades_follow_the_leased_scene() {
    isolated_database(Exercise::MediaFade).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "current HTTP service with two 0.2.153 nodes, isolated PostgreSQL and FFmpeg"]
async fn postgres_team_media_return_with_legacy_playout() {
    isolated_database(Exercise::LegacyMedia).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "temporary PostgreSQL, three playout workers and two native desktop clients"]
async fn postgres_team_multiview_tracks_two_rooms_and_transfer() {
    isolated_database(Exercise::Multiview).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "schema upgrade, temporary PostgreSQL, live output failure and native desk"]
async fn postgres_team_alerts_persist_acknowledgement_and_recovery() {
    isolated_database(Exercise::Alerts).await;
}
#[path = "tenancy/room_usage.rs"]
mod room_usage;
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "starts a temporary PostgreSQL cluster and an isolated team service"]
async fn postgres_room_usage_totals_ignore_show_pagination_and_isolate_teams() {
    isolated_database(Exercise::RoomUsage).await;
}
#[path = "tenancy/series.rs"]
mod series;
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "starts a private PostgreSQL cluster and local team service"]
async fn postgres_repeated_bookings_are_atomic_and_idempotent() {
    isolated_database(Exercise::Series).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "isolated PostgreSQL, two local nodes, Mandarin narration and local FFmpeg receivers"]
async fn postgres_series_starts_and_ends_only_the_uncancelled_occurrences() {
    isolated_database(Exercise::SeriesPlayout).await;
}

#[path = "tenancy/database.rs"]
mod database;
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "requires PostgreSQL tools and a schema 27 team package"]
async fn postgres_capacity_upgrade_from_schema_27() {
    isolated_database(Exercise::CapacityUpgrade).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "requires PostgreSQL tools and the previous team package, starts only disposable local services"]
async fn postgres_database_preflight_and_controlled_upgrade() {
    isolated_database(Exercise::Database).await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "disposable PostgreSQL, team HTTP service and optional native operator"]
async fn postgres_node_maintenance_impact_is_scoped_and_read_only() {
    isolated_database(Exercise::Maintenance).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "disposable PostgreSQL, packaged team server and optional desktop"]
async fn postgres_saved_package_check_is_read_only_and_scoped() {
    isolated_database(Exercise::Packages).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "isolated PostgreSQL, packaged team service, optional desktop"]
async fn postgres_queued_check_uses_frozen_packages_and_current_nodes() {
    isolated_database(Exercise::QueuedCheck).await;
}

enum Exercise {
    QueuedCheck,
    Packages,
    Maintenance,
    Database,
    CapacityUpgrade,
    SeriesPlayout,
    Series,
    RoomUsage,
    Alerts,
    Multiview,
    LegacyMedia,
    MediaFade,
    Versions,
    Withdrawals,
    AnswerHistory,
    Replies,
    Membership,
    Endurance,
    Shortlist,
}

async fn isolated_database(exercise: Exercise) {
    let bin =
        PathBuf::from(std::env::var_os("ORANGE_TEST_PG_BIN").expect("set ORANGE_TEST_PG_BIN"));
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("cluster");
    let pwfile = dir.path().join("init.pw");
    let pw = format!("{:016x}{:016x}", OsRng.next_u64(), OsRng.next_u64());
    std::fs::write(&pwfile, &pw).unwrap();
    run(Command::new(bin.join("initdb"))
        .arg("-D")
        .arg(&data)
        .args([
            "-A",
            "scram-sha-256",
            "-U",
            "orange",
            "--locale=C",
            "--encoding=UTF8",
            "--pwfile",
        ])
        .arg(&pwfile));
    std::fs::remove_file(pwfile).unwrap();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let opts = format!("-p {port} -h 127.0.0.1");
    // Windows Postgres inherits pg_ctl handles. Pipe-based capture would wait for
    // the database daemon to exit before allowing the client tests to start.
    let started = Command::new(bin.join("pg_ctl"))
        .arg("-D")
        .arg(&data)
        .arg("-l")
        .arg(dir.path().join("pg.log"))
        .args([
            OsStr::new("-o"),
            OsStr::new(&opts),
            OsStr::new("-w"),
            OsStr::new("start"),
        ])
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(started.success());
    let _cluster = Cluster {
        bin: bin.clone(),
        data,
    };
    let tool = |name: &str, user: &str, password: &str| {
        let mut cmd = Command::new(bin.join(name));
        cmd.env("PGHOST", "127.0.0.1")
            .env("PGPORT", port.to_string())
            .env("PGUSER", user)
            .env("PGPASSWORD", password)
            .env("PGSSLMODE", "disable");
        cmd
    };
    let app_pw = format!("{:016x}{:016x}", OsRng.next_u64(), OsRng.next_u64());
    let mut psql = tool("psql", "orange", &pw)
        .args(["-X", "-v", "ON_ERROR_STOP=1", "-d", "postgres"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    std::io::Write::write_all(
        &mut psql.stdin.take().unwrap(),
        format!(
            "CREATE ROLE studio LOGIN NOSUPERUSER NOCREATEROLE NOCREATEDB PASSWORD '{app_pw}';\n"
        )
        .as_bytes(),
    )
    .unwrap();
    assert!(psql.wait().unwrap().success());
    run(tool("createdb", "orange", &pw).args(["-O", "studio", "orange_live"]));
    let dsn = format!("postgresql://studio:{app_pw}@127.0.0.1:{port}/orange_live?sslmode=disable");
    if matches!(exercise, Exercise::QueuedCheck) {
        queued_check::verify(&dsn).await;
        return;
    }
    if matches!(exercise, Exercise::Packages) {
        packages::verify(&dsn).await;
        return;
    }
    if matches!(exercise, Exercise::Maintenance) {
        maintenance::verify(&dsn, dir.path()).await;
        return;
    }
    if matches!(exercise, Exercise::CapacityUpgrade) {
        database::capacity_upgrade(&dsn);
        return;
    }
    if matches!(exercise, Exercise::Database) {
        database::verify(&dsn).await;
        return;
    }
    if matches!(exercise, Exercise::SeriesPlayout) {
        let tools = PathBuf::from(
            std::env::var_os("ORANGE_TEST_SERIES_TOOLS").expect("set ORANGE_TEST_SERIES_TOOLS"),
        );
        scheduling::series_playout::verify(&dsn, &tools, dir.path()).await;
        return;
    }
    if matches!(exercise, Exercise::Series) {
        series::verify(&dsn).await;
        return;
    }
    if matches!(exercise, Exercise::RoomUsage) {
        room_usage::verify(&dsn).await;
        return;
    }
    if matches!(exercise, Exercise::Alerts) {
        scheduling::alerts::verify(&dsn, dir.path()).await;
        return;
    }
    if matches!(exercise, Exercise::Multiview) {
        scheduling::multiview::verify(&dsn, dir.path()).await;
        return;
    }
    if matches!(exercise, Exercise::MediaFade | Exercise::LegacyMedia) {
        scheduling::media_fade::verify(&dsn, dir.path(), matches!(exercise, Exercise::LegacyMedia))
            .await;
        return;
    }
    if matches!(exercise, Exercise::Versions) {
        scheduling::versions::verify(&dsn, dir.path()).await;
        return;
    }
    if matches!(exercise, Exercise::Withdrawals) {
        scheduling::withdrawals::verify(&dsn, dir.path()).await;
        return;
    }
    if matches!(exercise, Exercise::AnswerHistory) {
        scheduling::answers::verify(&dsn, dir.path()).await;
        return;
    }
    if matches!(exercise, Exercise::Replies) {
        scheduling::replies::verify(&dsn, dir.path()).await;
        return;
    }
    if matches!(exercise, Exercise::Shortlist) {
        shortlist::verify(&dsn).await;
        return;
    }
    if matches!(exercise, Exercise::Endurance) {
        scheduling::endurance::verify(&dsn, dir.path()).await;
        return;
    }
    let first_server = std::env::var_os("ORANGE_TEST_OLD_TEAM_SERVER")
        .map(Command::new)
        .unwrap_or_else(server);
    let a = bootstrap(&dsn, "动物台", first_server);
    let client = Client::builder().no_proxy().build().unwrap();
    let legacy = if let Some(old) = std::env::var_os("ORANGE_TEST_OLD_TEAM_SERVER") {
        let version = tool("psql", "studio", &app_pw)
            .args([
                "-X",
                "-At",
                "-d",
                "orange_live",
                "-c",
                "SELECT max(version) FROM os_schema",
            ])
            .output()
            .unwrap();
        let version = String::from_utf8_lossy(&version.stdout);
        if matches!(
            version.trim(),
            "2" | "3"
                | "4"
                | "5"
                | "6"
                | "7"
                | "8"
                | "9"
                | "10"
                | "11"
                | "12"
                | "13"
                | "14"
                | "15"
                | "16"
                | "17"
                | "18"
                | "19"
                | "20"
                | "21"
                | "22"
                | "23"
                | "24"
                | "25"
        ) {
            Some((
                version.trim() == "2",
                scheduling::legacy(&dsn, &client, dir.path(), &old).await,
            ))
        } else {
            None
        }
    } else {
        None
    };
    let b = admin(&dsn, "卡通台");
    let (service, url) = start(&dsn);
    if let Some((unmetered, (token, room, month))) = legacy {
        let bill = ok(
            &client,
            &url,
            &token,
            json!({"operation":"usage","month":month,"room":room}),
        )
        .await;
        assert_eq!(bill["unknown"], i64::from(unmetered));
        assert_eq!(
            bill["lines"][0]["coverage"],
            if unmetered { "unmetered" } else { "unstarted" }
        );
        assert_eq!(bill["lines"][0]["programme_fen_hour"].is_null(), unmetered);
        eprintln!(
            "Previous installed service's cancelled show retained its original billing coverage after upgrade."
        );
    }
    let a_key = a["token"].as_str().unwrap();
    let b_key = b["token"].as_str().unwrap();
    preflight::verify(&dsn, &client, &url, b_key).await;
    usage_guard::verify(&dsn, &client, &url, b_key).await;
    let invite = |name, role| json!({"operation":"invite","invite":{"name":name,"role":role}});
    let operator = ok(&client, &url, a_key, invite("制作", "operator")).await;
    let viewer = ok(&client, &url, a_key, invite("审看", "viewer")).await;
    let op = operator["token"].as_str().unwrap();
    let read = viewer["token"].as_str().unwrap();
    let draft = json!({"title":"狐狸房间","opening":"柏树","rundown":{"items":[{"title":"开场","text":"你好"}]}});
    let create = json!({"operation":"create_room","request_id":"deadbeef0123456789abcdef01234567","draft":draft});
    let alpha = ok(&client, &url, op, create.clone()).await;
    assert_eq!(
        ok(&client, &url, op, create.clone()).await["id"],
        alpha["id"]
    );
    let beta = ok(&client, &url, b_key, create.clone()).await;
    let room = |id: &Value| json!({"operation":"room","id":id});
    let change = |id: &Value| json!({"operation":"update_room","id":id,"change":{"revision":1,"draft":draft}});
    assert_eq!(
        ok(&client, &url, read, room(&alpha["id"])).await["draft"]["opening"],
        "柏树"
    );
    for operation in [room(&beta["id"]), change(&beta["id"])] {
        assert_eq!(
            call(&client, &url, op, operation).await.0,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        call(&client, &url, read, create.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&client, &url, op, json!({"operation":"members"}))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let change_member = |id: &Value, role, active| json!({"operation":"change_member","id":id,"change":{"role":role,"active":active}});
    assert_eq!(
        call(
            &client,
            &url,
            a_key,
            change_member(&b["id"], "viewer", false)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &client,
            &url,
            a_key,
            change_member(&a["id"], "viewer", true)
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let (one, two) = tokio::join!(
        call(&client, &url, op, change(&alpha["id"])),
        call(&client, &url, op, change(&alpha["id"]))
    );
    assert!(
        [one.0, two.0].contains(&StatusCode::OK) && [one.0, two.0].contains(&StatusCode::CONFLICT)
    );
    let events = json!({"operation":"events","after":0});
    let feed = ok(&client, &url, b_key, events.clone()).await;
    assert_eq!(feed.as_array().unwrap().len(), 2);
    assert_eq!(feed[1]["subject"], beta["id"]);
    let workspace = json!({"operation":"workspace"});
    let visible = ok(&client, &url, read, workspace.clone()).await;
    assert_eq!(visible["rooms"].as_array().unwrap().len(), 1);
    assert_eq!(visible["rooms"][0]["id"], alpha["id"]);
    let library_item = assets::isolation(&client, &url, a_key, op, read, b_key, &alpha["id"]).await;
    let scene = scheduling::scenes::isolation(&client, &url, op, read, b_key).await;
    scheduling::scenes::resume::pending(&client, &url, op, a_key).await;
    let saved_feed = ok(&client, &url, b_key, events.clone()).await;
    ok(
        &client,
        &url,
        a_key,
        change_member(&operator["id"], "viewer", true),
    )
    .await;
    scheduling::scenes::resume::demoted(&client, &url, op).await;
    assert_eq!(
        call(&client, &url, op, create.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    ok(
        &client,
        &url,
        a_key,
        change_member(&operator["id"], "viewer", false),
    )
    .await;
    scheduling::scenes::resume::revoked(&client, &url, op, &scene).await;
    drop(service);
    let (_service, url) = start(&dsn);
    assert_eq!(
        assets::get(&client, &url, op, &library_item).await.status(),
        StatusCode::UNAUTHORIZED
    );
    for operation in [workspace, events, room(&alpha["id"]), create] {
        assert_eq!(
            call(&client, &url, op, operation).await.0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        ok(&client, &url, read, room(&alpha["id"])).await["revision"],
        3
    );
    let backup = dir.path().join("team.dump");
    run(tool("pg_dump", "studio", &app_pw)
        .args([
            "-Fc",
            "--exclude-table-data=public.os_previews",
            "-d",
            "orange_live",
            "-f",
        ])
        .arg(&backup));
    run(tool("createdb", "orange", &pw).args(["-O", "studio", "orange_restore"]));
    run(tool("pg_restore", "studio", &app_pw)
        .args([
            "--exit-on-error",
            "--no-owner",
            "--role=studio",
            "-d",
            "orange_restore",
        ])
        .arg(&backup));
    let (_restored, restored_url) = start(&dsn.replace("/orange_live?", "/orange_restore?"));
    scheduling::scenes::restored(&client, &restored_url, read, op, &scene).await;
    let restored = assets::get(&client, &restored_url, read, &library_item).await;
    assert_eq!(restored.status(), StatusCode::OK);
    assert_eq!(
        orange_avatar::Pack::from_bundle(&restored.bytes().await.unwrap())
            .unwrap()
            .digest(),
        library_item
    );
    let trail = ok(
        &client,
        &restored_url,
        read,
        json!({"operation":"events","after":0}),
    )
    .await;
    let trail = trail.as_array().unwrap();
    assert!(
        trail
            .iter()
            .any(|e| e["action"] == "role_changed" && e["detail"] == "operator → viewer")
    );
    assert!(
        trail
            .iter()
            .any(|e| e["action"] == "member_revoked" && e["detail"] == "viewer → revoked")
    );
    assert!(!serde_json::to_string(trail).unwrap().contains(read));
    assert_eq!(
        ok(&client, &restored_url, read, room(&alpha["id"])).await["revision"],
        3
    );
    assert_eq!(
        call(&client, &restored_url, op, json!({"operation":"workspace"}))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&client, &restored_url, b_key, room(&alpha["id"]))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ok(
            &client,
            &restored_url,
            b_key,
            json!({"operation":"events","after":0})
        )
        .await,
        saved_feed
    );
    if let Some(test) = std::env::var_os("ORANGE_TEST_DESKTOP_PANEL") {
        let artist = ok(
            &client,
            &restored_url,
            a_key,
            json!({"operation":"invite","invite":{"name":"制作验收","role":"operator"}}),
        )
        .await;
        #[cfg(windows)]
        let rehearsal = Command::new(&test)
            .args([
                "native_presenter_edits_survive_room_changes_and_speak",
                "--ignored",
                "--nocapture",
            ])
            .env("ORANGE_TEST_PRESENTER_PROFILE", "isolated")
            .env("LOCALAPPDATA", dir.path().join("presenter-rehearsal"))
            .status()
            .unwrap();
        #[cfg(windows)]
        assert!(
            rehearsal.success(),
            "native presenter editor and rehearsal failed"
        );
        let status = Command::new(test)
            .args([
                "native_panel_reads_live_team_and_room",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "ORANGE_TEST_TEAM_BASE",
                restored_url.strip_suffix("/v1/team").unwrap(),
            )
            .env("ORANGE_TEST_TEAM_MEMBER", read)
            .env(
                "ORANGE_TEST_PUBLISH_MEMBER",
                artist["token"].as_str().unwrap(),
            )
            .env("LOCALAPPDATA", dir.path().join("native-viewer"))
            .env("HOME", dir.path().join("native-viewer"))
            .status()
            .unwrap();
        assert!(
            status.success(),
            "native team panel did not read the authorized room"
        );
    }
    eprintln!(
        "Two PostgreSQL teams, scoped events and drafts, concurrent edit, role downgrade and persisted revocation passed."
    );
    if let Some(tools) = std::env::var_os("ORANGE_TEST_PROGRAMME_TOOLS") {
        scheduling::programme::verify(
            &dsn,
            &client,
            &url,
            dir.path(),
            &PathBuf::from(tools),
            b_key,
        )
        .await;
    }
    if let Some(tools) = std::env::var_os("ORANGE_TEST_TRANSFER_TOOLS") {
        scheduling::transfer::verify(
            &dsn,
            &client,
            &url,
            dir.path(),
            &PathBuf::from(tools),
            b_key,
        )
        .await;
    }
    if let Some(tools) = std::env::var_os("ORANGE_TEST_DISPATCH_TOOLS") {
        scheduling::dispatch::verify(&dsn, &client, &url, dir.path(), &PathBuf::from(tools)).await;
    }
    if let Some(tools) = std::env::var_os("ORANGE_TEST_SCENE_TOOLS") {
        scheduling::scenes::verify(&dsn, &client, &url, dir.path(), &PathBuf::from(tools)).await;
    }
    if let Some(ffmpeg) = std::env::var_os("FFMPEG_BIN") {
        scheduling::verify(&dsn, &PathBuf::from(ffmpeg), dir.path()).await;
    }
}
