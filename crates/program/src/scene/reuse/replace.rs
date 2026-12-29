//! Replace selected references without rewriting the original image or
//! changing a saved layer's identity. Each slideshow occurrence is distinct.
pub use crate::scene::assets::StagedImage;
use crate::scene::{Deck, Input, Layer, Scene, assets::valid_digest};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Reference {
    pub scene: u32,
    pub layer: u32,
    /// Zero for an image layer. Slideshow positions start at one.
    pub page: usize,
}

pub fn references(deck: &Deck) -> impl Iterator<Item = (Reference, &Layer, &str)> {
    deck.scenes.iter().flat_map(|scene| {
        scene.layers.iter().flat_map(move |layer| {
            let first = usize::from(layer.slideshow().is_some());
            layer.image_digests().enumerate().map(move |(i, digest)| {
                (
                    Reference {
                        scene: scene.id,
                        layer: layer.id,
                        page: i + first,
                    },
                    layer,
                    digest,
                )
            })
        })
    })
}

fn preserve_masks(before: &Scene, after: &Scene) -> bool {
    if before.mask_count() == 0 {
        return true;
    }
    // A hidden or locked copy can donate a mask to a visible layer. A
    // slideshow donates to each of its pages. Check both old and new peers.
    before.layers.iter().zip(&after.layers).all(|(a, b)| {
        a.image_digests().zip(b.image_digests()).all(|(old, new)| {
            let left = before.page_masks(a, old);
            let right = after.page_masks(b, new);
            left.iter().all(|m| right.contains(m)) && right.iter().all(|m| left.contains(m))
        })
    })
}

pub fn propose(
    deck: &Deck,
    from: &str,
    to: &str,
    selected: &BTreeSet<Reference>,
) -> Result<Deck, String> {
    deck.validate()?;
    if selected.is_empty() {
        return Err("请至少勾选一处需要替换的图片。".into());
    }
    if !valid_digest(from) || !valid_digest(to) {
        return Err("图片标识无效。".into());
    }
    if from == to {
        return Err("新旧图片内容相同，请选择另一张图片。".into());
    }
    let mut result = deck.clone();
    for key in selected {
        let layer = result
            .scenes
            .iter_mut()
            .find(|s| s.id == key.scene)
            .and_then(|s| s.layers.iter_mut().find(|l| l.id == key.layer))
            .ok_or("图层已变更，请重新选择。")?;
        if layer.locked {
            return Err("不能替换已锁定的图层。".into());
        }
        let digest = match &mut layer.input {
            Input::Image { digest, .. } if key.page == 0 => Some(digest),
            Input::Slideshow { show } => key
                .page
                .checked_sub(1)
                .and_then(|i| show.slides.get_mut(i))
                .map(|slide| &mut slide.digest),
            _ => None,
        }
        .ok_or("选中的图片或轮播页已变更。")?;
        if digest != from {
            return Err("图片已变更，请重新选择。".into());
        }
        *digest = to.to_owned();
    }
    for (old, new) in deck.scenes.iter().zip(&result.scenes) {
        if old != new && !preserve_masks(old, new) {
            return Err(format!(
                "场景「{}」的共享遮挡会改变。请一并选择关联图片，或取消该场景的选择。",
                old.name
            ));
        }
    }
    result.validate()?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{
        Rect,
        slideshow::{Show, Slide},
    };

    fn sample() -> Deck {
        let mut deck = Deck::default();
        let mut s = Scene::new(1, "Logo".into());
        s.add(Input::Image {
            digest: "a".repeat(64),
            stretch: true,
        })
        .unwrap();
        s.layers[0].overlay = true;
        s.layers[0].portrait.visible = false;
        s.add(Input::Slideshow {
            show: Show {
                slides: ["a", "c", "a"]
                    .into_iter()
                    .enumerate()
                    .map(|(n, d)| Slide {
                        digest: d.repeat(64),
                        duration_ms: 700 + n as u32 * 111,
                    })
                    .collect(),
                ..Default::default()
            },
        })
        .unwrap();
        deck.scenes[0] = s;
        deck
    }
    #[test]
    fn references_distinguish_repeats_and_only_change_selected_digests() {
        let deck = sample();
        let refs: Vec<_> = references(&deck).map(|(r, _, _)| r).collect();
        assert_eq!(
            refs.iter().map(|r| r.page).collect::<Vec<_>>(),
            [0, 1, 2, 3]
        );
        let apply = |d: &Deck, keys: &[Reference]| {
            propose(
                d,
                &"a".repeat(64),
                &"b".repeat(64),
                &keys.iter().copied().collect(),
            )
        };
        let changed = apply(&deck, &[refs[0], refs[3]]).unwrap();
        let mut expected = deck.clone();
        let Input::Image { digest, .. } = &mut expected.scenes[0].layers[0].input else {
            panic!()
        };
        *digest = "b".repeat(64);
        let Input::Slideshow { show } = &mut expected.scenes[0].layers[1].input else {
            panic!()
        };
        show.slides[2].digest = "b".repeat(64);
        assert_eq!(changed, expected);
        assert!(apply(&deck, &[refs[0], refs[2]]).is_err());
        assert!(apply(&deck, &[Reference { page: 4, ..refs[1] }]).is_err());
        let mut locked = deck.clone();
        locked.scenes[0].layers[1].locked = true;
        assert!(apply(&locked, &[refs[0], refs[1]]).is_err());
        assert_eq!(deck, sample());
    }

    #[test]
    fn hidden_mask_donors_cannot_be_split_or_joined_by_accident() {
        let mut deck = sample();
        let donor = &mut deck.scenes[0].layers[0];
        donor.landscape.visible = false;
        donor.masks.push(Rect::FULL);
        let refs: Vec<_> = references(&deck).map(|(r, _, _)| r).collect();
        let try_set = |d: &Deck, refs: &[Reference]| {
            propose(
                d,
                &"a".repeat(64),
                &"b".repeat(64),
                &refs.iter().copied().collect(),
            )
        };
        assert!(try_set(&deck, &[refs[0]]).is_err());
        assert!(try_set(&deck, &[refs[3]]).is_err());
        let all = [refs[0], refs[1], refs[3]];
        assert!(try_set(&deck, &all).is_ok());
        deck.scenes[0]
            .add(Input::Image {
                digest: "b".repeat(64),
                stretch: true,
            })
            .unwrap();
        assert!(try_set(&deck, &all).is_err());
    }
}
