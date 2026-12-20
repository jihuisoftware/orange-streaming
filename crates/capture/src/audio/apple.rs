//! Explicit AVFoundation microphone and ScreenCaptureKit audio-only inputs.
//! No default-device fallback. The system-audio filter uses an operator-selected
//! display and never creates a screen video output.
use super::{Buffer, Devices, Kind, MAX_FRAMES, Mutex, Weak, packets::Delivery};
use crate::{Target, mac::screen};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, Bool, ProtocolObject},
};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureAudioDataOutput, AVCaptureAudioDataOutputSampleBufferDelegate,
    AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceDiscoverySession, AVCaptureDeviceInput,
    AVCaptureDevicePosition, AVCaptureDeviceTypeExternal, AVCaptureDeviceTypeMicrophone,
    AVCaptureOutput, AVCaptureSession, AVMediaTypeAudio,
};
use objc2_avf_audio::{
    AVFormatIDKey, AVLinearPCMBitDepthKey, AVLinearPCMIsBigEndianKey, AVLinearPCMIsFloatKey,
    AVLinearPCMIsNonInterleaved, AVNumberOfChannelsKey, AVSampleRateKey,
};
use objc2_core_audio_types::{
    AudioBuffer, AudioBufferList, kAudioFormatFlagIsBigEndian, kAudioFormatFlagIsFloat,
    kAudioFormatLinearPCM,
};
use objc2_core_graphics::CGPreflightScreenCaptureAccess;
use objc2_core_media::{
    CMAudioFormatDescriptionGetStreamBasicDescription, CMSampleBuffer, CMTimeFlags,
};
use objc2_foundation::{
    NSArray, NSBundle, NSDictionary, NSError, NSNumber, NSObject, NSObjectProtocol, NSString,
};
use objc2_screen_capture_kit::{
    SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput, SCStreamOutputType,
};
use std::{
    ptr::NonNull,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, &'static str>;
const MIC_DENIED: &str = "麦克风未授权，请在系统设置中允许麦克风访问后重新选择";
const SYSTEM_DENIED: &str = "系统音频未授权，请检查屏幕与系统音频录制权限后重新选择";
const UNAVAILABLE: &str = "原麦克风不可用，请确认设备连接";
const DISPLAY_LOST: &str = "关联显示器已变化，请重新选择系统声音";
const FORMAT: &str = "系统未提供 48 kHz 单声道浮点音频";
const STOPPED: &str = "系统音频流已停止，请重新选择";
const FAILED: &str = "无法创建原生音频输入";
pub(super) fn terminal(reason: &str) -> bool {
    matches!(
        reason,
        MIC_DENIED
            | SYSTEM_DENIED
            | DISPLAY_LOST
            | FORMAT
            | STOPPED
            | "无法隔离工作台试听，请从 Orange Streaming.app 重新选择系统声音"
    )
}
fn mic_access(prompt: bool) -> Result<()> {
    unsafe {
        let audio = AVMediaTypeAudio.ok_or(FAILED)?;
        let state = AVCaptureDevice::authorizationStatusForMediaType(audio);
        if state == AVAuthorizationStatus::Authorized {
            return Ok(());
        }
        if !prompt || state != AVAuthorizationStatus::NotDetermined {
            return Err(MIC_DENIED);
        }
        if NSBundle::mainBundle()
            .objectForInfoDictionaryKey(&NSString::from_str("NSMicrophoneUsageDescription"))
            .is_none()
        {
            return Err("请从 Orange Streaming.app 请求麦克风权限");
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let done = RcBlock::new(move |ok: Bool| {
            let _ = tx.try_send(ok.as_bool());
        });
        AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &done);
        match rx.recv_timeout(Duration::from_secs(60)) {
            Ok(true) => Ok(()),
            Ok(false) => Err(MIC_DENIED),
            Err(_) => Err("麦克风授权等待超时，请确认后重新选择"),
        }
    }
}
pub(super) fn devices(kind: Kind) -> Result<Devices> {
    autoreleasepool(|_| match kind {
        Kind::System => {
            let choices = crate::choices(crate::Kind::Display)?;
            Ok(choices
                .into_iter()
                .filter_map(|c| {
                    let Target::Display { handle, device } = c.target else {
                        return None;
                    };
                    Some((
                        format!("{handle}:{device}"),
                        format!("其他应用声音 · 关联{}", c.label),
                    ))
                })
                .collect())
        }
        Kind::Microphone => {
            mic_access(true)?;
            let mut devices = Vec::new();
            unsafe {
                let types = NSArray::from_slice(&[
                    AVCaptureDeviceTypeMicrophone,
                    AVCaptureDeviceTypeExternal,
                ]);
                let list=AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
                    &types,Some(AVMediaTypeAudio.ok_or(FAILED)?),AVCaptureDevicePosition::Unspecified).devices();
                for n in 0..list.count() {
                    let device = list.objectAtIndex(n);
                    if !device.isConnected() || device.isSuspended() {
                        continue;
                    }
                    let id = device.uniqueID().to_string();
                    if !id.trim().is_empty() && id.len() <= 512 && !id.chars().any(char::is_control)
                    {
                        devices.push((id, device.localizedName().to_string()));
                    }
                }
            }
            Ok(devices)
        }
    })
}

