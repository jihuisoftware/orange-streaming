//! Team-scoped, read-only programme overview. The existing cue endpoint
//! continues to authorize and log any requested scene switch.
use super::{Preview, Role, SceneControl, media_fade};
use crate::canvas::Canvas;
use serde::{Deserialize, Serialize};

pub const PAGE: usize = 4;
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub show: i64,
    pub generation: i32,
    pub canvas: Canvas,
    pub sample_48k: i64,
}
pub fn valid_request(after: i64, cursors: &[Cursor]) -> bool {
    after >= 0
        && cursors.len() <= 2 * PAGE
        && cursors.iter().enumerate().all(|(i, c)| {
            c.show > after
                && c.generation > 0
                && c.sample_48k >= 0
                && !cursors[..i]
                    .iter()
                    .any(|p| (p.show, p.canvas) == (c.show, c.canvas))
        })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Starting,
    Live,
    Waiting,
    Unreachable,
    Stopping,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Picture {
    Primary,
    Backup,
    Slate,
    Changing,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Controls {
    pub scene: SceneControl,
    pub media_return: bool,
    pub media_fade: Option<media_fade::Status>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub show: i64,
    pub room: i64,
    pub generation: i32,
    pub title: String,
    pub state: State,
    pub ends_utc: String,
    pub picture: Option<Picture>,
    pub destinations: u32,
    pub sending: u32,
    pub retrying: u32,
    #[serde(default)]
    pub audio_alerts: u32,
    #[serde(default)]
    pub video_alerts: u32,
    pub previews: Vec<Preview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controls: Option<Controls>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Page {
    pub team: i64,
    pub member: i64,
    pub role: Role,
    pub after: i64,
    pub more: bool,
    pub items: Vec<Item>,
}
impl Page {
    pub fn valid_for(&self, team: i64, member: i64, after: i64) -> bool {
        if self.team != team
            || self.member != member
            || self.after != after
            || self.items.len() > PAGE
            || self.more && self.items.len() != PAGE
        {
            return false;
        }
        let mut prior = after;
        for item in &self.items {
            if item.show <= prior
                || item.room <= 0
                || item.generation <= 0
                || item.previews.len() > 2
                || item.sending.saturating_add(item.retrying) > item.destinations
            {
                return false;
            }
            prior = item.show;
            if (item.state != State::Live || item.picture == Some(Picture::Changing))
                && (item.controls.is_some() || !item.previews.is_empty())
            {
                return false;
            }
            if let Some(c) = item.controls {
                let picture = match (c.scene.backup, c.scene.custom_backup) {
                    (false, _) => Picture::Primary,
                    (true, true) => Picture::Backup,
                    (true, false) => Picture::Slate,
                };
                if self.role == Role::Viewer
                    || c.scene.pending
                    || c.scene.sample_48k.is_none()
                    || item.picture != Some(picture)
                    || c.media_fade.is_some_and(|m| !m.reading.valid())
                {
                    return false;
                }
            }
            for (i, p) in item.previews.iter().enumerate() {
                if (p.show, p.generation) != (item.show, item.generation)
                    || item.previews[..i]
                        .iter()
                        .any(|other| other.canvas == p.canvas)
                {
                    return false;
                }
                match (p.sample_48k, p.age_ms) {
                    (None, None) if p.jpeg.is_none() => {}
                    (Some(s), Some(a))
                        if s >= 0
                            && (0..super::PREVIEW_FRESH_MS as i64).contains(&a)
                            && p.jpeg.as_ref().is_none_or(|v| v.len() <= 65536)
                            && item.controls.is_none_or(|c| {
                                c.scene.sample_48k.is_some_and(|at| s as u64 >= at)
                            }) => {}
                    _ => return false,
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Item {
        Item {
            show: 11,
            room: 12,
            generation: 3,
            title: "test".into(),
            state: State::Live,
            ends_utc: String::new(),
            picture: Some(Picture::Primary),
            destinations: 2,
            sending: 1,
            retrying: 1,
            audio_alerts: 0,
            video_alerts: 0,
            previews: vec![Preview {
                show: 11,
                generation: 3,
                canvas: Canvas::Landscape,
                sample_48k: Some(48000),
                age_ms: Some(246),
                jpeg: None,
            }],
            controls: Some(Controls {
                scene: SceneControl {
                    revision: 1,
                    backup: false,
                    custom_backup: false,
                    pending: false,
                    sample_48k: Some(48000),
                    elapsed_ms: None,
                    receipt: None,
                    blocked_by: None,
                },
                media_return: false,
                media_fade: None,
            }),
        }
    }
    #[test]
    fn multiview_rejects_crossed_frames_controls_and_unbounded_pages() {
        let page = Page {
            team: 2,
            member: 7,
            role: Role::Operator,
            after: 1,
            more: false,
            items: vec![sample()],
        };
        assert!(page.valid_for(2, 7, 1));
        assert!(!page.valid_for(3, 7, 1) && !page.valid_for(2, 9, 1) && !page.valid_for(2, 7, 0));
        let mut viewer = page.clone();
        viewer.role = Role::Viewer;
        assert!(!viewer.valid_for(2, 7, 1));
        viewer.items[0].controls = None;
        assert!(viewer.valid_for(2, 7, 1));
        for edit in 0..11 {
            let mut broken = page.clone();
            let row = &mut broken.items[0];
            match edit {
                0 => row.state = State::Waiting,
                1 => row.picture = Some(Picture::Changing),
                2 => row.previews[0].show -= 1,
                3 => row.previews[0].generation -= 1,
                4 => row.previews[0].sample_48k = Some(0),
                5 => row.previews[0].age_ms = Some(super::super::PREVIEW_FRESH_MS as i64),
                6 => row.previews.push(row.previews[0].clone()),
                7 => row.previews[0].jpeg = Some("0".repeat(65537)),
                8 => row.controls.as_mut().unwrap().scene.pending = true,
                9 => broken.items.push(sample()),
                _ => row.sending = 3,
            }
            assert!(!broken.valid_for(2, 7, 1), "{edit}");
        }
        let mut full = page;
        full.more = true;
        assert!(!full.valid_for(2, 7, 1));
        for n in 1..PAGE {
            let mut item = sample();
            item.show += n as i64;
            item.room += n as i64;
            item.previews[0].show = item.show;
            full.items.push(item);
        }
        assert!(full.valid_for(2, 7, 1));
        let mut extra = sample();
        extra.show = 30;
        extra.previews[0].show = 30;
        full.items.push(extra);
        assert!(!full.valid_for(2, 7, 1));
    }
    #[test]
    fn multiview_requires_one_cursor_per_visible_show_and_layout() {
        let cursor = Cursor {
            show: 7,
            generation: 2,
            canvas: Canvas::Landscape,
            sample_48k: 120,
        };
        let portrait = Cursor {
            canvas: Canvas::Portrait,
            ..cursor
        };
        assert!(valid_request(0, &[cursor, portrait]));
        assert!(!valid_request(-1, &[]) && !valid_request(7, &[cursor]));
        assert!(!valid_request(
            1,
            &[
                cursor,
                Cursor {
                    generation: 3,
                    ..cursor
                }
            ]
        ));
        assert!(!valid_request(
            1,
            &[Cursor {
                sample_48k: -1,
                ..cursor
            }]
        ));
        let too_many = (1..=PAGE as i64 * 2 + 1)
            .map(|show| Cursor { show, ..cursor })
            .collect::<Vec<_>>();
        assert!(!valid_request(0, &too_many));
        let command = super::super::Action::Multiview {
            after: 0,
            cursors: vec![],
        };
        assert_eq!(command.permission(), Role::Viewer);
        assert!(!command.changes_data());
    }
}
