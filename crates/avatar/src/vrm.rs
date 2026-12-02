use crate::Result;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Avatar {
    #[serde(skip)]
    pub copies: Vec<RotationCopy>,
    #[serde(skip)]
    pub skipped_constraints: usize,
    spec_version: String,
    pub meta: Meta,
    humanoid: Humanoid,
    #[serde(default)]
    expressions: Expressions,
}
#[derive(Clone, Copy, Deserialize)]
pub(crate) struct RotationCopy {
    pub source: usize,
    #[serde(default = "one")]
    pub weight: f32,
    #[serde(skip)]
    pub destination: usize,
}
fn one() -> f32 {
    1.
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Meta {
    pub name: String,
    pub authors: Vec<String>,
    pub license_url: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub other_license_url: Option<String>,
    #[serde(default)]
    pub credit_notation: Option<String>,
    #[serde(default)]
    pub commercial_usage: Option<String>,
    #[serde(default)]
    pub avatar_permission: Option<String>,
    #[serde(default)]
    pub allow_redistribution: bool,
    #[serde(default)]
    pub modification: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Humanoid {
    human_bones: BTreeMap<String, Bone>,
}
#[derive(Deserialize)]
struct Bone {
    node: usize,
}
#[derive(Default, Deserialize)]
struct Expressions {
    #[serde(default)]
    preset: BTreeMap<String, Expression>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Expression {
    #[serde(default)]
    pub is_binary: bool,
    #[serde(default)]
    pub morph_target_binds: Vec<Bind>,
    #[serde(default)]
    pub override_blink: Override,
    #[serde(default)]
    pub override_mouth: Override,
}
#[derive(Default, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Override {
    #[default]
    None,
    Block,
    Blend,
}
#[derive(Deserialize)]
pub(crate) struct Bind {
    pub node: usize,
    pub index: usize,
    pub weight: f32,
}
impl Avatar {
    pub fn parse(json: &[u8]) -> Result<Self> {
        let mut root: Value = serde_json::from_slice(json)?;
        let ext = root
            .pointer_mut("/extensions/VRMC_vrm")
            .ok_or("需要 VRM 1.0 的 VRMC_vrm 扩展；VRM 0.x 需在制作工具中转换")?;
        let mut avatar: Self = serde_json::from_value(ext.take())?;
        if avatar.spec_version != "1.0" {
            return Err("仅支持 VRM 1.0 正式版本".into());
        }
        if !root["extensionsUsed"]
            .as_array()
            .is_some_and(|items| items.iter().any(|v| v == "VRMC_vrm"))
        {
            return Err("VRMC_vrm 未在 extensionsUsed 登记".into());
        }
        let m = &avatar.meta;
        if m.name.trim().is_empty()
            || m.name.chars().count() > 96
            || m.authors.is_empty()
            || m.authors.iter().any(|a| a.trim().is_empty())
            || m.license_url.trim().is_empty()
        {
            return Err("VRM 缺少可用的模型名称、作者或许可证".into());
        }
        let mut pending = Vec::new();
        let nodes = root["nodes"].as_array().ok_or("VRM 缺少节点")?;
        if nodes.len() > 2048 {
            return Err("VRM 节点数超出预算".into());
        }
        for (destination, node) in nodes.iter().enumerate() {
            if let Some(ext) = node.pointer("/extensions/VRMC_node_constraint") {
                if ext["specVersion"] != "1.0" || ext.pointer("/constraint/rotation").is_none() {
                    avatar.skipped_constraints += 1;
                    continue;
                }
                let mut copy: RotationCopy =
                    serde_json::from_value(ext["constraint"]["rotation"].clone())?;
                if copy.source >= nodes.len() || !(0.0..=1.).contains(&copy.weight) {
                    return Err("无效的 VRM 旋转约束".into());
                }
                copy.destination = destination;
                pending.push(copy);
            }
        }
        // Local rotation constraints may themselves have a constrained source.
        while !pending.is_empty() {
            let blocked: HashSet<_> = pending.iter().map(|c| c.destination).collect();
            let count = pending.len();
            pending.retain(|c| {
                if blocked.contains(&c.source) {
                    true
                } else {
                    avatar.copies.push(*c);
                    false
                }
            });
            if pending.len() == count {
                return Err("VRM 旋转约束存在循环".into());
            }
        }
        Ok(avatar)
    }
    pub fn bone(&self, name: &str) -> Option<usize> {
        self.humanoid.human_bones.get(name).map(|b| b.node)
    }
    pub fn rig(
        &self,
        parents: &[Option<usize>],
        active: &[bool],
        scales: &[glam::Vec3],
    ) -> Result<()> {
        let mut unique = HashSet::new();
        for bone in self.humanoid.human_bones.values() {
            if !active.get(bone.node).copied().unwrap_or(false)
                || !unique.insert(bone.node)
                || scales[bone.node].min_element() <= 0.
            {
                return Err("人形骨骼必须在当前场景中，使用唯一节点及正缩放".into());
            }
        }
        let chain = |names: &[&str]| -> Result<()> {
            let mut previous = None;
            for &name in names {
                let optional = matches!(
                    name,
                    "chest" | "upperChest" | "neck" | "jaw" | "leftShoulder" | "rightShoulder"
                );
                let Some(node) = self.bone(name) else {
                    if optional {
                        continue;
                    }
                    return Err(format!("VRM 缺少必需骨骼 {name}").into());
                };
                if let Some(parent) = previous {
                    let mut p = parents[node];
                    while p.is_some() && p != Some(parent) {
                        p = parents[p.unwrap()];
                    }
                    if p.is_none() {
                        return Err(format!("VRM 骨骼 {name} 的父子关系无效").into());
                    }
                }
                previous = Some(node);
            }
            Ok(())
        };
        if self.bone("upperChest").is_some() && self.bone("chest").is_none() {
            return Err("upperChest 需要 chest".into());
        }
        chain(&[
            "hips",
            "spine",
            "chest",
            "upperChest",
            "neck",
            "head",
            "jaw",
        ])?;
        for side in ["left", "right"] {
            let names = [
                "Shoulder", "UpperArm", "LowerArm", "Hand", "UpperLeg", "LowerLeg", "Foot",
            ]
            .map(|s| format!("{side}{s}"));
            chain(&[
                "spine",
                "chest",
                "upperChest",
                &names[0],
                &names[1],
                &names[2],
                &names[3],
            ])?;
            chain(&["hips", &names[4], &names[5], &names[6]])?;
        }
        Ok(())
    }
    pub fn expression(&self, name: &str) -> Option<&Expression> {
        self.expressions
            .preset
            .get(name)
            .filter(|e| !e.morph_target_binds.is_empty())
    }
    pub fn credit(&self) -> String {
        let m = &self.meta;
        format!(
            "{} · {} · {}{}",
            m.name,
            m.authors.join("、"),
            m.license_url,
            m.other_license_url
                .as_ref()
                .map(|url| format!(" · {url}"))
                .unwrap_or_default()
        )
    }
    pub fn terms(&self) -> String {
        let m = &self.meta;
        format!(
            "模型授权字段：使用者 {}，商用 {}，署名 {}，再分发 {}，修改 {}",
            m.avatar_permission.as_deref().unwrap_or("onlyAuthor"),
            m.commercial_usage.as_deref().unwrap_or("personalNonProfit"),
            m.credit_notation.as_deref().unwrap_or("required"),
            if m.allow_redistribution {
                "允许"
            } else {
                "未授权"
            },
            m.modification.as_deref().unwrap_or("prohibited")
        )
    }
}
