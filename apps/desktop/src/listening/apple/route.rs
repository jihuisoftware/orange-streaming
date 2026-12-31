//! Core Audio HAL discovery and per-engine playback routing. No system
//! property is written and device identifiers stay in the current process.
use super::{
    Result,
    route::{self, Endpoint},
};
use objc2_audio_toolbox::{
    AudioUnitGetProperty, AudioUnitSetProperty, kAudioOutputUnitProperty_CurrentDevice,
    kAudioUnitScope_Global,
};
use objc2_avf_audio::AVAudioEngine;
use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectPropertyAddress,
    kAudioDevicePropertyDeviceIsAlive, kAudioDevicePropertyDeviceUID, kAudioDevicePropertyStreams,
    kAudioHardwarePropertyDefaultOutputDevice, kAudioHardwarePropertyDevices,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal,
    kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
};
use objc2_core_foundation::{CFRetained, CFString};
use std::{
    ptr::{self, NonNull},
    time::{Duration, Instant},
};

const SYSTEM: u32 = kAudioObjectSystemObject as u32;
const CHANGED: &str = "播放设备已切换或断开，请检查耳机后重新开启监听";
const WORD: u32 = size_of::<u32>() as u32;
fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: kAudioObjectPropertyElementMain,
    }
}
fn bytes(object: u32, mut property: AudioObjectPropertyAddress) -> Option<u32> {
    let mut size = 0;
    // HAL writes one UInt32 and does not retain the address.
    let code = unsafe {
        AudioObjectGetPropertyDataSize(
            object,
            NonNull::from(&mut property),
            0,
            ptr::null(),
            NonNull::from(&mut size),
        )
    };
    (code == 0).then_some(size)
}
fn number(object: u32, selector: u32) -> Option<u32> {
    let mut property = address(selector, kAudioObjectPropertyScopeGlobal);
    let mut value = 0u32;
    let mut size = WORD;
    // Both the default output ID and the alive flag are UInt32 values.
    let code = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&mut property),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    (code == 0 && size == WORD).then_some(value)
}
pub(super) fn default_id() -> Result<u32> {
    number(SYSTEM, kAudioHardwarePropertyDefaultOutputDevice)
        .filter(|id| *id != 0)
        .ok_or_else(|| "无法确认 Mac 默认播放设备".into())
}
fn text(id: u32, selector: u32) -> Option<String> {
    let mut property = address(selector, kAudioObjectPropertyScopeGlobal);
    let mut value = ptr::null_mut::<CFString>();
    let mut size = size_of_val(&value) as u32;
    // Device UID and object name both return a caller-owned CFStringRef.
    let code = unsafe {
        AudioObjectGetPropertyData(
            id,
            NonNull::from(&mut property),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    if code != 0 || size as usize != size_of_val(&value) {
        return None;
    }
    let owned = unsafe { CFRetained::from_raw(NonNull::new(value)?) };
    let s = owned.to_string();
    (!s.trim().is_empty()).then_some(s)
}
fn uid(id: u32) -> Option<String> {
    if id == 0 || number(id, kAudioDevicePropertyDeviceIsAlive) != Some(1) {
        return None;
    }
    text(id, kAudioDevicePropertyDeviceUID)
}
fn endpoint(id: u32) -> Option<Endpoint> {
    let streams = bytes(
        id,
        address(kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput),
    )?;
    if streams < WORD || !streams.is_multiple_of(WORD) {
        return None;
    }
    let uid = uid(id)?;
    let name = text(id, kAudioObjectPropertyName).unwrap_or_else(|| format!("Mac 音频输出 #{id}"));
    Some(Endpoint { id, uid, name })
}
fn devices() -> Result<Vec<Endpoint>> {
    let mut property = address(
        kAudioHardwarePropertyDevices,
        kAudioObjectPropertyScopeGlobal,
    );
    let size = bytes(SYSTEM, property)
        .filter(|n| *n <= 4096 * WORD && n.is_multiple_of(WORD))
        .ok_or("无法读取 Mac 播放设备")?;
    if size == 0 {
        return Ok(Vec::new());
    }
    let mut ids = vec![0u32; (size / WORD) as usize];
    let mut actual = size;
    // Device enumeration can race hot-plug. Trust only the returned count
    // within the original allocation. A growing list needs a new scan.
    let code = unsafe {
        AudioObjectGetPropertyData(
            SYSTEM,
            NonNull::from(&mut property),
            0,
            ptr::null(),
            NonNull::from(&mut actual),
            NonNull::from(ids.as_mut_slice()).cast(),
        )
    };
    if code != 0 || actual > size || !actual.is_multiple_of(WORD) {
        return Err("播放设备列表已变化，请刷新".into());
    }
    ids.truncate((actual / WORD) as usize);
    Ok(ids.into_iter().filter_map(endpoint).collect())
}
pub(super) fn outputs() -> Result<super::Devices> {
    Ok(route::choices(&devices()?))
}
fn current(engine: &AVAudioEngine) -> Result<u32> {
    let mut actual = 0u32;
    let mut size = WORD;
    // Borrow the output unit only while its node and engine are retained.
    let node = unsafe { engine.outputNode() };
    let unit = unsafe { node.audioUnit() };
    if unit.is_null() {
        return Err(CHANGED.into());
    }
    let status = unsafe {
        AudioUnitGetProperty(
            unit,
            kAudioOutputUnitProperty_CurrentDevice,
            kAudioUnitScope_Global,
            0,
            NonNull::from(&mut actual).cast(),
            NonNull::from(&mut size),
        )
    };
    if status != 0 || size != WORD || actual == 0 {
        return Err(CHANGED.into());
    }
    Ok(actual)
}

pub(super) struct Route {
    pub endpoint: Endpoint,
    follow_default: bool,
    checked: Instant,
}
impl Route {
    pub fn bind(engine: &AVAudioEngine, wanted: &str) -> Result<Self> {
        let follow_default = wanted.is_empty();
        let default = follow_default.then(default_id).transpose()?;
        let endpoint = route::select(devices()?, wanted, default).ok_or(CHANGED)?;
        if !follow_default {
            let node = unsafe { engine.outputNode() };
            let unit = unsafe { node.audioUnit() };
            if unit.is_null() {
                return Err(CHANGED.into());
            }
            // CurrentDevice is scoped to this output unit. Bind before
            // reading the hardware format or connecting the player.
            let status = unsafe {
                AudioUnitSetProperty(
                    unit,
                    kAudioOutputUnitProperty_CurrentDevice,
                    kAudioUnitScope_Global,
                    0,
                    ptr::from_ref(&endpoint.id).cast(),
                    WORD,
                )
            };
            if status != 0 {
                return Err("无法使用指定的 Mac 播放设备，请重新选择".into());
            }
        }
        let route = Self {
            endpoint,
            follow_default,
            checked: Instant::now(),
        };
        route.verify(engine)?;
        Ok(route)
    }
    pub fn verify(&self, engine: &AVAudioEngine) -> Result<()> {
        let actual = current(engine)?;
        let default = self.follow_default.then(default_id).transpose()?;
        if !self
            .endpoint
            .matches(actual, &uid(actual).ok_or(CHANGED)?, default)
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }
    pub fn before_write(&mut self, engine: &AVAudioEngine) -> Result<()> {
        if self.checked.elapsed() >= Duration::from_millis(400) {
            self.verify(engine)?;
            self.checked = Instant::now();
        } else if current(engine)? != self.endpoint.id {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}
