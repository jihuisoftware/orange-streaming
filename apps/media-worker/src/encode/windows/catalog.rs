//! The saved identifier only selects a device returned by the current enumeration.
use super::*;
use sha2::{Digest, Sha256};

pub(super) struct Device {
    pub choice: Encoder,
    pub activation: IMFActivate,
    pub hardware: bool,
}

fn attribute(entry: &IMFActivate, key: &GUID) -> Option<String> {
    unsafe {
        let len = entry.GetStringLength(key).ok()? as usize;
        if !(1..=4096).contains(&len) {
            return None;
        }
        let mut name = vec![0; len + 1];
        entry.GetString(key, &mut name, None).ok()?;
        Some(String::from_utf16_lossy(&name[..len]).replace(char::is_control, ""))
    }
}

fn enumerate(hardware: bool) -> Result<Vec<Device>> {
    let mut entries = std::ptr::null_mut();
    let mut count = 0;
    let kind = |sub| MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: sub,
    };
    let mut result = vec![];
    let flag = if hardware {
        MFT_ENUM_FLAG_HARDWARE
    } else {
        MFT_ENUM_FLAG_SYNCMFT
    };
    unsafe {
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_ENCODER,
            flag | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&kind(MFVideoFormat_NV12)),
            Some(&kind(MFVideoFormat_H264)),
            &mut entries,
            &mut count,
        )?;
        if !entries.is_null() {
            for i in 0..count as usize {
                let Some(activation) = entries.add(i).read() else {
                    continue;
                };
                let Ok(class) = activation.GetGUID(&MFT_TRANSFORM_CLSID_Attribute) else {
                    continue;
                };
                let name = attribute(&activation, &MFT_FRIENDLY_NAME_Attribute)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "H.264".into());
                // Keep existing software IDs unchanged. Distinguish adapters without
                // writing the local device path to a room or exposing it to the UI.
                let (id, name) = if hardware {
                    let path = attribute(&activation, &MFT_ENUM_HARDWARE_URL_Attribute)
                        .unwrap_or_default();
                    let hash =
                        Sha256::digest(format!("hardware/{:032x}/{name}/{path}", class.to_u128()));
                    (
                        format!("{hash:x}")[..32].to_owned(),
                        format!("硬件 · {name}"),
                    )
                } else {
                    (format!("{:032x}", class.to_u128()), name)
                };
                if !result.iter().any(|d: &Device| d.choice.id == id) {
                    result.push(Device {
                        choice: Encoder { id, name },
                        activation,
                        hardware,
                    });
                }
            }
            ::windows::Win32::System::Com::CoTaskMemFree(Some(entries.cast()));
        }
    }
    Ok(result)
}
pub(super) fn list() -> Result<Vec<Device>> {
    let mut result = enumerate(false)?;
    result.extend(enumerate(true).unwrap_or_default());
    Ok(result)
}
pub(super) fn find(id: &str) -> Result<Device> {
    list()?
        .into_iter()
        .find(|e| e.choice.id.eq_ignore_ascii_case(id))
        .ok_or_else(|| "所选视频编码器不可用，请重新读取编码器".into())
}