// SAFETY: NSObject supports subclassing. The callback signatures match the
// three protocols. The delegate has no unsynchronised state or borrowed data.
define_class!(
    #[unsafe(super = NSObject)]
    #[name="OrangeStudioAudioObserver"]
    #[ivars=Arc<Delivery>]
    struct Observer;
    unsafe impl NSObjectProtocol for Observer {}
    unsafe impl SCStreamDelegate for Observer{
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self,_stream:&SCStream,_error:&NSError){
            self.ivars().close(STOPPED);
        }
    }
    unsafe impl SCStreamOutput for Observer{
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn system_audio(&self,_stream:&SCStream,sample:&CMSampleBuffer,kind:SCStreamOutputType){
            if kind==SCStreamOutputType::Audio{self.consume(sample);}
        }
    }
    unsafe impl AVCaptureAudioDataOutputSampleBufferDelegate for Observer{
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn microphone(&self,_output:&AVCaptureOutput,sample:&CMSampleBuffer,_connection:&AVCaptureConnection){
            self.consume(sample);
        }
    }
);
impl Observer {
    fn new(sink: &Arc<Delivery>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(sink.clone());
        unsafe { msg_send![super(this), init] }
    }
    fn consume(&self, sample: &CMSampleBuffer) {
        let sink = self.ivars();
        if sink.live()
            && let Err(reason) = copy_packet(sample, sink)
        {
            sink.close(reason)
        }
    }
}
fn copy_packet(sample: &CMSampleBuffer, sink: &Delivery) -> Result<()> {
    // Request mono, so even a non-interleaved format requires exactly one
    // AudioBuffer. Reject any actual format change before allocating or copying.
    unsafe {
        if !sample.is_valid() || !sample.data_is_ready() || sample.num_samples() == 0 {
            return Ok(());
        }
        let desc = sample.format_description().ok_or(FORMAT)?;
        let a = CMAudioFormatDescriptionGetStreamBasicDescription(&desc)
            .as_ref()
            .ok_or(FORMAT)?;
        if a.mFormatID != kAudioFormatLinearPCM
            || a.mFormatFlags & kAudioFormatFlagIsFloat == 0
            || a.mFormatFlags & kAudioFormatFlagIsBigEndian != 0
            || a.mBitsPerChannel != 32
            || a.mChannelsPerFrame != 1
            || a.mBytesPerFrame != 4
            || a.mSampleRate != 48000.
        {
            return Err(FORMAT);
        }
        let count = usize::try_from(sample.num_samples()).map_err(|_| FORMAT)?;
        if count > MAX_FRAMES {
            return Err(FORMAT);
        }
        let pts = sample.presentation_time_stamp();
        if !pts.flags.contains(CMTimeFlags::Valid)
            || pts.flags.intersects(CMTimeFlags::ImpliedValueFlagsMask)
            || pts.timescale <= 0
        {
            return Err(FORMAT);
        }
        let start =
            i64::try_from((i128::from(pts.value) * 48000).div_euclid(i128::from(pts.timescale)))
                .map_err(|_| FORMAT)?;
        let mut scratch = [0f32; MAX_FRAMES];
        let mut list = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: 1,
                mDataByteSize: (count * 4) as u32,
                mData: scratch.as_mut_ptr().cast(),
            }],
        };
        if sample.copy_pcm_data_into_audio_buffer_list(0, count as i32, NonNull::from(&mut list))
            != 0
        {
            return Err(FORMAT);
        }
        sink.submit(start, &scratch[..count], Instant::now());
        Ok(())
    }
}

