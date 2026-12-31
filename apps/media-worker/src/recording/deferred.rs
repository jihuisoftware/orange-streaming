//! Permission to finish one already submitted file picture. Never carry
//! an old recording mix across a pause, writer replacement or encoder gap.
use super::*;
use std::sync::Weak;

pub(crate) struct Permit {
    owner: Weak<Shared>,
    epoch: u64,
}

impl Permit {
    fn current(&self, job: &Job) -> bool {
        self.owner.as_ptr() == Arc::as_ptr(&job.shared)
            && self.epoch == job.monitor_epoch
            && !job.paused
            && job.tx.is_some()
    }
}

impl Recorder {
    pub(crate) fn permit_picture(&self, canvas: Option<Canvas>) -> Option<Permit> {
        let guard = self.job.lock().unwrap();
        let job = guard.as_ref()?;
        if job.spec.canvas != canvas || job.paused || job.tx.is_none() {
            return None;
        }
        let p = job.shared.progress.lock().unwrap();
        // A backup writer must start at a new live keyframe. Do not
        // interfere with a planned cut or pending recording boundary.
        (p.writing
            && !p.recovering()
            && p.failure.is_none()
            && p.pending_boundaries == 0
            && p.pending_pauses == 0
            && !p.split.busy())
        .then(|| Permit {
            owner: Arc::downgrade(&job.shared),
            epoch: job.monitor_epoch,
        })
    }

    pub(crate) fn finish_picture(
        &self,
        permit: &Permit,
        headers: &Headers,
        picture: &Message,
        pcm: (u64, &[i16]),
        audio: &[Message],
    ) -> bool {
        let mut guard = self.job.lock().unwrap();
        let Some(job) = guard.as_mut() else {
            return false;
        };
        if !permit.current(job) || job.stop_if_due() {
            return false;
        }
        {
            let p = job.shared.progress.lock().unwrap();
            if !p.writing || p.recovering() || p.failure.is_some() || p.split.busy() {
                return false;
            }
        }
        // Keep the picture, original tail samples and only the authorized
        // recording AAC together under the same control lock.
        Self::push(job, headers, picture, Some(pcm));
        for packet in audio {
            if job.tx.is_none() {
                return false;
            }
            Self::push(job, headers, packet, None);
        }
        job.tx.is_some()
    }

    pub(crate) fn abandon_picture(&self, permit: &Permit) {
        if let Some(job) = self.job.lock().unwrap().as_mut()
            && permit.current(job)
        {
            job.tail = Default::default();
            job.boundary();
        }
    }
}
