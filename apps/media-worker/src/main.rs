mod captions;
mod config;
mod encode;
mod ingest;
mod listen;
mod live_voice;
mod meter;
mod monitor;
mod native;
mod output;
mod playout;
mod rtmp;
mod supervisor;

use config::Config;
use ingest::Room;
use serde::Deserialize;
use std::io::{self, BufRead, Read};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;

#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    MonitorFeed {
        canvas: orange_program::canvas::Canvas,
    },
    ViewerCheck {
        check: orange_program::viewing::Check,
    },
    Review {
        generation: u64,
        text: Option<String>,
    },
    Script {
        request_id: String,
        revision: u64,
        operation: playout::Control,
    },
    Ask {
        request_id: String,
        model: String,
        question: String,
    },
    Speak {
        request_id: String,
        text: String,
    },
    Interrupt,
    SetEnabled {
        id: String,
        enabled: bool,
    },
    Snapshot {
        #[serde(default)]
        canvas: Option<orange_program::canvas::Canvas>,
        #[serde(default)]
        preview: bool,
    },
    Shutdown,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OperatorCommand {
    receipt: i64,
    operator_command: Command,
    valid_until_ms: u64,
}

fn control(cmd: Command, room: &Room, stop: &watch::Sender<bool>) -> serde_json::Value {
    if matches!(cmd, Command::Speak { .. } | Command::Ask { .. })
        && room.voice.is_some()
        && !monitor::accepts_native_cues()
    {
        return serde_json::json!({"error":"native programme is not ready"});
    }
    match cmd {
        Command::MonitorFeed { .. } => {
            serde_json::json!({"error":"use authenticated session management"})
        }
        Command::ViewerCheck { .. } => {
            serde_json::json!({"error":"use authenticated session management"})
        }
        Command::Review { generation, text } => match room
            .voice
            .as_ref()
            .ok_or("not a character programme")
            .and_then(|v| v.review(generation, text))
        {
            Ok(()) => serde_json::json!({"reviewed":generation}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::Script {
            request_id,
            revision,
            operation,
        } => match room
            .script
            .as_ref()
            .ok_or("no programme")
            .and_then(|p| p.command(request_id, revision, operation))
        {
            Ok(ack) => serde_json::json!({"revision":ack}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::Ask {
            request_id,
            model,
            question,
        } => match room
            .voice
            .as_ref()
            .ok_or("not a character programme")
            .and_then(|v| {
                let id = v.submit(
                    request_id,
                    live_voice::Prompt::Ask { model, question },
                    false,
                )?;
                if v.waiting_for_approval(id)
                    && let Some(p) = &room.script
                {
                    p.release_input_hold();
                }
                Ok(id)
            }) {
            Ok(id) => serde_json::json!({"generation":id}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::Speak { request_id, text } => match room
            .voice
            .as_ref()
            .ok_or("not a character programme")
            .and_then(|v| v.submit(request_id, live_voice::Prompt::Say(text), false))
        {
            Ok(id) => serde_json::json!({"generation":id}),
            Err(e) => serde_json::json!({"error":e}),
        },
        Command::Interrupt => {
            if let Some(v) = &room.voice {
                if let Some(script) = &room.script {
                    script.hold();
                }
                let generation = v.cancel();
                serde_json::json!({"interrupted":true,"generation":generation})
            } else {
                serde_json::json!({"error":"not a character programme"})
            }
        }
        Command::Snapshot { preview, canvas } => {
            let mut s = monitor::snapshot(preview, canvas);
            if let Some(p) = &room.script {
                s["rundown"] = p.snapshot();
            }
            s
        }
        Command::Shutdown => {
            stop.send_replace(true);
            serde_json::json!({"stopping":true})
        }
        Command::SetEnabled { id, enabled } => {
            let Some(i) = room.config.destinations.iter().position(|d| d.id == id) else {
                return serde_json::json!({"error":"unknown destination ID"});
            };
            room.switches[i].send_if_modified(|old| {
                let changed = *old != enabled;
                *old = enabled;
                changed
            });
            let event = serde_json::json!({"destination":id,"enabled":enabled});
            monitor::report(event.clone());
            event
        }
    }
}

async fn management(
    mut socket: TcpStream,
    room: Arc<Room>,
    stop: watch::Sender<bool>,
) -> io::Result<()> {
    let mut buf = Vec::new();
    let count = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        BufReader::new((&mut socket).take(8193)).read_until(b'\n', &mut buf),
    )
    .await??;
    if count > 8192 || buf.last() != Some(&b'\n') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut value: serde_json::Value =
        serde_json::from_slice(&buf).map_err(|_| io::ErrorKind::InvalidInput)?;
    let object = value.as_object_mut().ok_or(io::ErrorKind::InvalidInput)?;
    let token = object
        .remove("token")
        .ok_or(io::ErrorKind::PermissionDenied)?;
    if token.as_str().is_none() || token.as_str() != room.config.control_token.as_deref() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let expected = object.remove("session_id");
    let cmd = serde_json::from_value(value).map_err(|_| io::ErrorKind::InvalidInput)?;
    if !matches!(cmd, Command::Snapshot { .. })
        && let Some(spec) = &room.config.session
        && expected.as_ref().and_then(serde_json::Value::as_str) != Some(spec.id.as_str())
    {
        socket.write_all(b"{\"error\":\"stale session\"}\n").await?;
        return Ok(());
    }
    if let Command::MonitorFeed { canvas } = cmd {
        if let Some(spec) = &room.config.session
            && room.config.native.is_some()
            && room
                .config
                .destinations
                .iter()
                .any(|d| d.canvas.unwrap_or_default() == canvas)
        {
            return room.listen.serve(socket, &spec.id, canvas).await;
        }
        return socket
            .write_all(b"{\"error\":\"no native monitor feed\"}\n")
            .await;
    }
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        management_reply(socket, room, stop, cmd),
    )
    .await?
}
async fn management_reply(
    mut socket: TcpStream,
    room: Arc<Room>,
    stop: watch::Sender<bool>,
    cmd: Command,
) -> io::Result<()> {
    if let Command::ViewerCheck { check } = cmd {
        let reply = if let Some(spec) = room.config.session.clone() {
            tokio::task::spawn_blocking(move || {
                match orange_sessions::user_data().and_then(|dir| {
                    orange_sessions::observe_viewer(&dir, spec.room_id, &spec.id, &check, || {
                        monitor::connection_is_sending(&check.destination, check.connection)
                    })
                }) {
                    Ok(entry) => {
                        monitor::viewed(&entry);
                        serde_json::json!({"observation":entry})
                    }
                    Err(_) => serde_json::json!({"error":"核验未保存，请刷新连接后重试"}),
                }
            })
            .await
            .map_err(io::Error::other)?
        } else {
            serde_json::json!({"error":"该场次没有持久记录"})
        };
        socket.write_all(format!("{reply}\n").as_bytes()).await?;
        return Ok(());
    }
    let shutdown = matches!(cmd, Command::Shutdown);
    if shutdown {
        // Acknowledge before stopping the listener and cancelling its in-flight handlers.
        socket.write_all(b"{\"stopping\":true}\n").await?;
        stop.send_replace(true);
    } else {
        let reply = control(cmd, &room, &stop);
        socket.write_all(format!("{reply}\n").as_bytes()).await?;
    }
    Ok(())
}

fn line(input: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    let size = input.take(256 * 1024 + 1).read_line(&mut line)?;
    if size > 256 * 1024 {
        return Err(io::Error::other("control message too large"));
    }
    Ok((size > 0).then_some(line))
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let raw = line(&mut io::stdin().lock())?
        .ok_or(io::Error::other("expected configuration on stdin"))?;
    let supervised = std::env::args().nth(1).as_deref() == Some("--supervised");
    let invalid = |_| io::Error::other("invalid worker configuration");
    let raw = raw.trim_start_matches('\u{feff}');
    let (config, lease) = if supervised {
        let first: supervisor::Initial = serde_json::from_str(raw).map_err(invalid)?;
        (
            first.config,
            Some(supervisor::watchdog(first.lease_until_ms)?),
        )
    } else {
        (serde_json::from_str::<Config>(raw).map_err(invalid)?, None)
    };
    config.validate().map_err(io::Error::other)?;
    let listener = TcpListener::bind(config.listen).await?;
    let admin = if config.control_token.is_some() {
        Some(
            TcpListener::bind(
                config
                    .control_listen
                    .unwrap_or_else(|| "127.0.0.1:0".parse().unwrap()),
            )
            .await?,
        )
    } else {
        None
    };
    let control_addr = admin.as_ref().map(TcpListener::local_addr).transpose()?;
    let mut history = if let Some(spec) = &config.session {
        let mut targets = Vec::new();
        for d in &config.destinations {
            let url = d.url().map_err(io::Error::other)?;
            let mut target = orange_sessions::Target::new(
                d.id.clone(),
                url.host_str().unwrap_or_default().into(),
                url.as_str(),
                &d.stream_key,
            );
            target.canvas = config.native.as_ref().map(|_| d.canvas.unwrap_or_default());
            target.platform = d.platform;
            target.ca_sha256 = d
                .trust_anchor
                .as_ref()
                .map(|a| a.fingerprint())
                .transpose()
                .map_err(io::Error::other)?;
            targets.push(target);
        }
        Some(
            orange_sessions::Journal::begin_programme(
                &orange_sessions::user_data().map_err(io::Error::other)?,
                spec,
                if config.native.is_some() {
                    "native"
                } else {
                    "external"
                },
                config.native.as_ref().map_or("", |s| s.opening.as_str()),
                config
                    .native
                    .as_ref()
                    .map(|s| &s.rundown)
                    .unwrap_or(&orange_program::rundown::Rundown::default()),
                &targets,
            )
            .map_err(io::Error::other)?,
        )
    } else {
        None
    };
    monitor::init(
        config.destinations.iter().map(|d| d.id.as_str()),
        config.session.as_ref().map(|s| s.id.clone()),
        history.as_ref().map(|s| s.reporter()),
    );
    let switches = config
        .destinations
        .iter()
        .map(|_| watch::channel(true).0)
        .collect();
    let (script, voice) = if let Some(source) = &config.native {
        let profile = source
            .rundown
            .presenters
            .get(source.asset.content_digest().map_err(io::Error::other)?)
            .cloned()
            .unwrap_or_default();
        (
            playout::Player::new(&source.opening, &source.rundown, profile.voice.clone()),
            Some(live_voice::Voice::start(
                source.name.clone(),
                std::time::Duration::from_secs(u64::from(source.rundown.insert_wait_secs)),
                source.rundown.materials.clone(),
                source.rundown.review_answers,
                profile,
            )?),
        )
    } else {
        (None, None)
    };
    let room = Arc::new(Room {
        listen: listen::Hub::new(),
        script,
        voice,
        config,
        switches,
        publisher: Semaphore::new(1),
    });
    let controls = Arc::clone(&room);
    let (stop, mut stopped) = watch::channel(false);
    // A closed control pipe leaves a healthy live session running until explicit shutdown.
    let keepalive = stop.clone();
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(Some(message)) = line(&mut input) {
            if let Some(lease) = &lease
                && let Ok(renew) = serde_json::from_str::<supervisor::Renew>(&message)
            {
                supervisor::renew(lease, renew);
                continue;
            }
            if supervised && let Ok(msg) = serde_json::from_str::<OperatorCommand>(&message) {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                let fresh = now < u128::from(msg.valid_until_ms)
                    && matches!(
                        msg.operator_command,
                        Command::Ask { .. }
                            | Command::Speak { .. }
                            | Command::Review { .. }
                            | Command::Interrupt
                    );
                let accepted = fresh
                    && control(msg.operator_command, &controls, &stop)
                        .get("error")
                        .is_none();
                monitor::report(
                    serde_json::json!({"operator_ack":{"id":msg.receipt,"accepted":accepted}}),
                );
                continue;
            }
            match serde_json::from_str(&message) {
                Ok(cmd) => {
                    let _ = control(cmd, &controls, &stop);
                }
                Err(_) => eprintln!("invalid worker command"),
            }
        }
        if supervised {
            std::process::exit(75);
        }
    });
    monitor::report(
        serde_json::json!({"listening":listener.local_addr()?.to_string(),"control":control_addr}),
    );
    let metered = supervised && room.config.native.is_some();
    if metered {
        meter::init(room.config.destinations.iter().map(|d| d.id.as_str()));
    }
    let usage_task = metered.then(|| {
        tokio::spawn(async {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                meter::publish(false);
            }
        })
    });
    let mut clients = JoinSet::new();
    let native_session = if let Some(source) = room.config.native.clone() {
        monitor::report(serde_json::json!({"mode":"native","source":"preparing"}));
        Some(tokio::spawn(native::run(
            Arc::clone(&room),
            source,
            stopped.clone(),
        )))
    } else {
        None
    };
    let slots = Arc::new(Semaphore::new(8));
    let admin_slots = Arc::new(Semaphore::new(8));
    let reason = loop {
        tokio::select! {
            _ = stopped.changed() => break "operator_stop",
            _ = tokio::signal::ctrl_c() => break "process_stop",
            Some(_) = clients.join_next() => (),
            accepted = async {
                match &admin {
                    Some(listener)=>listener.accept().await,
                    None=>std::future::pending().await,
                }
            } => {
                let Ok((socket,_)) = accepted else{break "listener_error";};
                if let Ok(slot)=Arc::clone(&admin_slots).try_acquire_owned() {
                    let room=Arc::clone(&room);
                    let stop=keepalive.clone();
                    clients.spawn(async move {
                        let _slot=slot;
                        let _=management(socket,room,stop).await;
                    });
                }
            }
            conn = listener.accept() => {
                let Ok((socket,_)) = conn else{break "listener_error";};
                if native_session.is_some(){drop(socket);continue;}
                if let Ok(slot) = Arc::clone(&slots).try_acquire_owned() {
                    let room = Arc::clone(&room);
                    clients.spawn(async move {
                        let _slot = slot;
                        let result = ingest::receive(socket,room).await;
                        monitor::report(serde_json::json!({"ingest_connection":"closed","error_kind":result.err().map(|e|format!("{:?}",e.kind()))}));
                    });
                }
            }
        }
    };
    keepalive.send_replace(true);
    clients.shutdown().await;
    if let Some(job) = native_session {
        let _ = job.await;
    }
    if let Some(script) = &room.script {
        script.shutdown();
    }
    if let Some(journal) = history.as_mut() {
        journal.close(reason).map_err(io::Error::other)?;
    }
    if let Some(task) = usage_task {
        task.abort();
        meter::publish(true);
    }
    Ok(())
}
