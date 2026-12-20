//! Asynchronous MFTs issue one permission per input or output sample. Keep
//! these counts on the programme thread, including events received out of order.
use super::*;
use std::time::{Duration, Instant};

pub(super) struct Active(pub IMFActivate);
impl Drop for Active {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.ShutdownObject();
        }
    }
}

pub(super) struct Events {
    source: IMFMediaEventGenerator,
    credits: u32,
}
impl Events {
    pub fn unlock(mft: &IMFTransform) -> Result<Self> {
        unsafe {
            let attrs = mft.GetAttributes()?;
            if attrs.GetUINT32(&MF_TRANSFORM_ASYNC)? == 0 {
                return Err("expected asynchronous video encoder".into());
            }
            attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
        }
        Ok(Self {
            source: mft.cast()?,
            credits: 0,
        })
    }
    fn next(&mut self, until: Instant) -> Result<Option<MF_EVENT_TYPE>> {
        loop {
            unsafe {
                match self.source.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                    Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => {
                        if Instant::now() >= until {
                            return Ok(None);
                        }
                        std::thread::sleep(Duration::from_micros(500));
                    }
                    Err(e) => return Err(e.into()),
                    Ok(event) => {
                        event.GetStatus()?.ok().map_err(|e| {
                            format!("encoder event {}: {e}", event.GetType().unwrap_or_default())
                        })?;
                        let kind = MF_EVENT_TYPE(event.GetType()? as i32);
                        if kind == MEError {
                            return Err("hardware encoder reported an error".into());
                        }
                        return Ok(Some(kind));
                    }
                }
            }
        }
    }
    pub fn restart(&mut self, mft: &IMFTransform) -> Result<()> {
        unsafe {
            mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0)
                .map_err(|e| format!("hardware flush: {e}"))?;
        }
        self.credits = 0;
        let deadline = Instant::now() + Duration::from_secs(1);
        while self.next(Instant::now())?.is_some() {
            if Instant::now() >= deadline {
                return Err("hardware encoder flush timed out".into());
            }
        }
        unsafe {
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        Ok(())
    }
    pub fn submit(&mut self, t: &mut Transform, sample: &IMFSample) -> Result<Vec<(u32, Vec<u8>)>> {
        let mut submitted = false;
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if !submitted && self.credits > 0 {
                unsafe {
                    t.mft
                        .ProcessInput(0, sample, 0)
                        .map_err(|e| format!("hardware input: {e}"))?;
                }
                self.credits -= 1;
                submitted = true;
            }
            // A programme tick must publish its video before the corresponding AAC.
            // Buffering transforms that cannot run in low-latency mode fail preflight.
            if Instant::now() >= deadline {
                return Err("等待硬件编码器事件超时".into());
            }
            match self.next(deadline)? {
                None => return Err("等待硬件编码器收发超时".into()),
                Some(e) if e == METransformNeedInput => {
                    self.credits = self
                        .credits
                        .checked_add(1)
                        .ok_or("invalid input event count")?;
                }
                Some(e) if e == METransformHaveOutput => {
                    let packets = t
                        .collect(true)
                        .map_err(|e| format!("hardware output: {e}"))?;
                    if !packets.is_empty() {
                        if !submitted {
                            return Err("unexpected hardware encoder output".into());
                        }
                        return Ok(packets);
                    }
                }
                _ => {}
            }
        }
    }
}
