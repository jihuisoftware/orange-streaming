use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::sync::{Mutex, OnceLock, mpsc};

struct Monitor {
    source: String,
    outputs: BTreeMap<String, Value>,
    events: mpsc::SyncSender<Value>,
}

static MONITOR: OnceLock<Mutex<Monitor>> = OnceLock::new();

pub fn init<'a>(ids: impl Iterator<Item = &'a str>) {
    let (events, incoming) = mpsc::sync_channel::<Value>(128);
    std::thread::spawn(move || {
        let mut out = io::stdout().lock();
        for event in incoming {
            if writeln!(out, "{event}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    });
    let outputs = ids
        .map(|id| {
            (
                id.to_owned(),
                json!({"destination":id,"enabled":true,"state":"waiting_source","media_bytes":0}),
            )
        })
        .collect();
    assert!(
        MONITOR
            .set(Mutex::new(Monitor {
                source: "idle".into(),
                outputs,
                events
            }))
            .is_ok()
    );
}

pub fn report(event: Value) {
    let mut monitor = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    if let Some(state) = event["source"].as_str() {
        monitor.source = state.to_owned();
        if state == "idle" {
            for output in monitor.outputs.values_mut() {
                output["state"] = if output["enabled"] == true {
                    "waiting_source"
                } else {
                    "stopped"
                }
                .into();
            }
        }
    }
    let idle = monitor.source == "idle";
    if let Some(output) = event["destination"]
        .as_str()
        .and_then(|id| monitor.outputs.get_mut(id))
    {
        for (key, value) in event.as_object().expect("event object") {
            output[key] = value.clone();
        }
        if event["state"].is_string() && event.get("error_kind").is_none() {
            output.as_object_mut().unwrap().remove("error_kind");
        }
        if idle && event["enabled"].is_boolean() {
            output["state"] = if event["enabled"] == true {
                "waiting_source"
            } else {
                "stopped"
            }
            .into();
        }
    }
    // Console capture is best effort. A stalled/closed UI pipe cannot stall a stream.
    let _ = monitor.events.try_send(event);
}

pub fn snapshot() -> Value {
    let m = MONITOR
        .get()
        .expect("initialized monitor")
        .lock()
        .expect("monitor lock");
    json!({"source":m.source,"destinations":m.outputs.values().collect::<Vec<_>>()})
}
