//! ScreenCaptureKit and AVFoundation share the same bounded preview slot.
//! Enumeration is only triggered by the source picker. Starting a previously
//! selected source never requests access and never selects a default device.
mod camera;
pub(crate) mod screen;
use super::{
    Choice, Kind, Latest, Target,
    live_frames::{Delivery, Event, bgra},
};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
};
use objc2_av_foundation::{
    AVCaptureConnection, AVCaptureOutput, AVCaptureVideoDataOutputSampleBufferDelegate,
};
use objc2_core_foundation::{CFDictionary, CFNumber, CFNumberType, CFType};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetDataSize, CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSError, NSObject, NSObjectProtocol};
use objc2_screen_capture_kit::{
    SCFrameStatus, SCStream, SCStreamDelegate, SCStreamFrameInfoStatus, SCStreamOutput,
    SCStreamOutputType,
};
use std::{
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, &'static str>;
const BAD_FRAME: &str = "采集画面无效，请重新选择来源";
const STOPPED: &str = "采集已停止，请检查权限并重新选择来源";
pub(super) fn own_test_window(title: &str) -> Result<Target> {
    autoreleasepool(|_| screen::own_test_window(title))
}
pub(super) fn choices(kind: Kind) -> Result<Vec<Choice>> {
    autoreleasepool(|_| match kind {
        Kind::Camera => camera::choices(),
        Kind::Window | Kind::Display => screen::choices(kind),
    })
}
pub(super) fn capture(target: &Target, owner: &Weak<Mutex<Latest>>) -> Result<()> {
    if !target.valid() {
        return Err("本机采集标识无效");
    }
    let Target::Camera { group, stream, .. } = target else {
        return match target {
            Target::MacWindow { .. } | Target::Display { .. } => screen::capture(target, owner),
            _ => Err("请在 Mac 上重新选择采集来源"),
        };
    };
    let delivery = Arc::new(Delivery::new(owner, target));
    let result = autoreleasepool(|_| camera::capture(group, stream, &delivery));
    delivery.close();
    if result == Err(camera::DENIED)
        && let Some(slot) = owner.upgrade()
    {
        // Revocation is terminal even for a previously live camera.
        slot.lock().unwrap().heartbeat = None;
    }
    result
}

// SAFETY: NSObject imposes no additional subclass invariants. All callbacks
// have the SDK protocol signatures. The ivars contain only synchronized Rust
// state. Never retain framework buffers across callbacks or a session restart.
define_class!(
    #[unsafe(super = NSObject)]
    #[name="OrangeStudioVideoObserver"]
    #[ivars=Arc<Delivery>]
    struct Observer;
    unsafe impl NSObjectProtocol for Observer {}
    unsafe impl SCStreamOutput for Observer{
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn screen_sample(&self,_stream:&SCStream,sample:&CMSampleBuffer,kind:SCStreamOutputType){
            if kind==SCStreamOutputType::Screen{
                self.consume(sample,true);
            }
        }
    }
    unsafe impl SCStreamDelegate for Observer{
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self,_stream:&SCStream,_error:&NSError){
            self.ivars().publish(Event::Stopped(STOPPED),Instant::now());
        }
    }
    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Observer{
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn camera_sample(&self,_output:&AVCaptureOutput,sample:&CMSampleBuffer,_connection:&AVCaptureConnection){
            self.consume(sample,false);
        }
    }
);
impl Observer {
    fn new(delivery: &Arc<Delivery>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(delivery.clone());
        unsafe { msg_send![super(this), init] }
    }
    fn consume(&self, sample: &CMSampleBuffer, screen: bool) {
        let sink = self.ivars();
        let now = Instant::now();
        if !sink.live() {
            return;
        }
        if screen {
            match status(sample) {
                Some(SCFrameStatus::Complete) => {}
                Some(SCFrameStatus::Idle) => return sink.publish(Event::Idle, now),
                Some(SCFrameStatus::Stopped) => return sink.publish(Event::Stopped(STOPPED), now),
                _ => return sink.publish(Event::Hidden("窗口没有可共享的画面"), now),
            }
        }
        if !sink.due(now) {
            return;
        }
        let frame = match copy(sample, sink.limit) {
            Ok(image) => Event::Image(image),
            Err(error) => Event::Hidden(error),
        };
        sink.publish(frame, now)
    }
}
fn status(sample: &CMSampleBuffer) -> Option<SCFrameStatus> {
    // ScreenCaptureKit supplies a CFDictionary per sample. Check each type
    // before converting an untyped attachment into the integer status.
    unsafe {
        let attrs = sample.sample_attachments_array(false)?;
        if attrs.count() < 1 {
            return None;
        }
        let obj = attrs.value_at_index(0).cast::<CFType>().as_ref()?;
        let dict = obj.downcast_ref::<CFDictionary>()?;
        let key = std::ptr::from_ref(SCStreamFrameInfoStatus).cast();
        let raw = dict.value(key).cast::<CFType>().as_ref()?;
        let number = raw.downcast_ref::<CFNumber>()?;
        let mut code = 0i64;
        number
            .value(
                CFNumberType::SInt64Type,
                std::ptr::from_mut(&mut code).cast(),
            )
            .then_some(SCFrameStatus(code as isize))
    }
}
fn copy(sample: &CMSampleBuffer, limit: usize) -> Result<image::RgbaImage> {
    if !unsafe { sample.is_valid() && sample.data_is_ready() } {
        return Err(BAD_FRAME);
    }
    let buffer = unsafe { sample.image_buffer() }.ok_or(BAD_FRAME)?;
    if CVPixelBufferGetPixelFormatType(&buffer) != kCVPixelFormatType_32BGRA {
        return Err("采集源未提供 BGRA 画面");
    }
    struct Lock<'a>(&'a CVPixelBuffer);
    impl Drop for Lock<'_> {
        fn drop(&mut self) {
            unsafe {
                CVPixelBufferUnlockBaseAddress(self.0, CVPixelBufferLockFlags::ReadOnly);
            }
        }
    }
    if unsafe { CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return Err(BAD_FRAME);
    }
    let _guard = Lock(&buffer);
    let w = CVPixelBufferGetWidth(&buffer);
    let h = CVPixelBufferGetHeight(&buffer);
    let pitch = CVPixelBufferGetBytesPerRow(&buffer);
    let len = h.checked_mul(pitch).ok_or(BAD_FRAME)?;
    let ptr = CVPixelBufferGetBaseAddress(&buffer);
    if ptr.is_null()
        || len == 0
        || len > 160 * 1024 * 1024
        || len > CVPixelBufferGetDataSize(&buffer)
    {
        return Err(BAD_FRAME);
    }
    // One locked, non-planar surface. Copy only visible pixels before unlock.
    bgra(
        unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) },
        w,
        h,
        pitch,
        limit,
    )
}
const SLEEP: Duration = Duration::from_millis(50);
