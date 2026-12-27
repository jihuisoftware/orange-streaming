//! Verify the archive through the same booking, membership and draft APIs
//! as the operator. All bookings start in the future in a disposable cluster.
use super::*;
use orange_program::{
    rundown::reuse::Script,
    team::{
        Draft,
        versions::{Edition, PAGE, Page},
    },
};

pub(crate) async fn verify(dsn: &str, root: &Path) {
    let outsider = admin(dsn, "Other");
    let (_service, url) = start(dsn);
    let url = url.as_str();
    let c = &Client::builder().no_proxy().build().unwrap();
    let dir = root.join("versions");
    std::fs::create_dir(&dir).unwrap();
    let f = fixture(dsn, c, url, &dir, 74, &["rtmp://127.0.0.1:1/live".into()]).await;
    let owner = &f.token;
    let invite = |name, role| json!({"operation":"invite","invite":{"name":name,"role":role}});
    let editor = ok(c, url, owner, invite("Director", "operator")).await;
    let op = editor["token"].as_str().unwrap();
    let viewer = ok(c, url, owner, invite("Guest", "viewer")).await;
    let draft = json!({"title":"Source","opening":"Old opening","rundown":{
        "opening_gestures":[{"at_ms":0,"action":"blink"}],"looping":true,
        "materials":{"cards":[{"code":"QA","title":"Source product","facts":"private-facts","approved":true}]},
        "items":[{"title":"River","text":"Walk to the river."},{"title":"Park","text":"Walk to the park.",
            "kind":"closing","gestures":[{"at_ms":120,"action":"greet"}]}]}});
    let change = |room: i64, revision: i64, draft: Value| {
        json!({"operation":"update_room","id":room,
        "change":{"revision":revision,"draft":draft}})
    };
    ok(c, url, op, change(f.room, 1, draft.clone())).await;
    let when = now() + 3600;
    let mut ids = vec![];
    for i in 0..PAGE + 3 {
        let mut b = booking(&f, when + 90 * i as i64, 60, 3000 + i as u64);
        b["booking"]["revision"] = 2.into();
        let booked = ok(c, url, op, b).await;
        ids.push(booked["id"].as_i64().unwrap());
    }
    ok(c, url, op, json!({"operation":"stop_booking","id":ids[0]})).await;
    let changed = ok(
        c,
        url,
        op,
        change(
            f.room,
            2,
            json!({"title":"Edited","opening":"Changed","rundown":{}}),
        ),
    )
    .await;
    let dest=ok(c,url,op,json!({"operation":"create_room","request_id":format!("{:032x}",5000),
        "draft":{"title":"Destination","opening":"New opening","rundown":{
        "review_answers":true,"show_captions":true,"items":[{"title":"First","text":"Local words"}]}}})).await;
    let target = dest["id"].as_i64().unwrap();
    let page = |before: Option<i64>| json!({"operation":"programme_versions","room":f.room,"before":before});
    let get = |room, show| json!({"operation":"programme_version","room":room,"show":show});
    for action in [page(None), get(f.room, ids[0])] {
        assert_eq!(
            call(c, url, outsider["token"].as_str().unwrap(), action.clone())
                .await
                .0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(c, url, viewer["token"].as_str().unwrap(), action)
                .await
                .0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        call(c, url, op, get(target, ids[0])).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(c, url, op, page(Some(0))).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let raw = ok(c, url, op, page(None)).await;
    for hidden in ["Old opening", "Walk to", "private-facts", "gestures"] {
        assert!(!raw.to_string().contains(hidden));
    }
    let first: Page = serde_json::from_value(raw).unwrap();
    assert!(first.more && first.entries.len() == PAGE);
    let before = first.entries.last().unwrap().show;
    let rest: Page = serde_json::from_value(ok(c, url, op, page(Some(before))).await).unwrap();
    assert_eq!(rest.before, Some(before));
    assert!(!rest.more && rest.entries.len() == 3);
    let all: Vec<_> = first
        .entries
        .iter()
        .chain(&rest.entries)
        .map(|v| {
            assert!(v.revision == 2 && v.opening && v.title == "Source" && v.segments == 2);
            v.show
        })
        .collect();
    assert_eq!(all, ids.iter().rev().copied().collect::<Vec<_>>());
    let detail = ok(c, url, op, get(f.room, ids[0])).await;
    for hidden in [
        "private-facts",
        "materials",
        "presenters",
        "review_answers",
        "looping",
        "targets",
        "route",
    ] {
        assert!(!detail.to_string().contains(hidden));
    }
    let edition: Edition = serde_json::from_value(detail.clone()).unwrap();
    assert_eq!(edition.revision, 2);
    assert_eq!(edition.script.opening, "Old opening");
    let mut current: Draft = serde_json::from_value(dest["draft"].clone()).unwrap();
    let mut pick = edition.script.select_all();
    pick.checked[0] = false;
    pick.append = true;
    let existing = Script::capture(&current.opening, &current.rundown);
    edition
        .script
        .prepare(&existing, &pick)
        .unwrap()
        .install(&mut current.opening, &mut current.rundown);
    assert_eq!(current.title, "Destination");
    assert_eq!(current.rundown.items[1].gestures[0].at_ms, 120);
    assert!(
        current.rundown.review_answers && current.rundown.show_captions && !current.rundown.looping
    );
    assert!(current.rundown.materials.cards.is_empty());
    let write = change(target, 1, json!(current));
    let saved = ok(c, url, op, write.clone()).await;
    assert_eq!(saved["draft"]["rundown"]["items"][0]["title"], "First");
    assert_eq!(saved["draft"]["rundown"]["items"][1]["title"], "Park");
    assert_eq!(
        saved["draft"]["rundown"]["opening_gestures"][0]["action"],
        "blink"
    );
    assert_eq!(call(c, url, op, write).await.0, StatusCode::CONFLICT);
    assert_eq!(ok(c, url, owner, get(f.room, ids[0])).await, detail);
    assert_eq!(
        ok(c, url, op, json!({"operation":"room","id":f.room})).await,
        changed
    );
    let panel = std::env::var_os("ORANGE_TEST_VERSION_DESK");
    if let Some(test) = &panel {
        let status = std::process::Command::new(test)
            .args([
                "native_panel_reuses_a_frozen_programme",
                "--ignored",
                "--nocapture",
            ])
            .env(
                "ORANGE_TEST_TEAM_BASE",
                url.strip_suffix("/v1/team").unwrap(),
            )
            .env("ORANGE_TEST_TEAM_MEMBER", op)
            .env("LOCALAPPDATA", dir.join("desk"))
            .env("HOME", dir.join("desk"))
            .status()
            .unwrap();
        assert!(status.success());
        let ui_saved = ok(c, url, owner, json!({"operation":"room","id":target})).await;
        assert_eq!(ui_saved["revision"], 3);
        assert_eq!(
            ui_saved["draft"]["rundown"]["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(ui_saved["draft"]["rundown"]["items"][0]["title"], "River");
        assert_eq!(ui_saved["draft"]["title"], "Destination");
    }
    ok(c,url,owner,json!({"operation":"change_member","id":editor["id"],"change":{"role":"viewer","active":true}})).await;
    assert_eq!(
        call(c, url, op, get(f.room, ids[0])).await.0,
        StatusCode::FORBIDDEN
    );
    eprintln!(
        "Version team evidence {}",
        json!({"pages":[first.entries.len(),rest.entries.len()],
        "desktop_replaced_and_saved":panel.is_some(),"bookings":ids.len(),"cross_room_append":true,"revision_conflict":true,"source_unchanged":true,
        "cancelled_snapshot_reused":true,"outsider_denied":true,"viewer_denied":true,"wrong_room_denied":true,
        "downgrade_denied":true,"metadata_only_index":true,"content_only_detail":true})
    );
}
