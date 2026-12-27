use super::*;

fn card(code: &str) -> Card {
    Card {
        code: code.into(),
        kind: Type::Product,
        title: "试播杯".into(),
        aliases: "水杯".into(),
        facts: "39 元，橙色".into(),
        script: "试播杯三十九元。".into(),
        approved: true,
    }
}
fn sheet() -> Rundown {
    let cup = card("CUP");
    let copied = cup.segment().unwrap();
    let mut edited = copied.clone();
    edited.text.push_str("本场另有安排。");
    let mut keep = card("keep");
    keep.title = " another ".into();
    Rundown {
        items: vec![copied.clone(), edited, copied],
        materials: Catalog {
            cards: vec![cup, keep],
        },
        ..Default::default()
    }
}
fn legacy(lines: &str) -> Vec<u8> {
    format!("编号,类型,名称,别名,事实,话术\n{lines}").into_bytes()
}
fn approve() -> Decision {
    Decision {
        choice: Choice::Approve,
        ..Default::default()
    }
}

#[test]
fn versioned_export_roundtrips_whitespace_quotes_newlines_and_text_prefixes() {
    let mut catalog = Catalog::default();
    for (i, text) in [
        "=1+2",
        "-3",
        "  +1",
        "@x",
        "\tQ",
        "'@A",
        "'x",
        "\r\n=1",
        "＝1",
        "  two, \"quotes\"\n第二行  ",
    ]
    .into_iter()
    .enumerate()
    {
        let mut c = card(&format!("-{i}"));
        c.facts = text.into();
        c.script = text.into();
        c.approved = i % 2 == 0;
        catalog.cards.push(c);
    }
    let data = catalog.revision_csv().unwrap();
    assert!(data.starts_with(BOM));
    let plain = String::from_utf8(data.clone()).unwrap();
    assert!(plain.contains("\"'=1+2\"") && plain.contains("\"'-0\""));
    for r in csv::Reader::from_reader(&data[BOM.len()..]).records() {
        for cell in r.unwrap().iter() {
            assert!(!cell.trim_start().starts_with(['=', '-', '+', '@', '＝']));
        }
    }
    let mut imported = Catalog::default();
    imported.import_csv(&data).unwrap();
    assert!(imported.published().cards.is_empty());
    for c in &mut catalog.cards {
        c.approved = false;
    }
    assert_eq!(imported, catalog);
    let changed = Rundown {
        materials: catalog,
        ..Default::default()
    };
    let plan = Batch::open(&changed, &data).unwrap();
    assert!(plan.rows().iter().all(|r| r.change == Change::Same));
}

#[test]
fn partial_selection_preserves_order_omitted_rows_and_exact_unselected_copies() {
    let mut r = sheet();
    r.items[2].gestures.push(crate::gesture::script::Mark {
        at_ms: 1660,
        action: crate::gesture::Action::Blink,
    });
    let before = r.clone();
    let data = legacy(
        "cup,商品,试播杯,杯子,49 元,试播杯四十九元。\nHELP,知识,售后,,先联系店员,需要帮助请联系店员。\nDRAFT,商品,预告,,待核对,不播报\n",
    );
    let batch = Batch::open(&r, &data).unwrap();
    assert_eq!(batch.absent, 1);
    assert_eq!(batch.rows()[0].matches, [0, 2]);
    assert!(!batch.rows()[0].ambiguous);
    let mut picks = vec![Decision::default(); 3];
    assert!(batch.apply(&mut r, &picks).is_err());
    picks[0] = approve();
    picks[0].replace.insert(2);
    picks[1] = approve();
    picks[1].append = true;
    picks[2].choose(Choice::Draft);
    let summary = batch.preview(&r, &picks).unwrap();
    assert_eq!(r, before);
    assert_eq!(
        (
            summary.updated,
            summary.added,
            summary.replaced,
            summary.appended,
            summary.retained_copies
        ),
        (1, 2, 1, 1, 1)
    );
    let undo = batch.apply(&mut r, &picks).unwrap();
    assert_eq!(summary, undo.summary);
    let codes = r
        .materials
        .cards
        .iter()
        .map(|c| c.code.as_str())
        .collect::<Vec<_>>();
    assert_eq!(codes, ["cup", "keep", "HELP", "DRAFT"]);
    assert_eq!(r.materials.cards[1], before.materials.cards[1]);
    assert_eq!(&r.items[..2], &before.items[..2]);
    assert_eq!(r.items[2].text, "试播杯四十九元。");
    assert_eq!(r.items[2].gestures, before.items[2].gestures);
    assert_eq!(r.items[3].kind, Kind::Narration);
    let mut frozen = r.clone();
    frozen.freeze(None);
    assert_eq!(frozen.materials.cards.len(), 3);
    assert!(!frozen.materials.cards.iter().any(|c| c.code == "DRAFT"));
    assert!(batch.apply(&mut r, &picks).is_err());
    undo.undo(&mut r).unwrap();
    assert_eq!(r, before);
}

