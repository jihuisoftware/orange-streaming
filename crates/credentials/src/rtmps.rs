use base64::{Engine, engine::general_purpose::STANDARD};
use native_tls::{Certificate, Protocol, TlsConnector};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path};
use url::Url;

const MAX_DER: usize = 12 * 1024;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustAnchor {
    authority: String,
    certificate: String,
}
fn authority(url: &Url) -> Result<String, &'static str> {
    if url.scheme() != "rtmps" {
        return Err("专用 CA 仅适用于 RTMPS 目的地");
    }
    Ok(format!(
        "{}:{}",
        url.host_str().ok_or("RTMPS 地址缺少主机")?,
        url.port().unwrap_or(443)
    ))
}
fn der(bytes: &[u8]) -> Result<Certificate, &'static str> {
    // Only one DER SEQUENCE may be imported. Ignore neither appended keys nor extra certificates.
    if bytes.len() < 4 || bytes.len() > MAX_DER || bytes[0] != 0x30 {
        return Err("需要单个 X.509 公共证书");
    }
    let length = bytes[1] as usize;
    let (offset, len) = if length < 128 {
        (2, length)
    } else {
        let n = length - 128;
        if !(1..=2).contains(&n) || bytes[2] == 0 {
            return Err("证书 DER 长度无效");
        }
        let len = bytes[2..2 + n]
            .iter()
            .fold(0usize, |v, b| v * 256 + usize::from(*b));
        if len < 128 {
            return Err("证书 DER 编码无效");
        }
        (2 + n, len)
    };
    if offset + len != bytes.len() {
        return Err("证书包含多余或缺失的数据");
    }
    Certificate::from_der(bytes).map_err(|_| "无法读取 X.509 证书")
}
impl TrustAnchor {
    pub fn import(url: &Url, path: &Path) -> Result<Self, &'static str> {
        let owner = authority(url)?;
        let mut input = vec![];
        let limit = MAX_DER * 2;
        std::fs::File::open(path)
            .map_err(|_| "无法打开 CA 文件")?
            .take(limit as u64 + 1)
            .read_to_end(&mut input)
            .map_err(|_| "读取 CA 文件失败")?;
        if input.len() > limit {
            return Err("CA 文件过大");
        }
        let bytes = if input.first() == Some(&0x30) {
            input
        } else {
            let value = std::str::from_utf8(&input)
                .map_err(|_| "CA 文件不是 PEM 或 DER")?
                .trim();
            let content = value
                .strip_prefix("-----BEGIN CERTIFICATE-----")
                .and_then(|s| s.strip_suffix("-----END CERTIFICATE-----"))
                .ok_or("需要单个公共 PEM 证书")?;
            STANDARD
                .decode(content.split_ascii_whitespace().collect::<String>())
                .map_err(|_| "公共证书 PEM 内容无效")?
        };
        der(&bytes)?;
        Ok(Self {
            authority: owner,
            certificate: STANDARD.encode(bytes),
        })
    }
    pub fn scope(&self) -> &str {
        &self.authority
    }
    pub fn fingerprint(&self) -> Result<String, &'static str> {
        Ok(format!("{:x}", Sha256::digest(self.bytes()?)))
    }
    fn bytes(&self) -> Result<Vec<u8>, &'static str> {
        if self.certificate.len() > MAX_DER.div_ceil(3) * 4 {
            return Err("CA 证书超过大小上限");
        }
        STANDARD
            .decode(&self.certificate)
            .map_err(|_| "无效的 CA 证书编码")
    }
    /// Check an edited address without reparsing the certificate on every UI
    /// frame. The worker still validates the full certificate before use.
    pub fn validate_scope(&self, url: &Url) -> Result<(), &'static str> {
        if self.authority != authority(url)? {
            return Err("地址主机或端口已改变，请重新选择 CA 或恢复系统信任");
        }
        Ok(())
    }
    pub fn validate(&self, url: &Url) -> Result<Certificate, &'static str> {
        self.validate_scope(url)?;
        der(&self.bytes()?)
    }
}
pub fn connector(url: &Url, anchor: Option<&TrustAnchor>) -> Result<TlsConnector, &'static str> {
    authority(url)?;
    let mut builder = TlsConnector::builder();
    builder.min_protocol_version(Some(Protocol::Tlsv12));
    if let Some(anchor) = anchor {
        builder
            .disable_built_in_roots(true)
            .add_root_certificate(anchor.validate(url)?);
    }
    builder.build().map_err(|_| "无法初始化 RTMPS 证书验证")
}
