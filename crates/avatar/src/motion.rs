use crate::Result;
use glam::{Quat, Vec3, Vec4};
use gltf::animation::{Interpolation, Property, util::ReadOutputs};
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Actions {
    pub idle: Option<String>,
    pub greet: Option<String>,
}

pub struct Transform {
    pub scale: Vec3,
    pub rotation: Quat,
    pub translation: Vec3,
}
struct Track {
    node: usize,
    property: Property,
    mode: Interpolation,
    times: Vec<f32>,
    values: Vec<Vec4>,
}
pub struct Clip {
    tracks: Vec<Track>,
    pub(super) duration: f32,
}

impl Clip {
    pub fn read(doc: &gltf::Document, buf: &[u8], name: Option<&str>) -> Result<Option<Self>> {
        let Some(name) = name else {
            return Ok(None);
        };
        let mut matches = doc.animations().filter(|a| a.name() == Some(name));
        let animation = matches
            .next()
            .ok_or_else(|| format!("找不到动作：{name}"))?;
        if matches.next().is_some() {
            return Err(format!("动作名称不唯一：{name}").into());
        }
        let mut tracks = Vec::new();
        let mut duration = 0.0f32;
        let mut keys = 0;
        for channel in animation.channels() {
            let target = channel.target();
            let node = target.node().index();
            let property = target.property();
            let reader = channel.reader(|_| Some(buf));
            let input = reader.read_inputs().ok_or("动作缺少时间数据")?;
            keys += input.len();
            if keys > 500_000 {
                return Err("动作关键帧超出预算".into());
            }
            let times: Vec<_> = input.collect();
            if times.is_empty()
                || times.iter().any(|t| !t.is_finite() || *t < 0.)
                || times.windows(2).any(|t| t[1] <= t[0])
            {
                return Err(format!("{name} 关键帧时间无效").into());
            }
            let values: Vec<Vec4> = match reader.read_outputs().ok_or("动作缺少输出数据")? {
                ReadOutputs::Translations(v) | ReadOutputs::Scales(v) => {
                    v.map(|p| Vec3::from(p).extend(0.)).collect()
                }
                ReadOutputs::Rotations(q) => q.into_f32().map(Vec4::from).collect(),
                ReadOutputs::MorphTargetWeights(_) => {
                    return Err("动作片段暂支持位移、旋转、缩放；讲话形态请使用角色绑定".into());
                }
            };
            let mode = channel.sampler().interpolation();
            let multiple = if mode == Interpolation::CubicSpline {
                3
            } else {
                1
            };
            if values.len() != times.len() * multiple || values.iter().any(|v| !v.is_finite()) {
                return Err(format!("{name} 动作曲线无效").into());
            }
            if property == Property::Rotation
                && (0..times.len()).any(|i| {
                    values[i * multiple + usize::from(multiple == 3)].length_squared() < 1e-8
                })
            {
                return Err("旋转关键帧为零".into());
            }
            duration = duration.max(*times.last().unwrap());
            tracks.push(Track {
                node,
                property,
                mode,
                times,
                values,
            });
        }
        Ok(Some(Self { tracks, duration }))
    }

    pub fn apply(&self, local: &mut [Transform], ms: u64, looping: bool) {
        let seconds = ms as f64 / 1000.;
        let t = if looping && self.duration > 0. {
            (seconds % f64::from(self.duration)) as f32
        } else {
            (seconds as f32).min(self.duration)
        };
        for track in &self.tracks {
            let v = track.at(t);
            let n = &mut local[track.node];
            match track.property {
                Property::Translation => n.translation = v.truncate(),
                Property::Scale => n.scale = v.truncate(),
                Property::Rotation => {
                    if v.length_squared() > 1e-8 {
                        n.rotation = Quat::from_array(v.to_array()).normalize();
                    }
                }
                Property::MorphTargetWeights => unreachable!(),
            }
        }
    }
}

impl Track {
    fn at(&self, t: f32) -> Vec4 {
        let upper = self.times.partition_point(|&key| key <= t);
        let a = upper.saturating_sub(1);
        let b = upper.min(self.times.len() - 1);
        let span = self.times[b] - self.times[a];
        let x = if span > 0. {
            ((t - self.times[a]) / span).clamp(0., 1.)
        } else {
            0.
        };
        match self.mode {
            Interpolation::Step => self.values[a],
            Interpolation::Linear if self.property == Property::Rotation => {
                let q = |i: usize| Quat::from_array(self.values[i].to_array()).normalize();
                Vec4::from_array(q(a).slerp(q(b), x).to_array())
            }
            Interpolation::Linear => self.values[a].lerp(self.values[b], x),
            Interpolation::CubicSpline => {
                let x2 = x * x;
                let x3 = x2 * x;
                self.values[a * 3 + 1] * (2. * x3 - 3. * x2 + 1.)
                    + self.values[a * 3 + 2] * ((x3 - 2. * x2 + x) * span)
                    + self.values[b * 3 + 1] * (-2. * x3 + 3. * x2)
                    + self.values[b * 3] * ((x3 - x2) * span)
            }
        }
    }
}