#[test]
fn stale_spreadsheets_require_a_separate_resolution_and_stale_ui_cannot_write() {
    let mut r = sheet();
    let bytes = r.materials.revision_csv().unwrap();
    let edited = String::from_utf8(bytes)
        .unwrap()
        .replacen("39 元", "45 元", 1);
    let current = Batch::open(&r, edited.as_bytes()).unwrap();
    assert_eq!(current.rows()[0].change, Change::Update);
    assert_eq!(current.rows()[1].change, Change::Same);
    r.materials.cards[0].facts = "42 元".into();
    let mut choices = [
        Decision {
            choice: Choice::Draft,
            ..Default::default()
        },
        Decision::default(),
    ];
    assert!(current.apply(&mut r, &choices).is_err());
    let conflict = Batch::open(&r, edited.as_bytes()).unwrap();
    assert_eq!(conflict.rows()[0].change, Change::Conflict);
    assert!(conflict.apply(&mut r, &choices).is_err());
    assert_eq!(r.materials.cards[0].facts, "42 元");
    choices[0].conflict_checked = true;
    let undo = conflict.apply(&mut r, &choices).unwrap();
    assert_eq!(undo.summary.returned_to_draft, 1);
    assert!(!r.materials.cards[0].approved && r.materials.cards[1].approved);
    assert_eq!(r.items, sheet().items);
    r.items[1].text = "later update".into();
    assert!(undo.undo(&mut r).is_err());
    assert_eq!(r.items[1].text, "later update");
    let mut removed = sheet();
    removed.materials.cards.remove(0);
    assert_eq!(
        Batch::open(&removed, edited.as_bytes()).unwrap().rows()[0].change,
        Change::Conflict
    );
}

#[test]
fn ambiguous_or_edited_lines_and_unapproved_changes_cannot_be_replaced() {
    let mut r = sheet();
    let data = legacy("CUP,商品,杯,水,29 元,新话术\n");
    let batch = Batch::open(&r, &data).unwrap();
    let mut choice = approve();
    choice.replace.insert(1);
    assert!(batch.apply(&mut r, &[choice.clone()]).is_err());
    choice.replace.clear();
    choice.replace.insert(0);
    choice.choice = Choice::Draft;
    assert!(batch.apply(&mut r, &[choice.clone()]).is_err());
    choice.choose(Choice::Skip);
    assert!(choice.replace.is_empty() && !choice.append);
    assert_eq!(r, sheet());
    r.materials.cards.push(card("OTHER"));
    let ambiguous = Batch::open(&r, &data).unwrap();
    assert!(ambiguous.rows()[0].ambiguous);
    choice = approve();
    choice.replace.insert(0);
    let before = r.clone();
    assert!(ambiguous.apply(&mut r, &[choice]).is_err());
    assert_eq!(r, before);
}

#[test]
fn combined_limits_and_bad_rows_leave_every_field_unchanged() {
    let mut r = sheet();
    for lines in [
        "C1,商品,杯,,颜色,\nc1,知识,X,,X,X\n",
        "bad,商品,missing\n",
        "BAD,商品,标题,,资料,\"未闭合\nnext,商品,不应丢失,,,\n",
        "ID,其他,标题,,内容,\n",
        "",
    ] {
        assert!(Batch::open(&r, &legacy(lines)).is_err());
    }
    assert!(Batch::open(&r, &vec![b'1'; MAX_BYTES + 1]).is_err());
    let mut broken = String::from_utf8(r.materials.revision_csv().unwrap()).unwrap();
    broken = broken.replace("v1-", "corrupt-");
    assert!(Batch::open(&r, broken.as_bytes()).is_err());
    r.materials
        .cards
        .extend((2..64).map(|i| card(&format!("c{i}"))));
    let data = legacy("CUP,商品,杯,水,29 元,新话术\nNEW,知识,售后,,政策,提示\n");
    let before = r.clone();
    let batch = Batch::open(&r, &data).unwrap();
    assert!(batch.apply(&mut r, &[approve(), approve()]).is_err());
    assert_eq!(r, before);
    batch
        .apply(&mut r, &[approve(), Decision::default()])
        .unwrap();
    assert_eq!(r.materials.cards.len(), 64);
    r.items.resize(64, r.items[0].clone());
    let before = r.clone();
    let batch = Batch::open(&r, &legacy("CUP,商品,新版,,资料,提示\n")).unwrap();
    let mut append = approve();
    append.append = true;
    assert!(batch.apply(&mut r, &[append]).is_err());
    assert_eq!(r, before);
}

#[test]
fn empty_fields_may_be_drafted_but_cannot_gain_approval_or_go_on_air() {
    let mut r = sheet();
    let batch = Batch::open(&r, &legacy("CUP,商品,标题,,,\n")).unwrap();
    assert!(batch.apply(&mut r, &[approve()]).is_err());
    let mut decision = approve();
    decision.choose(Choice::Draft);
    batch.apply(&mut r, &[decision]).unwrap();
    assert!(r.materials.cards[0].segment().is_none());
    assert!(r.materials.lookup("CUP", None).is_empty());
}
