use super::{Buffer, Devices, Duration, Instant, Kind, Mutex, Resampler, Weak};
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::Audio::*,
        System::{
            Com::{
                CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ,
                StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
            },
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
    },
    core::{GUID, HSTRING, Interface, PWSTR},
};
type Result<T> = std::result::Result<T, &'static str>;
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
fn open() -> Result<(Apartment, IMMDeviceEnumerator)> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| "音频线程初始化失败")?;
    let apartment = Apartment;
    let endpoints = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|_| "无法访问音频设备")?;
    Ok((apartment, endpoints))
}
fn flow(kind: Kind) -> EDataFlow {
    match kind {
        Kind::Microphone => eCapture,
        Kind::System => eRender,
    }
}
fn take_string(p: PWSTR) -> windows::core::Result<String> {
    let text = unsafe { p.to_string() };
    unsafe { CoTaskMemFree(Some(p.0.cast())) };
    Ok(text?)
}
fn name(device: &IMMDevice) -> windows::core::Result<String> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ)?;
        let mut prop = store.GetValue(&PKEY_Device_FriendlyName)?;
        let text = PropVariantToStringAlloc(&prop);
        let _ = PropVariantClear(&mut prop);
        take_string(text?)
    }
}
pub(super) fn devices(kind: Kind) -> Result<Devices> {
    let (_apt, endpoints) = open()?;
    let mut devices = vec![];
    unsafe {
        let list = endpoints
            .EnumAudioEndpoints(flow(kind), DEVICE_STATE_ACTIVE)
            .map_err(|_| "无法读取音频设备列表")?;
        for i in 0..list.GetCount().map_err(|_| "无法读取设备数量")? {
            if let Ok(device) = list.Item(i)
                && let Ok(id) = device.GetId().and_then(take_string)
            {
                let title = name(&device).unwrap_or_else(|_| format!("设备 {}", i + 1));
                devices.push((id, title));
            }
        }
    }
    Ok(devices)
}

struct MixFormat(*mut WAVEFORMATEX);
impl Drop for MixFormat {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) }
    }
}
#[derive(Clone, Copy)]
enum Samples {
    Float,
    S16,
    S24,
    S32,
}
struct Format {
    rate: u32,
    channels: usize,
    bytes: usize,
    samples: Samples,
}
impl Format {
    fn read(format: &MixFormat) -> Result<Self> {
        if format.0.is_null() {
            return Err("缺少设备混音格式");
        }
        let native = unsafe { format.0.read_unaligned() };
        let tag = if native.wFormatTag == 0xfffe && native.cbSize >= 22 {
            let sub = unsafe {
                format
                    .0
                    .cast::<WAVEFORMATEXTENSIBLE>()
                    .read_unaligned()
                    .SubFormat
            };
            if sub == GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71) {
                3
            } else if sub == GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71) {
                1
            } else {
                return Err("不支持此设备混音格式");
            }
        } else {
            native.wFormatTag
        };
        let samples = match (tag, native.wBitsPerSample) {
            (3, 32) => Samples::Float,
            (1, 16) => Samples::S16,
            (1, 24) => Samples::S24,
            (1, 32) => Samples::S32,
            _ => return Err("仅支持 PCM 和 32 位浮点音频"),
        };
        let channels = usize::from(native.nChannels);
        let bytes = usize::from(native.wBitsPerSample) / 8;
        let rate = native.nSamplesPerSec;
        if !(8000..=192000).contains(&rate)
            || !(1..=16).contains(&channels)
            || bytes * channels != usize::from(native.nBlockAlign)
        {
            return Err("设备采样率、通道数或对齐方式无效");
        }
        Ok(Self {
            rate,
            channels,
            bytes,
            samples,
        })
    }
    fn mono(&self, frame: &[u8]) -> f32 {
        let mut sum = 0.;
        for b in frame.chunks_exact(self.bytes) {
            let sample = match self.samples {
                Samples::Float => f32::from_le_bytes(b.try_into().unwrap()),
                Samples::S16 => f32::from(i16::from_le_bytes(b.try_into().unwrap())) / 32768.,
                Samples::S24 => i32::from_le_bytes([0, b[0], b[1], b[2]]) as f32 / 2147483648.,
                Samples::S32 => i32::from_le_bytes(b.try_into().unwrap()) as f32 / 2147483648.,
            };
            if sample.is_finite() {
                sum += sample.clamp(-1., 1.);
            }
        }
        sum / self.channels as f32
    }
}

