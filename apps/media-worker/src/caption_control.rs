//! The command thread reserves a revision. The video loop consumes the
//! whole layout once, before either canvas is painted.
use crate::captions::{
    Layout,
    live::{Edit, Settings, Status},
};
use std::sync::Mutex;

struct State {
    visible: Status,
    next: Option<Settings>,
}
pub(crate) struct Controller {
    state: Mutex<State>,
    history: Option<orange_sessions::Reporter>,
}
impl Controller {
    pub fn new(layout: Layout, history: Option<orange_sessions::Reporter>) -> Self {
        let original = Settings::launch(layout);
        Self {
            history,
            state: Mutex::new(State {
                visible: Status {
                    original,
                    active: original,
                    revision: 0,
                    pending: false,
                    sample_48k: None,
                },
                next: None,
            }),
        }
    }
    pub fn snapshot(&self) -> Status {
        self.state.lock().unwrap().visible
    }
    pub fn queue(&self, edit: Edit) -> Result<u64, &'static str> {
        let mut state = self.state.lock().unwrap();
        if !state.visible.allows(edit) {
            return Err("caption layout changed");
        }
        state.next = Some(edit.settings);
        state.visible.revision += 1;
        state.visible.pending = true;
        Ok(state.visible.revision)
    }
    pub fn frame(&self, sample: u64) -> Settings {
        let mut state = self.state.lock().unwrap();
        if let Some(settings) = state.next.take() {
            state.visible.active = settings;
            state.visible.pending = false;
            state.visible.sample_48k = Some(sample);
            let revision = state.visible.revision;
            drop(state);
            if let Some(history) = &self.history {
                history.observe(
                    &serde_json::json!({"caption_event":{"revision":revision,"sample_48k":sample}}),
                );
            }
            settings
        } else {
            state.visible.active
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_changes_are_atomic_and_stale_or_invalid_edits_never_replace_the_pending_pair() {
        let control = Controller::new(Layout::default(), None);
        let original = control.snapshot().original;
        let mut edit = Edit {
            expected: 0,
            settings: original,
        };
        assert!(control.queue(edit).is_err());
        edit.settings.portrait.style.size = 57;
        edit.settings.landscape.speech = false;
        assert!(control.queue(edit).is_err());
        assert_eq!(control.snapshot().revision, 0);
        edit.settings.portrait.style.size = 54;
        assert_eq!(control.queue(edit), Ok(1));
        assert!(control.snapshot().pending);
        assert_eq!(control.snapshot().active, original);
        assert!(
            control
                .queue(Edit {
                    expected: 1,
                    settings: original
                })
                .is_err()
        );
        assert_eq!(control.frame(3840), edit.settings);
        assert_eq!(control.frame(5760), edit.settings);
        assert_eq!(control.snapshot().sample_48k, Some(3840));
        assert!(!control.snapshot().pending);
        assert!(control.queue(edit).is_err());
        assert_eq!(
            control.queue(Edit {
                expected: 1,
                settings: original
            }),
            Ok(2)
        );
        assert_eq!(control.frame(7680), original);
        assert!(control.snapshot().valid());
    }
}
