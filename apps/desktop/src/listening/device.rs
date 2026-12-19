use super::Result;
use orange_program::monitor_feed::{RATE, SAMPLES};
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::Audio::*,
        System::Com::{
            CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ,
            StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
        },
    },
    core::{HSTRING, PWSTR},
};

fn enumerator() -> Result<IMMDeviceEnumerator> {
    Ok(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? })
}
fn owned_string(p: PWSTR) -> Result<String> {
    let text = unsafe { p.to_string() };
    unsafe {
        CoTaskMemFree(Some(p.0.cast()));
    }
    Ok(text?)
}
fn id(d: &IMMDevice) -> Result<String> {
    owned_string(unsafe { d.GetId()? })
}
fn name(d: &IMMDevice) -> Result<String> {
    unsafe {
        let store = d.OpenPropertyStore(STGM_READ)?;
        let mut v = store.GetValue(&PKEY_Device_FriendlyName)?;
        let text = PropVariantToStringAlloc(&v);
        let _ = PropVariantClear(&mut v);
        owned_string(text?)
    }
}
pub(super) fn outputs() -> Result<Vec<(String, String)>> {
    let _apt = orange_voice::Apartment::enter()?;
    unsafe {
        let list = enumerator()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut outputs = Vec::new();
        for i in 0..list.GetCount()? {
            let d = list.Item(i)?;
            let key = id(&d)?;
            outputs.push((key.clone(), name(&d).unwrap_or(key)));
        }
        Ok(outputs)
    }
}
pub(crate) struct Sink {
    render: IAudioRenderClient,
    clock: IAudioClock,
    client: IAudioClient,
    enumerator: IMMDeviceEnumerator,
    pub id: String,
    pub label: String,
    pub origin: Option<u64>,
    pub next: u64,
    frames: u32,
    frequency: u64,
    started: bool,
    _apt: orange_voice::Apartment,
}
impl Sink {
    pub fn open(wanted: &str) -> Result<Self> {
        let apt = orange_voice::Apartment::enter()?;
        let enumerator = enumerator()?;
        unsafe {
            let device = if wanted.is_empty() {
                enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?
            } else {
                enumerator
                    .GetDevice(&HSTRING::from(wanted))
                    .map_err(|_| "指定的监听设备不可用")?
            };
            let id = id(&device)?;
            let label = name(&device).unwrap_or_else(|_| id.clone());
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = WAVEFORMATEX {
                wFormatTag: 1,
                nChannels: 1,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                1_600_000,
                0,
                &format,
                None,
            )?;
            let frames = client.GetBufferSize()?;
            if frames < 2 * SAMPLES as u32 {
                return Err("监听设备缓冲区过小".into());
            }
            let render = client.GetService()?;
            let clock: IAudioClock = client.GetService()?;
            let frequency = clock.GetFrequency()?;
            if frequency == 0 {
                return Err("监听设备时钟不可用".into());
            }
            Ok(Self {
                render,
                clock,
                client,
                enumerator,
                id,
                label,
                origin: None,
                next: 0,
                frames,
                frequency,
                started: false,
                _apt: apt,
            })
        }
    }
    pub fn still_default(&self) -> Result<bool> {
        Ok(id(&unsafe {
            self.enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)?
        })? == self.id)
    }
    pub fn free_frames(&self) -> Result<usize> {
        Ok(self
            .frames
            .saturating_sub(unsafe { self.client.GetCurrentPadding()? }) as usize)
    }
    pub fn start(&mut self) -> Result<()> {
        if !self.started {
            unsafe {
                self.client.Start()?;
            }
            self.started = true;
        }
        Ok(())
    }
    pub fn reset(&mut self) -> Result<()> {
        unsafe {
            if self.started {
                self.client.Stop()?;
                self.started = false;
            }
            self.client.Reset()?;
        }
        self.origin = None;
        Ok(())
    }
    // Device work is on the desktop's subscription thread. Only this private
    // render buffer receives the operator's gain; the programme PCM is immutable.
    pub fn write(&mut self, sample: u64, pcm: &[i16; SAMPLES], gain: u8) -> Result<(bool, u16)> {
        unsafe {
            let padding = self.client.GetCurrentPadding()?;
            let reset = self.origin.is_some()
                && (sample != self.next
                    || (self.started && padding == 0)
                    || self.frames.saturating_sub(padding) < SAMPLES as u32);
            if reset {
                self.reset()?;
            }
            let first = *self.origin.get_or_insert(sample);
            let dest = self.render.GetBuffer(SAMPLES as u32)?.cast::<i16>();
            let dest = std::slice::from_raw_parts_mut(dest, SAMPLES);
            let mut peak = 0;
            for (out, &src) in dest.iter_mut().zip(pcm) {
                *out = (i32::from(src) * i32::from(gain) / 100) as i16;
                peak = peak.max(out.unsigned_abs());
            }
            self.render.ReleaseBuffer(SAMPLES as u32, 0)?;
            self.next = sample + SAMPLES as u64;
            if !self.started && self.next - first >= 2 * SAMPLES as u64 {
                self.start()?;
            }
            Ok((reset, peak))
        }
    }
    pub fn playing_sample(&self) -> Result<Option<u64>> {
        if !self.started {
            return Ok(None);
        }
        let mut pos = 0;
        unsafe {
            self.clock.GetPosition(&mut pos, None)?;
        }
        let offset = (u128::from(pos) * u128::from(RATE) / u128::from(self.frequency)) as u64;
        Ok(self
            .origin
            .filter(|_| pos > 0)
            .map(|n| n.saturating_add(offset).min(self.next)))
    }
}
impl Drop for Sink {
    fn drop(&mut self) {
        if self.started {
            unsafe {
                let _ = self.client.Stop();
            }
        }
    }
}
