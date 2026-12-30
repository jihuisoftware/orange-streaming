use super::{Message, RATE, Result, check};
use objc2_audio_toolbox::{
    AudioConverterDispose, AudioConverterFillComplexBuffer, AudioConverterGetProperty,
    AudioConverterNew, AudioConverterPrimeInfo, AudioConverterRef, AudioConverterSetProperty,
    kAudioConverterEncodeBitRate, kAudioConverterPrimeInfo,
    kAudioConverterPropertyMaximumOutputPacketSize,
};
use objc2_core_audio_types::{
    AudioBuffer, AudioBufferList, AudioStreamBasicDescription, AudioStreamPacketDescription,
    kAudioFormatFlagIsPacked, kAudioFormatFlagIsSignedInteger, kAudioFormatLinearPCM,
    kAudioFormatMPEG4AAC,
};
use std::{
    ffi::c_void,
    ptr::{self, NonNull},
};

mod calibrate;

const NEED_INPUT: i32 = i32::from_be_bytes(*b"wait");
struct Pull<'a> {
    remaining: &'a [i16],
    // Core Audio may retain the bytes until the next request. This allocation
    // lives on the encoder, never on the callback's stack.
    held: &'a mut [i16; 1024],
}
unsafe extern "C-unwind" fn supply(
    _: AudioConverterRef,
    mut packets: NonNull<u32>,
    mut data: NonNull<AudioBufferList>,
    desc: *mut *mut AudioStreamPacketDescription,
    ctx: *mut c_void,
) -> i32 {
    // SAFETY: AudioConverterFillComplexBuffer invokes this synchronously with
    // an exclusive Pull for a constant-packet-size mono PCM input.
    unsafe {
        let input = &mut *ctx.cast::<Pull<'_>>();
        let count = input
            .remaining
            .len()
            .min(*packets.as_ref() as usize)
            .min(1024);
        *packets.as_mut() = count as u32;
        if !desc.is_null() {
            *desc = ptr::null_mut();
        }
        if count == 0 {
            return NEED_INPUT;
        }
        input.held[..count].copy_from_slice(&input.remaining[..count]);
        input.remaining = &input.remaining[count..];
        *data.as_mut() = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: 1,
                mDataByteSize: (count * 2) as u32,
                mData: input.held.as_mut_ptr().cast(),
            }],
        };
        0
    }
}

struct Converter(AudioConverterRef);
impl Drop for Converter {
    fn drop(&mut self) {
        unsafe {
            AudioConverterDispose(self.0);
        }
    }
}
pub struct AudioEncoder {
    converter: Converter,
    pub(in crate::encode) pcm: Vec<i16>,
    pub(in crate::encode) audio_sample: u64,
    held: Box<[i16; 1024]>,
    capacity: usize,
    priming: crate::encode::priming::Priming,
}
impl AudioEncoder {
    pub fn new() -> Result<Self> {
        // Measure once, before opening the first live encoder. All branches
        // and reconstructed tails use this one fixed AAC-LC configuration.
        let measured = calibrate::delay();
        let (mut encoder, reported) = Self::configured()?;
        let leading = measured.or(reported).unwrap_or(0);
        encoder.priming = crate::encode::priming::Priming::new(leading)?;
        encoder.pcm.resize(encoder.priming.prefix(), 0);
        Ok(encoder)
    }

    fn formats() -> (AudioStreamBasicDescription, AudioStreamBasicDescription) {
        let input = AudioStreamBasicDescription {
            mSampleRate: RATE as f64,
            mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked,
            mBytesPerPacket: 2,
            mFramesPerPacket: 1,
            mBytesPerFrame: 2,
            mChannelsPerFrame: 1,
            mBitsPerChannel: 16,
            mReserved: 0,
        };
        let output = AudioStreamBasicDescription {
            mSampleRate: RATE as f64,
            mFormatID: kAudioFormatMPEG4AAC,
            mFormatFlags: 0,
            mBytesPerPacket: 0,
            mFramesPerPacket: 1024,
            mBytesPerFrame: 0,
            mChannelsPerFrame: 1,
            mBitsPerChannel: 0,
            mReserved: 0,
        };
        (input, output)
    }

