use super::*;
use orange_program::materials::Card;

fn setup() -> (Desk, Value) {
    let mut d = Desk::default();
    d.bind_materials(&[Card {
        title: "Only".into(),
        facts: "private-facts".into(),
        code: "ONE".into(),
        approved: true,
        ..Default::default()
    }]);
    let s = json!({"source":"publishing","mode":"scene","session_id":"test",
        "material_qa":{"version":1,"catalog":d.catalogue_digest},
        "cue":{"generation":11},"handoff":{"human":false,"pending":false,"revision":3},
        "standby":{"active":false,"pending":false,"revision":4},
        "scene":{"pending":false,"host_present":true,"version":7,"renderer_pid":14}});
    (d, s)
}

#[test]
fn guided_manual_sends_no_editor_text_and_requires_a_matching_catalogue() {
    let (desk, s) = setup();
    let mut selection = Selection {
        scope: Scope::read(&desk, &s).unwrap(),
        slots: vec![],
        filter: "private-alias".into(),
        model: "local".into(),
        question: "private-question".into(),
        error: false,
    };
    assert!(selection.compose(&desk.library, false).is_none());
    selection.slots.push(0);
    let request = selection.compose(&desk.library, false).unwrap();
    assert_eq!(request["draft"], json!({"method":"manual"}));
    assert!(!request.to_string().contains("private-"));
    assert_eq!(
        selection.compose(&desk.library, true).unwrap()["draft"]["question"],
        "private-question"
    );
    for (key, value) in [("version", 2.into()), ("catalog", "other".into())] {
        let mut next = s.clone();
        next["material_qa"][key] = value;
        assert!(Scope::read(&desk, &next).is_none());
    }
    let mut hidden = s.clone();
    hidden["scene"]["pending"] = true.into();
    assert!(Scope::read(&desk, &hidden).is_none());
    hidden["scene"]["pending"] = false.into();
    hidden["mix"] = json!({"question_input":{"ticket":1}});
    assert!(Scope::read(&desk, &hidden).is_none());
}

#[test]
fn guided_review_is_bound_to_the_original_presenter_and_exact_sources() {
    let (d, mut s) = setup();
    let g = Scope::read(&d, &s)
        .unwrap()
        .binding(&d.library, &[0])
        .unwrap();
    s["cue"] = json!({"generation":12,"guide":g,"picked_slots":[0],"material_refs":["ONE"]});
    let current = Scope::read(&d, &s).unwrap();
    assert!(current.review(&d, &s["cue"]).is_some());
    for key in ["renderer", "scene", "standby", "host", "prior"] {
        let mut cue = s["cue"].clone();
        cue["guide"][key] = 23.into();
        assert!(current.review(&d, &cue).is_none());
    }
    s["cue"]["material_refs"] = json!(["ANOTHER"]);
    assert!(current.review(&d, &s["cue"]).is_none());
}
