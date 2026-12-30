//! A compact room overview from the durable event stream. Use only typed
//! fields. Never copy raw details, private scene titles or chat into a label.
use orange_program::scene::{automation, playlist};

pub(super) fn summary(kind: &str, detail: &str) -> Option<String> {
    match kind {
        "auto_scene" => {
            let event: automation::Event = serde_json::from_str(detail).ok()?;
            if !event.valid()
                || !matches!(
                    event.phase,
                    automation::Phase::Armed | automation::Phase::Triggered
                )
            {
                return None;
            }
            Some(format!(
                "{} · 场景 #{} · {}",
                event.action_label(),
                event.target,
                event.trigger.label()
            ))
        }
        "playlist" => {
            use playlist::Phase;
            let event: playlist::Event = serde_json::from_str(detail).ok()?;
            if !event.valid()
                || !matches!(
                    event.phase,
                    Phase::Loading
                        | Phase::Ready
                        | Phase::Paused
                        | Phase::Resumed
                        | Phase::Retimed
                        | Phase::Early
                        | Phase::Released
                        | Phase::Triggered
                        | Phase::Applied
                        | Phase::FinalHold
                        | Phase::KeepLive
                        | Phase::Stopping
                )
            {
                return None;
            }
            let stop = if event.finish_after.is_some()
                && !matches!(event.phase, Phase::FinalHold | Phase::Stopping)
            {
                " · 末项自动下播"
            } else {
                ""
            };
            Some(format!(
                "场景轮播 · 第 {} 轮 · {}/{} · 场景 #{} · {}{}{}{}{stop}",
                event.round,
                event.index,
                event.total,
                event.target,
                event.phase.label(),
                event.timing_label(),
                if event.awaiting_operator {
                    " · 等待手动切场"
                } else {
                    ""
                },
                event
                    .start
                    .filter(|s| s.fired_unix_ms.is_none())
                    .map(|s| format!(" · {}", s.at.label()))
                    .unwrap_or_default()
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::{db, event, lease, now, running};
    use rusqlite::params;
    use serde_json::json;
    #[test]
    fn two_active_room_summaries_follow_only_the_latest_valid_plan() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = db(dir.path()).unwrap();
        let a = "a".repeat(32);
        let b = "b".repeat(32);
        let guards = [&a, &b].map(|id| {
            let f = lease(dir.path(), id).unwrap();
            f.try_lock().unwrap();
            f
        });
        for (room, id) in [(1, &a), (2, &b)] {
            conn.execute(
                "INSERT INTO broadcasts(id,room_id,revision,title,actor,mode,opening,started,seen)
                VALUES(?1,?2,1,'private-title','scene','scene','',?3,?3)",
                params![id, room, now()],
            )
            .unwrap();
        }
        let cut = json!({"effect":"cut","duration_ms":0});
        let mut once = json!({"revision":1,"origin_version":0,"target":5,"trigger":{"kind":"after","seconds":10},
            "transition":cut,"phase":"armed","armed_48k":10,"sample_48k":10,"triggered_48k":null,"early":false});
        let mut list = json!({"revision":2,"run":1,"round":1,"rounds":2,"index":1,"total":3,"target":8,"version":0,
            "sample_48k":1920,"phase":"paused","transition":cut,"wait":null,"finish_after":{"kind":"seconds","seconds":3}});
        let tx = conn.transaction().unwrap();
        event(&tx, &a, now(), "", "auto_scene", &once.to_string()).unwrap();
        event(&tx, &b, now(), "", "playlist", &list.to_string()).unwrap();
        for _ in 0..230 {
            event(&tx, &a, now(), "", "other", "private-data").unwrap();
        }
        tx.commit().unwrap();
        let read = || {
            running(dir.path())
                .unwrap()
                .into_iter()
                .map(|r| r.scene_plan)
                .collect::<Vec<_>>()
        };
        let status = read();
        assert!(status[0].as_ref().unwrap().contains("场景 #5"));
        assert!(status[1].as_ref().unwrap().contains("已暂停轮播"));
        assert!(status[1].as_ref().unwrap().contains("末项自动下播"));
        assert!(!format!("{status:?}").contains("private"));
        conn.execute("UPDATE broadcasts SET lost=1 WHERE room_id=1", [])
            .unwrap();
        conn.execute("UPDATE broadcasts SET seen=0 WHERE room_id=2", [])
            .unwrap();
        assert_eq!(read(), [None, None]);
        conn.execute("UPDATE broadcasts SET lost=0,seen=?1", [now()])
            .unwrap();
        once["phase"] = "cancelled".into();
        list["phase"] = "complete".into();
        list["finish_after"] = serde_json::Value::Null;
        let tx = conn.transaction().unwrap();
        event(&tx, &a, now(), "", "auto_scene", &once.to_string()).unwrap();
        event(&tx, &b, now(), "", "playlist", &list.to_string()).unwrap();
        tx.commit().unwrap();
        assert_eq!(read(), [None, None]);
        let tx = conn.transaction().unwrap();
        once["phase"] = "armed".into();
        event(&tx, &a, now(), "", "auto_scene", &once.to_string()).unwrap();
        event(&tx, &a, now(), "", "playlist", "private-corrupt-data").unwrap();
        once["target"] = 0.into();
        event(&tx, &b, now(), "", "auto_scene", &once.to_string()).unwrap();
        tx.commit().unwrap();
        assert_eq!(read(), [None, None]);
        drop(guards);
        assert!(read().is_empty());
    }
}