fn settings() -> Result<Retained<NSDictionary<NSString, AnyObject>>> {
    unsafe {
        let format = NSNumber::numberWithUnsignedInt(kAudioFormatLinearPCM);
        let rate = NSNumber::numberWithDouble(48000.);
        let mono = NSNumber::numberWithUnsignedInt(1);
        let bits = NSNumber::numberWithUnsignedInt(32);
        let yes = NSNumber::numberWithBool(true);
        let no = NSNumber::numberWithBool(false);
        Ok(NSDictionary::from_slices(
            &[
                AVFormatIDKey.ok_or(FAILED)?,
                AVSampleRateKey.ok_or(FAILED)?,
                AVNumberOfChannelsKey.ok_or(FAILED)?,
                AVLinearPCMBitDepthKey.ok_or(FAILED)?,
                AVLinearPCMIsBigEndianKey.ok_or(FAILED)?,
                AVLinearPCMIsFloatKey.ok_or(FAILED)?,
                AVLinearPCMIsNonInterleaved.ok_or(FAILED)?,
            ],
            &[&format, &rate, &mono, &bits, &no, &yes, &no],
        ))
    }
}
fn microphone(id: &str, sink: &Arc<Delivery>) -> Result<()> {
    mic_access(false)?;
    unsafe {
        let device =
            AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(id)).ok_or(UNAVAILABLE)?;
        if !device.isConnected()
            || device.isSuspended()
            || device.uniqueID().to_string() != id
            || !device.hasMediaType(AVMediaTypeAudio.ok_or(FAILED)?)
        {
            return Err(UNAVAILABLE);
        }
        let session = AVCaptureSession::new();
        let input =
            AVCaptureDeviceInput::deviceInputWithDevice_error(&device).map_err(|_| UNAVAILABLE)?;
        if !session.canAddInput(&input) {
            return Err(UNAVAILABLE);
        }
        session.addInput(&input);
        let output = AVCaptureAudioDataOutput::new();
        if !session.canAddOutput(&output) {
            return Err(FAILED);
        }
        session.addOutput(&output);
        let format = settings()?;
        output.setAudioSettings(Some(&format));
        let observer = Observer::new(sink);
        let queue = DispatchQueue::new("com.jihuisoftware.orange.microphone", None);
        if !sink.live() {
            return Ok(());
        }
        output.setSampleBufferDelegate_queue(
            Some(ProtocolObject::from_ref(&*observer)),
            Some(&queue),
        );
        session.startRunning();
        let result = (|| {
            if !session.isRunning() {
                return Err(UNAVAILABLE);
            }
            sink.opened();
            let started = Instant::now();
            while sink.live() {
                mic_access(false)?;
                if !device.isConnected() || device.isSuspended() || !session.isRunning() {
                    return Err(UNAVAILABLE);
                }
                if sink.check()?.unwrap_or(started).elapsed() > Duration::from_secs(4) {
                    return Err("麦克风输入超时");
                }
                thread::sleep(Duration::from_millis(100));
            }
            Ok(())
        })();
        sink.close(STOPPED);
        output.setSampleBufferDelegate_queue(None, None);
        session.stopRunning();
        queue.exec_sync(|| {});
        result
    }
}
fn system(id: &str, sink: &Arc<Delivery>) -> Result<()> {
    if !CGPreflightScreenCaptureAccess() {
        return Err(SYSTEM_DENIED);
    }
    let (key, signature) = id.split_once(':').ok_or(DISPLAY_LOST)?;
    let display = key.parse::<u32>().map_err(|_| DISPLAY_LOST)?;
    let target = Target::Display {
        handle: u64::from(display),
        device: signature.into(),
    };
    if screen::display_key(display).as_ref() != Some(&target) {
        return Err(DISPLAY_LOST);
    }
    let filter = screen::audio_filter(&target)?;
    if !sink.live() {
        return Ok(());
    }
    let observer = Observer::new(sink);
    let queue = DispatchQueue::new("com.jihuisoftware.orange.system-audio", None);
    let stream = unsafe {
        let config = SCStreamConfiguration::new();
        config.setCapturesAudio(true);
        config.setExcludesCurrentProcessAudio(true);
        config.setChannelCount(1);
        config.setSampleRate(48000);
        let stream = SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            &filter,
            &config,
            Some(ProtocolObject::from_ref(&*observer)),
        );
        stream
            .addStreamOutput_type_sampleHandlerQueue_error(
                ProtocolObject::from_ref(&*observer),
                SCStreamOutputType::Audio,
                Some(&queue),
            )
            .map_err(|_| FAILED)?;
        stream
    };
    let result = (|| {
        screen::action(
            |done| unsafe { stream.startCaptureWithCompletionHandler(Some(done)) },
            Duration::from_secs(6),
        )
        .map_err(|_| STOPPED)?;
        sink.opened();
        while sink.live() {
            sink.check()?;
            if !CGPreflightScreenCaptureAccess() {
                return Err(SYSTEM_DENIED);
            }
            if screen::display_key(display).as_ref() != Some(&target) {
                return Err(DISPLAY_LOST);
            }
            thread::sleep(Duration::from_millis(150));
        }
        Ok(())
    })();
    sink.close(STOPPED);
    let _ = screen::action(
        |done| unsafe { stream.stopCaptureWithCompletionHandler(Some(done)) },
        Duration::from_secs(1),
    );
    unsafe {
        let _ = stream.removeStreamOutput_type_error(
            ProtocolObject::from_ref(&*observer),
            SCStreamOutputType::Audio,
        );
    }
    queue.exec_sync(|| {});
    result
}
pub(super) fn capture(kind: Kind, id: &str, owner: &Weak<Mutex<Buffer>>) -> Result<()> {
    let sink = Delivery::new(owner);
    autoreleasepool(|_| match kind {
        Kind::Microphone => microphone(id, &sink),
        Kind::System => system(id, &sink),
    })
}