pub(super) fn capture(kind: Kind, id: &str, slot: &Weak<Mutex<Buffer>>) -> Result<()> {
    let (_apt, endpoints) = open()?;
    let device =
        unsafe { endpoints.GetDevice(&HSTRING::from(id)) }.map_err(|_| "所选音频设备不可用")?;
    let endpoint: IMMEndpoint = device.cast().map_err(|_| "无法确认设备类型")?;
    if unsafe { endpoint.GetDataFlow() }.ok() != Some(flow(kind)) {
        return Err("设备类型不符");
    }
    let client: IAudioClient =
        unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|_| "无法激活音频设备，请检查权限")?;
    let format = MixFormat(unsafe { client.GetMixFormat() }.map_err(|_| "无法读取设备混音格式")?);
    let fmt = Format::read(&format)?;
    let flags = if kind == Kind::System {
        AUDCLNT_STREAMFLAGS_LOOPBACK
    } else {
        0
    };
    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            flags,
            1_000_000,
            0,
            format.0,
            None,
        )
    }
    .map_err(|_| "无法初始化音频输入，请检查权限和占用")?;
    let reader: IAudioCaptureClient =
        unsafe { client.GetService() }.map_err(|_| "无法创建音频读取器")?;
    let max = unsafe { client.GetBufferSize() }.map_err(|_| "无法读取音频缓冲区大小")?;
    let mut resampler = Resampler::default();
    let mut converted = Vec::new();
    if slot.strong_count() == 0 {
        return Ok(());
    }
    unsafe { client.Start() }.map_err(|_| "无法启动所选音频设备")?;
    if let Some(cell) = slot.upgrade() {
        cell.lock().unwrap().opened();
    }
    while slot.strong_count() != 0 {
        if unsafe { reader.GetNextPacketSize() }.map_err(|_| "音频设备已断开")? == 0 {
            std::thread::sleep(Duration::from_millis(4));
            continue;
        }
        let (mut ptr, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
        unsafe { reader.GetBuffer(&mut ptr, &mut count, &mut flags, None, None) }
            .map_err(|_| "读取音频包失败")?;
        if count == 0 {
            continue;
        }
        let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
        let reset = flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0;
        if count > max || count > fmt.rate || (!silent && ptr.is_null()) {
            let _ = unsafe { reader.ReleaseBuffer(count) };
            return Err("音频设备返回无效数据");
        }
        if reset {
            resampler = Resampler::default();
        }
        converted.clear();
        if silent {
            for _ in 0..count {
                resampler.push(0., fmt.rate, &mut converted);
            }
        } else {
            let stride = fmt.bytes * fmt.channels;
            // The validated interleaved packet is borrowed only until ReleaseBuffer.
            let bytes = unsafe { std::slice::from_raw_parts(ptr, count as usize * stride) };
            for frame in bytes.chunks_exact(stride) {
                resampler.push(fmt.mono(frame), fmt.rate, &mut converted);
            }
        }
        unsafe { reader.ReleaseBuffer(count) }.map_err(|_| "音频设备已断开")?;
        if let Some(shared) = slot.upgrade() {
            shared
                .lock()
                .unwrap()
                .submit(&converted, Instant::now(), reset);
        }
    }
    let _ = unsafe { client.Stop() };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mono_conversion_supports_stereo_and_signed_formats() {
        let f = Format {
            rate: 48000,
            bytes: 4,
            channels: 2,
            samples: Samples::Float,
        };
        assert_eq!(
            f.mono(&[1f32.to_le_bytes(), (-0.5f32).to_le_bytes()].concat()),
            0.25
        );
        assert_eq!(
            f.mono(&[f32::NAN.to_le_bytes(), 0f32.to_le_bytes()].concat()),
            0.
        );
        let signed = Format {
            bytes: 3,
            channels: 1,
            samples: Samples::S24,
            ..f
        };
        assert_eq!(signed.mono(&[0, 0, 128]), -1.);
    }
}
