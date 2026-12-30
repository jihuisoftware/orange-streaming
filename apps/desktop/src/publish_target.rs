//! The independent workspace and legacy rooms share the same address rules.
//! Do not put a complete publishing URL or its query in a label or an error.
pub(crate) mod check;
use eframe::egui;
use orange_credentials::rtmps::TrustAnchor;
use orange_program::output::server_url;

pub(crate) fn ready(combined: &str, key: &str) -> Result<(), &'static str> {
    if !combined.is_empty() {
        return Err("有完整推流地址尚未拆分，请先拆分或取消填写");
    }
    if key.chars().any(char::is_control) || (!key.is_empty() && key.trim().is_empty()) {
        return Err("请核对推流码，不能只包含空格或带有控制字符");
    }
    let key = key.trim();
    if key.split_once("://").is_some_and(|(scheme, _)| {
        ["rtmp", "rtmps", "http", "https"]
            .iter()
            .any(|s| scheme.eq_ignore_ascii_case(s))
    }) {
        return Err("推流码中包含完整地址，请用完整推流地址填写");
    }
    Ok(())
}

pub(crate) fn split_publish_url(raw: &str) -> Result<(String, String), &'static str> {
    let raw = raw.trim();
    if raw.contains(['#', '\\']) || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("完整推流地址包含无效字符");
    }
    // Split only the path. Query values can contain additional slashes,
    // question marks and percent escapes and must reach RTMP byte-for-byte.
    let path = raw.split_once('?').map_or(raw, |(p, _)| p);
    let (server, name) = path.rsplit_once('/').ok_or("地址缺少流名")?;
    if name.is_empty() || matches!(name, "." | "..") {
        return Err("地址缺少有效流名");
    }
    let key = &raw[server.len() + 1..];
    let url = server_url(server, key)
        .map_err(|_| "请填写包含服务器、应用路径和流名的 RTMP 或 RTMPS 地址")?;
    Ok((url.to_string(), key.to_owned()))
}

/// A manual server change must never silently carry a previous credential to
/// another endpoint. A complete link replaces both fields together below.
pub(crate) fn server_input(
    ui: &mut egui::Ui,
    server: &mut String,
    key: &mut String,
    note: &mut String,
) -> egui::Response {
    let bound = !server.trim().is_empty() && !key.is_empty();
    let response = ui.add(
        egui::TextEdit::singleline(server)
            .desired_width(225.)
            .hint_text("rtmps://服务器/应用"),
    );
    if bound && response.changed() {
        key.clear();
        *note = "服务器地址已修改，请为该目标重新填写推流码。".into();
    }
    response
}

pub(crate) fn combined(
    ui: &mut egui::Ui,
    number: usize,
    raw: &mut String,
    server: &mut String,
    key: &mut String,
    note: &mut String,
) {
    ui.collapsing(format!("从完整推流地址填写目标 {number}"), |ui| {
        ui.weak("在这里粘贴完整地址。路径最后一段和签名参数将作为推流码，之前的路径作为应用名。");
        ui.add(
            egui::TextEdit::singleline(raw)
                .desired_width(ui.available_width())
                .password(true)
                .hint_text("rtmps://服务器/应用/流名"),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button("拆分并替换地址和推流码").clicked() {
                match split_publish_url(raw) {
                    Ok((new_server, new_key)) => {
                        *server = new_server;
                        *key = new_key;
                        raw.clear();
                        note.clear();
                    }
                    Err(e) => *note = e.into(),
                }
            }
            if ui.button("取消填写").clicked() {
                raw.clear();
                note.clear();
            }
        });
    });
    if let Err(e) = ready(raw, key) {
        ui.colored_label(ui.visuals().warn_fg_color, e);
    }
}

pub(crate) fn trust(
    ui: &mut egui::Ui,
    number: usize,
    server: &str,
    anchor: &mut Option<TrustAnchor>,
    note: &mut String,
) {
    let url = server_url(server.trim(), "check");
    if anchor.is_none() && !url.as_ref().is_ok_and(|u| u.scheme() == "rtmps") {
        return;
    }
    ui.collapsing(format!("TLS 信任设置 · 目标 {number}"), |ui| {
        if let Some(current) = anchor.as_ref() {
            ui.label(format!("专用 CA · {}", current.scope()));
            if let Ok(hash) = current.fingerprint() {
                ui.monospace(hash);
            }
            if ui.button("恢复系统信任").clicked() {
                *anchor = None;
                note.clear();
            }
        } else {
            ui.label("使用系统受信任的证书机构");
        }
        if let Ok(address) = &url
            && address.scheme() == "rtmps"
            && ui.button("为此主机和端口选择 CA 公共证书").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("X.509 公共证书", &["pem", "cer", "crt", "der"])
                .pick_file()
        {
            match TrustAnchor::import(address, &path) {
                Ok(selected) => {
                    *anchor = Some(selected);
                    note.clear();
                }
                Err(e) => *note = e.into(),
            }
        }
    });
    if let Some(current) = anchor.as_ref() {
        let valid = url
            .map_err(|_| "请检查绑定专用 CA 的推流地址")
            .and_then(|u| current.validate_scope(&u));
        if let Err(e) = valid {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
    }
}

pub(crate) fn endpoint(server: &str) -> Option<String> {
    let url = server_url(server.trim(), "check").ok()?;
    let port = url
        .port()
        .unwrap_or(if url.scheme() == "rtmps" { 443 } else { 1935 });
    Some(format!(
        "{} · {}:{port}",
        url.scheme().to_ascii_uppercase(),
        url.host_str()?
    ))
}
