//! A local emergency scene has its own media players and a clock that
//! advances only while covered. Never mix its audio or draw the live layers.
use super::*;
use orange_program::{
    scene::Scene,
    video::{Profile, Rate},
};

pub(crate) fn prepare(scene: &Scene, profile: &Profile) -> Result<OnAir> {
    if orange_program::standby::silent_copy(scene)? != *scene {
        return Err("备用场景必须独立且静音".into());
    }
    let mut air = OnAir::new(Prepared::with_profile(scene.clone(), None, profile)?);
    match profile.rate {
        Rate::Fps25 => air.advance(None, 0, &mut [[0; 1920]; 3], 0),
        Rate::Fps30 => air.advance(None, 0, &mut [[0; 1600]; 3], 0),
    };
    if !air.current.backup_ready(0) {
        return Err("备用场景缺少视频首帧".into());
    }
    Ok(air)
}

#[derive(Default)]
pub(super) struct Backup {
    air: Option<OnAir>,
    next: u64,
    visible: Option<u64>,
}
impl Backup {
    pub fn open(room: &Room) -> Result<Self> {
        let Some(scene) = &room.config.local_backup else {
            return Ok(Self::default());
        };
        let air = prepare(scene, &room.config.video)?;
        room.standby.local_backup(scene.name.clone());
        Ok(Self {
            air: Some(air),
            ..Self::default()
        })
    }
    pub fn advance<const N: usize>(
        &mut self,
        room: &Room,
        gate: crate::standby::Frame,
        covered: bool,
    ) {
        if gate.active
            && let Some(swap) = room.standby.take_backup(gate)
        {
            self.air = match swap {
                crate::standby::Replacement::Builtin => None,
                crate::standby::Replacement::Scene(air) => Some(*air),
            };
            self.next = 0;
        }
        self.visible = None;
        let Some(air) = &mut self.air else {
            return;
        };
        if !covered {
            return;
        }
        let sample = self.next;
        self.next += N as u64;
        if sample > 0 {
            air.advance(None, sample, &mut [[0; N]; 3], 0);
        }
        let ready = air.current.backup_ready(sample);
        room.standby.backup_missing(!ready);
        if ready {
            self.visible = Some(sample);
        }
    }
    pub fn paint(&mut self, variant: &mut Variant) {
        // Variant::cover has already copied the always-available opaque
        // safety slate. Leave it intact if the backup decoder failed.
        if let (Some(air), Some(sample)) = (&mut self.air, self.visible) {
            air.paint(variant.canvas, sample, &mut variant.rgba);
        }
    }
}
