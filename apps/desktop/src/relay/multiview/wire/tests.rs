use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
};

#[test]
fn room_monitor_negotiates_legacy_status_once_and_keeps_emergency_controls() {
    fallback(false);
    fallback(true);
}

fn fallback(protected: bool) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = Endpoint {
        address: listener.local_addr().unwrap(),
        token: "test".into(),
        detail: Default::default(),
    };
    let key = Key {
        room: 9,
        session: "show".into(),
    };
    let server = std::thread::spawn(move || {
        let unsupported = if protected { 1 } else { 2 };
        for attempt in 0..unsupported + 2 {
            let (mut socket, _) = listener.accept().unwrap();
            let mut buf = String::new();
            BufReader::new(&socket).read_line(&mut buf).unwrap();
            let req: serde_json::Value = serde_json::from_str(&buf).unwrap();
            assert_eq!(req["session_id"], "show");
            assert_eq!(req["room_id"], 9);
            assert_eq!(req["token"], "test");
            if attempt < unsupported {
                assert_eq!(req.get("health").is_some(), attempt == 0);
                assert_eq!(req["picture_policy"], true);
                // Previous workers close on an unknown request field.
                continue;
            }
            assert_eq!(req.get("picture_policy").is_some(), protected);
            assert!(req.get("health").is_none());
            let mut reply = json!({"format":1,"room":9,"session":"show","mode":"scene","source":"publishing",
                "scene":1,"scene_version":0,"scene_pending":false,"minimum_sample":0,
                "gate":{"revision":7,"active":false,"pending":false,"blocked":false,"fallback":false,"sample_48k":0},
                "outputs":[],"recording":"active","duration_ms":4500,
                "frames":[{"canvas":"portrait","sample_48k":1920,"captured_ms":now(),"jpeg":"private"}]});
            if protected {
                reply["picture_policy"] = json!({"mask_pending":false,"clean_only":"portrait"});
                reply["frames"][0]["canvas"] = "landscape".into();
            }
            writeln!(socket, "{reply}").unwrap();
        }
    });
    for _ in 0..2 {
        let r = endpoint.read(&key).unwrap();
        assert!(r.alerts.is_none());
        assert_eq!(r.picture_policy.is_some(), protected);
        assert_eq!(r.frames.len(), usize::from(protected));
        assert!(Change::from_report(&r).unwrap().cover);
        assert_eq!(r.duration_ms, 4500);
    }
    server.join().unwrap();
}
