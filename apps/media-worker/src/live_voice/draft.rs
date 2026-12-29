//! Local comment drafts may be returned to the operator without consuming
//! another selection. The turn lock serializes model completion, failure,
//! redirection, withdrawal and approval. A late model reply cannot win twice.
use super::*;
use std::time::Instant;

impl Turn {
    fn redirect(&mut self, id: u64, tag: Option<Selection>) -> Result<(), &'static str> {
        if self.id != id
            || self.comment != tag
            || (tag.is_none() != self.guide.is_some())
            || self.team_receipt.is_some()
            || !self.review_required
            || self.draft_ready
            || self.approved.is_some()
            || self.first_sample.is_some()
            || Instant::now() >= self.deadline
        {
            return Err("draft no longer pending");
        }
        // Keep the original deadline and generation, including the worker's
        // receipt for retries of the initial Ask command.
        self.draft_ready = true;
        Ok(())
    }
}

fn announce(id: u64, reason: &str) {
    monitor::report(json!({"cue":{"generation":id,"state":"awaiting_review",
        "draft":"","draft_recovery":reason}}));
}

impl Voice {
    pub fn take_material_draft(&self, id: u64, guide: &Binding) -> Result<(), &'static str> {
        let mut state = self.state.lock().expect("live voice");
        let turn = state
            .turn
            .as_mut()
            .filter(|t| t.guide.as_ref() == Some(guide))
            .ok_or("material question changed")?;
        turn.redirect(id, None)?;
        announce(id, "operator");
        Ok(())
    }
    pub fn take_draft(&self, id: u64, tag: Selection) -> Result<(), &'static str> {
        let mut s = self.state.lock().expect("live voice");
        let turn = s.turn.as_mut().ok_or("stale answer")?;
        turn.redirect(id, Some(tag))?;
        announce(id, "operator");
        Ok(())
    }
}

/// Called for a local comment or an isolated operator question. Keep the response
/// out of the monitor until the same lock has checked for a manual takeover.
pub(super) fn wait(
    id: u64,
    tag: Option<Selection>,
    state: &Mutex<State>,
    dialogue: &mut Dialogue,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<String>, String> {
    loop {
        if cancelled() {
            return Ok(None);
        }
        let reply = dialogue.poll();
        {
            let mut s = state.lock().expect("live voice");
            let Some(t) = s
                .turn
                .as_mut()
                .filter(|t| t.id == id && t.comment == tag && tag.is_none() == t.guide.is_some())
            else {
                return Ok(None);
            };
            if t.draft_ready {
                // An operator took this generation while inference was in flight.
                break;
            }
            if Instant::now() >= t.deadline {
                // The programme clock will publish expiry.
                return Ok(None);
            }
            match reply {
                Some(Reply::Answer(text)) => {
                    t.draft_ready = true;
                    monitor::report(
                        json!({"cue":{"generation":id,"state":"awaiting_review","draft":text}}),
                    );
                    break;
                }
                Some(Reply::Error(_)) => {
                    // Never place transport errors or partially generated text
                    // in an editable draft or an exported session event.
                    t.redirect(id, tag)?;
                    announce(id, "model_error");
                    break;
                }
                Some(_) => return Err("unexpected comment model status".into()),
                None => {}
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    dialogue.cancel();
    Ok(approved_text(id, state, cancelled))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirect_preserves_identity_deadline_and_only_wins_once() {
        let tag = Selection {
            room_output: true,
            number: 4,
            target: 2,
            connection: 9,
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut t = Turn {
            guide: None,
            id: 22,
            deadline,
            comment: Some(tag),
            review_required: true,
            team_receipt: None,
            draft_ready: false,
            approved: None,
            clauses: 0,
            question: None,
            ready: VecDeque::new(),
            complete_text: None,
            spoken: String::new(),
            first_sample: None,
            first_audible: None,
            end_sample: 0,
        };
        assert!(t.redirect(21, Some(tag)).is_err());
        for other in [
            Selection { target: 1, ..tag },
            Selection {
                connection: 10,
                ..tag
            },
            Selection { number: 5, ..tag },
            Selection {
                room_output: false,
                ..tag
            },
        ] {
            assert!(t.redirect(22, Some(other)).is_err());
        }
        t.team_receipt = Some(42);
        assert!(t.redirect(22, Some(tag)).is_err());
        t.team_receipt = None;
        t.deadline = Instant::now();
        assert!(t.redirect(22, Some(tag)).is_err());
        t.deadline = deadline;
        t.redirect(22, Some(tag)).unwrap();
        assert!((t.id, t.deadline, t.comment) == (22, deadline, Some(tag)));
        assert!(t.draft_ready && t.approved.is_none() && t.ready.is_empty());
        assert!(t.redirect(22, Some(tag)).is_err());
    }
}
