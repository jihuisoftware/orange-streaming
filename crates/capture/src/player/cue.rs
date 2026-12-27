//! Stage one file decoder without taking the current player off air.
//! All file access and preroll stay on the ordinary decoder thread.
use super::{Clip, ImageStore, Playback, Player, Players, Result};
use orange_program::{canvas::Canvas, video::Profile};

/// A cancelled decoder may still be finishing a native read or checking
/// an imported file. Do not let repeated prepare/discard cycles pile up
/// more background workers while that thread is winding down.
#[derive(Default)]
pub struct CueRetirement(std::sync::Weak<super::Requests>);
impl CueRetirement {
    pub fn busy(&self) -> bool {
        self.0.strong_count() != 0
    }
}

pub struct Cue {
    player: Player,
    layer: u32,
    position: u64,
    duration: u64,
    file_duration: u64,
}

impl Cue {
    pub fn retirement(&self) -> CueRetirement {
        CueRetirement(std::sync::Arc::downgrade(&self.player.requests))
    }
    pub fn prepare(
        store: &ImageStore,
        clip: &Clip,
        profile: &Profile,
        live: &Playback,
        source: u64,
    ) -> Result<Self> {
        let range = live.source_range().ok_or("素材区间无效")?;
        if !range.contains(&source) || live.trim != clip.trim || live.format != clip.file.format {
            return Err("超出素材区间");
        }
        let position = source - range.start;
        let player = Player::starting_at(
            store,
            clip,
            profile.rate.samples(),
            profile.resolution.size(Canvas::Landscape).0,
            position,
        )?;
        Ok(Self {
            player,
            layer: live.layer,
            position,
            duration: live.duration,
            file_duration: live.file_duration,
        })
    }

    /// Non-blocking. Retain the exact first block until the switch.
    pub fn ready(&mut self) -> Result<bool> {
        if self.player.current.is_none() && !self.player.poll()? {
            return Ok(false);
        }
        let block = self.player.current.as_ref().ok_or("素材解码失败")?;
        if block.start != self.position
            || block.duration != self.duration
            || block.file_duration != self.file_duration
            || block.run != 0
            || (self.player.clip.file.format.video() && block.frame.is_none())
        {
            return Err("素材区间已变化");
        }
        Ok(true)
    }

    /// The next sample consumes the staged block once, or holds it
    /// silently until Play. Copy the live routing, gain and repeat choice.
    /// Delay lines belong to the previous position and must not cross over.
    pub fn activate(mut self, players: &mut Players, hold: bool) -> Result<()> {
        if self.player.current.is_none() || !self.ready()? {
            return Err("尚未完成定位");
        }
        let next = &mut self.player;
        let current = players.0.get_mut(&self.layer).ok_or("素材已变更")?;
        if current.follow.is_some()
            || next.samples != current.samples
            || next.max_edge != current.max_edge
            || next.clip.source_key() != current.clip.source_key()
        {
            return Err("素材已变更");
        }
        next.paused = hold;
        next.clip.audio = current.clip.audio;
        next.clip.repeat = current.clip.repeat;
        next.clip.sends = current.clip.sends;
        std::mem::swap(next, current);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