    fn configured() -> Result<(Self, Option<u32>)> {
        let (mut input, mut output) = Self::formats();
        unsafe {
            let mut raw = ptr::null_mut();
            check(
                AudioConverterNew(
                    NonNull::from(&mut input),
                    NonNull::from(&mut output),
                    NonNull::from(&mut raw),
                ),
                "创建 AAC 编码器",
            )?;
            if raw.is_null() {
                return Err("未取得 AAC 编码器".into());
            }
            let converter = Converter(raw);
            let set = |key, value: &u32| {
                AudioConverterSetProperty(raw, key, 4, NonNull::from(value).cast())
            };
            check(
                set(
                    kAudioConverterEncodeBitRate,
                    &(orange_program::video::AAC_KBPS * 1000),
                ),
                "AAC 码率",
            )?;
            // Query the configured AAC encoder. A converter's input
            // pre-roll policy does not remove delay from encoded packets.
            let mut info = AudioConverterPrimeInfo {
                leadingFrames: 0,
                trailingFrames: 0,
            };
            let expected = size_of::<AudioConverterPrimeInfo>() as u32;
            let mut size = expected;
            let reported = AudioConverterGetProperty(
                raw,
                kAudioConverterPrimeInfo,
                NonNull::from(&mut size),
                NonNull::from(&mut info).cast(),
            ) == 0
                && size == expected;
            let mut bytes = 4u32;
            let mut maximum = 0u32;
            check(
                AudioConverterGetProperty(
                    raw,
                    kAudioConverterPropertyMaximumOutputPacketSize,
                    NonNull::from(&mut bytes),
                    NonNull::from(&mut maximum).cast(),
                ),
                "AAC 音频包容量",
            )?;
            if bytes != 4 || !(1..=65536).contains(&maximum) {
                return Err("无效的 AAC 包容量".into());
            }
            Ok((
                Self {
                    converter,
                    pcm: Vec::with_capacity(4864),
                    priming: crate::encode::priming::Priming::new(0)?,
                    audio_sample: 0,
                    held: Box::new([0; 1024]),
                    capacity: maximum as usize,
                },
                reported.then_some(info.leadingFrames),
            ))
        }
    }
    pub fn header(&self) -> Result<Message> {
        // AAC-LC, 48 kHz, mono. AudioConverter returns raw access units.
        Ok(Message::Audio(0, vec![0xaf, 0, 0x11, 0x88].into()))
    }
    pub fn frame(&mut self, pcm: &[i16]) -> Result<Vec<Message>> {
        if !matches!(pcm.len(), 1600 | 1920) {
            return Err("invalid programme audio block".into());
        }
        self.pcm.extend_from_slice(pcm);
        let mut encoded = vec![];
        for _ in 0..8 {
            if self.pcm.len() < 1024 {
                break;
            }
            let mut storage = vec![0u8; self.capacity];
            let mut list = AudioBufferList {
                mNumberBuffers: 1,
                mBuffers: [AudioBuffer {
                    mNumberChannels: 1,
                    mDataByteSize: self.capacity as u32,
                    mData: storage.as_mut_ptr().cast(),
                }],
            };
            let mut desc = AudioStreamPacketDescription {
                mStartOffset: 0,
                mDataByteSize: 0,
                mVariableFramesInPacket: 0,
            };
            let mut requested = 1u32;
            let mut pull = Pull {
                remaining: &self.pcm,
                held: &mut self.held,
            };
            let status = unsafe {
                AudioConverterFillComplexBuffer(
                    self.converter.0,
                    Some(supply),
                    std::ptr::from_mut(&mut pull).cast(),
                    NonNull::from(&mut requested),
                    NonNull::from(&mut list),
                    &mut desc,
                )
            };
            if status != NEED_INPUT {
                check(status, "AAC 编码")?;
            }
            let used = self.pcm.len() - pull.remaining.len();
            self.pcm.drain(..used);
            if requested == 0 {
                if used == 0 && self.pcm.len() > 8192 {
                    return Err("AAC 编码器未消耗输入".into());
                }
                break;
            }
            let start = usize::try_from(desc.mStartOffset)?;
            let end = start
                .checked_add(desc.mDataByteSize as usize)
                .ok_or("AAC 长度溢出")?;
            if requested != 1
                || desc.mDataByteSize == 0
                || end > self.capacity
                || end > list.mBuffers[0].mDataByteSize as usize
            {
                return Err("AAC 编码器返回无效音频包".into());
            }
            if self.priming.discard() {
                continue;
            }
            let mut packet = vec![0xaf, 1];
            packet.extend_from_slice(&storage[start..end]);
            encoded.push(Message::Audio(
                (u128::from(self.audio_sample) * 1000 / RATE as u128) as u32,
                packet.into(),
            ));
            self.audio_sample += 1024;
        }
        if self.pcm.len() > 16384 {
            return Err("AAC 编码积压".into());
        }
        Ok(encoded)
    }
}
