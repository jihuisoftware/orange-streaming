use super::{Choice, Delivery, Observer, Result, SLEEP, Target};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{
    rc::autoreleasepool,
    runtime::{Bool, ProtocolObject},
};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureDevice, AVCaptureDeviceDiscoverySession, AVCaptureDeviceInput,
    AVCaptureDevicePosition, AVCaptureDeviceTypeBuiltInWideAngleCamera,
    AVCaptureDeviceTypeContinuityCamera, AVCaptureDeviceTypeExternal, AVCaptureSession,
    AVCaptureSessionPreset640x480, AVCaptureSessionPreset1280x720, AVCaptureSessionPreset1920x1080,
    AVCaptureVideoDataOutput, AVMediaTypeVideo,
};
use objc2_core_video::{kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSNumber, NSString};
use std::{
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

pub(super) const DENIED: &str =
    "摄像头未授权。请在「系统设置 → 隐私与安全性 → 摄像头」允许本应用，然后重新选择。";
const MISSING: &str = "原摄像头已断开或发生变化，请连接后重新选择";
const FAILED: &str = "无法启动指定摄像头，请检查设备占用和系统设置";

fn access(prompt: bool) -> Result<()> {
    unsafe {
        let video = AVMediaTypeVideo.ok_or(FAILED)?;
        let status = AVCaptureDevice::authorizationStatusForMediaType(video);
        if status == AVAuthorizationStatus::Authorized {
            return Ok(());
        }
        if !prompt || status != AVAuthorizationStatus::NotDetermined {
            return Err(DENIED);
        }
        // A missing privacy string can terminate a command-line process.
        if NSBundle::mainBundle()
            .objectForInfoDictionaryKey(&NSString::from_str("NSCameraUsageDescription"))
            .is_none()
        {
            return Err("请从已打包的 Orange Streaming.app 打开摄像头");
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let done = RcBlock::new(move |ok: Bool| {
            let _ = tx.try_send(ok.as_bool());
        });
        AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &done);
        match rx.recv_timeout(Duration::from_secs(60)) {
            Ok(true) => Ok(()),
            Ok(false) => Err(DENIED),
            Err(_) => Err("等待摄像头授权超时，请确认权限后重新选择"),
        }
    }
}
pub(super) fn choices() -> Result<Vec<Choice>> {
    access(true)?;
    let mut result = vec![];
    unsafe {
        let types = NSArray::from_slice(&[
            AVCaptureDeviceTypeBuiltInWideAngleCamera,
            AVCaptureDeviceTypeExternal,
            AVCaptureDeviceTypeContinuityCamera,
        ]);
        let discovery =
            AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
                &types,
                Some(AVMediaTypeVideo.ok_or(FAILED)?),
                AVCaptureDevicePosition::Unspecified,
            );
        let cameras = discovery.devices();
        for i in 0..cameras.count() {
            let d = cameras.objectAtIndex(i);
            if !d.isConnected() || d.isSuspended() {
                continue;
            }
            let target = Target::Camera {
                group: d.uniqueID().to_string(),
                stream: d.modelID().to_string(),
                max_width: 1280,
                fps: 30,
            };
            if target.valid() {
                result.push(Choice {
                    target,
                    label: d.localizedName().to_string(),
                });
            }
        }
    }
    Ok(result)
}

pub(super) fn capture(uid: &str, model: &str, sink: &Arc<Delivery>) -> Result<()> {
    access(false)?;
    if !sink.live() {
        return Ok(());
    }
    unsafe {
        let device =
            AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(uid)).ok_or(MISSING)?;
        if !device.isConnected()
            || device.isSuspended()
            || !device.hasMediaType(AVMediaTypeVideo.ok_or(FAILED)?)
            || device.uniqueID().to_string() != uid
            || device.modelID().to_string() != model
        {
            return Err(MISSING);
        }
        let session = AVCaptureSession::new();
        let input =
            AVCaptureDeviceInput::deviceInputWithDevice_error(&device).map_err(|_| FAILED)?;
        if !session.canAddInput(&input) {
            return Err(FAILED);
        }
        session.addInput(&input);
        let mut selected = false;
        for (width, preset) in [
            (1920, AVCaptureSessionPreset1920x1080),
            (1280, AVCaptureSessionPreset1280x720),
            (640, AVCaptureSessionPreset640x480),
        ] {
            if width <= sink.limit && session.canSetSessionPreset(preset) {
                session.setSessionPreset(preset);
                selected = true;
                break;
            }
        }
        if !selected {
            return Err("该摄像头不支持所选分辨率，请调整采集宽度");
        }
        let output = AVCaptureVideoDataOutput::new();
        if !session.canAddOutput(&output) {
            return Err(FAILED);
        }
        session.addOutput(&output);
        let formats = output.availableVideoCVPixelFormatTypes();
        if !(0..formats.count())
            .any(|i| formats.objectAtIndex(i).unsignedIntValue() == kCVPixelFormatType_32BGRA)
        {
            return Err("摄像头无法提供 BGRA 彩色画面");
        }
        let key: &NSString = kCVPixelBufferPixelFormatTypeKey.as_ref();
        let fmt = NSNumber::numberWithUnsignedInt(kCVPixelFormatType_32BGRA);
        let settings = NSDictionary::from_slices(&[key], &[&*fmt as &objc2::runtime::AnyObject]);
        output.setVideoSettings(Some(&settings));
        output.setAlwaysDiscardsLateVideoFrames(true);
        let observer = Observer::new(sink);
        let queue = DispatchQueue::new("com.jihuisoftware.orange.camera", None);
        output.setSampleBufferDelegate_queue(
            Some(ProtocolObject::from_ref(&*observer)),
            Some(&queue),
        );
        if !sink.live() {
            output.setSampleBufferDelegate_queue(None, None);
            return Ok(());
        }
        // Starting can block, so it happens only on the dedicated producer.
        session.startRunning();
        let mut waiting = Some(Instant::now());
        let result = loop {
            if !sink.live() {
                break Ok(());
            }
            if !device.isConnected() || device.isSuspended() || !session.isRunning() {
                break Err(MISSING);
            }
            if let Err(e) = autoreleasepool(|_| access(false)) {
                break Err(e);
            }
            match sink.check() {
                Err(e) => break Err(e),
                Ok(Some(last)) if last.elapsed() > Duration::from_secs(2) => {
                    break Err("摄像头画面中断");
                }
                Ok(None)
                    if waiting.get_or_insert_with(Instant::now).elapsed()
                        > Duration::from_secs(8) =>
                {
                    break Err("摄像头没有输出有效画面");
                }
                Ok(Some(_)) => waiting = None,
                Ok(None) => {}
            }
            thread::sleep(SLEEP);
        };
        sink.close();
        output.setSampleBufferDelegate_queue(None, None);
        session.stopRunning();
        queue.exec_sync(|| {});
        result
    }
}
