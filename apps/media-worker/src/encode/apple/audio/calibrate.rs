//! Measure the raw AAC path with a disposable encoder and decoder. No
//! file container, capture device or programme samples enter this probe.
use super::*;
use crate::encode::priming::probe;
use std::sync::OnceLock;

pub(super) fn delay() -> Option<u32> {
    static MEASURED: OnceLock<Option<u32>> = OnceLock::new();
    *MEASURED.get_or_init(|| {
        let (encoder, _) = AudioEncoder::configured().ok()?;
        probe::delay(&round_trip(encoder).ok()?)
    })
}

struct Packets {
    units: Vec<Vec<u8>>,
    next: usize,
    description: AudioStreamPacketDescription,
}

unsafe extern "C-unwind" fn supply_packet(
    _: AudioConverterRef,
    mut count: NonNull<u32>,
    mut data: NonNull<AudioBufferList>,
    desc: *mut *mut AudioStreamPacketDescription,
    context: *mut c_void,
) -> i32 {
    // SAFETY: FillComplexBuffer calls synchronously. Both packet bytes
    // and the variable-size packet description outlive the converter.
    unsafe {
        let packets = &mut *context.cast::<Packets>();
        let wanted = *count.as_ref();
        *count.as_mut() = 0;
        let Some(bytes) = packets.units.get_mut(packets.next) else {
            return 0;
        };
        if wanted == 0 || desc.is_null() {
            return NEED_INPUT;
        }
        packets.next += 1;
        packets.description.mDataByteSize = bytes.len() as u32;
        *desc = ptr::from_mut(&mut packets.description);
        *data.as_mut() = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: 1,
                mDataByteSize: bytes.len() as u32,
                mData: bytes.as_mut_ptr().cast(),
            }],
        };
        *count.as_mut() = 1;
        0
    }
}

fn round_trip(mut encoder: AudioEncoder) -> Result<Vec<i16>> {
    let mut packets = Packets {
        units: vec![],
        next: 0,
        description: AudioStreamPacketDescription {
            mStartOffset: 0,
            mVariableFramesInPacket: 0,
            mDataByteSize: 0,
        },
    };
    for block in probe::signal().as_chunks::<1600>().0 {
        for packet in encoder.frame(block)? {
            let Message::Audio(_, bytes) = packet else {
                return Err("unexpected probe packet".into());
            };
            // Strip the FLV audio fields, keep exactly one raw access unit.
            if bytes.len() <= 2 || packets.units.len() >= 24 {
                return Err("invalid probe length".into());
            }
            packets.units.push(bytes[2..].to_vec());
        }
    }
    drop(encoder);
    let (mut pcm, mut aac) = AudioEncoder::formats();
    let mut raw = ptr::null_mut();
    // SAFETY: the fixed mono descriptions and the output pointer remain
    // valid throughout creation. Converter owns every successful handle.
    check(
        unsafe {
            AudioConverterNew(
                NonNull::from(&mut aac),
                NonNull::from(&mut pcm),
                NonNull::from(&mut raw),
            )
        },
        "AAC probe decoder",
    )?;
    if raw.is_null() {
        return Err("missing probe decoder".into());
    }
    let decoder = Converter(raw);
    let mut output = Vec::with_capacity(12 * 1024);
    for _ in 0..12 {
        let mut block = [0_i16; 1024];
        let mut list = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: 1,
                mDataByteSize: std::mem::size_of_val(&block) as u32,
                mData: block.as_mut_ptr().cast(),
            }],
        };
        let mut n = 1024;
        // SAFETY: the interleaved output holds n mono PCM frames. Input
        // remains stable across callbacks and is never used concurrently.
        check(
            unsafe {
                AudioConverterFillComplexBuffer(
                    decoder.0,
                    Some(supply_packet),
                    ptr::from_mut(&mut packets).cast(),
                    NonNull::from(&mut n),
                    NonNull::from(&mut list),
                    ptr::null_mut(),
                )
            },
            "AAC probe decoding",
        )?;
        if n != 1024
            || list.mNumberBuffers != 1
            || list.mBuffers[0].mDataByteSize as usize != std::mem::size_of_val(&block)
        {
            return Err("short AAC probe".into());
        }
        output.extend_from_slice(&block);
    }
    Ok(output)
}

#[test]
#[ignore = "native Core Audio AAC encoder and raw decoder"]
fn raw_aac_timing() {
    let measured = delay();
    let (encoder, reported) = AudioEncoder::configured().unwrap();
    drop(encoder);
    let corrected = probe::lag(&round_trip(AudioEncoder::new().unwrap()).unwrap());
    eprintln!(
        "\n::notice title=Raw AAC delay::48 kHz mono, reported {reported:?}, measured {measured:?}, residual {corrected:?} samples"
    );
    assert!(measured.is_some());
    assert_eq!(corrected, Some(0));
}
