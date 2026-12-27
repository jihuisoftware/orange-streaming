//! Operator-approved room material. Only published entries may ground public responses.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Type {
    Product,
    #[default]
    Knowledge,
}
impl Type {
    pub fn label(self) -> &'static str {
        match self {
            Self::Product => "商品",
            Self::Knowledge => "知识",
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Card {
    pub code: String,
    pub title: String,
    pub kind: Type,
    pub aliases: String,
    pub facts: String,
    pub script: String,
    pub approved: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Reference {
    pub code: String,
    pub title: String,
    pub facts: String,
}

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Catalog {
    pub cards: Vec<Card>,
}

/// Ordered positions in the approved launch catalogue. The digest binds
/// these positions to the exact cards reviewed on the desk. No free-form
/// facts, provider identifiers or unapproved drafts enter this request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picks {
    pub slots: Vec<u8>,
    digest: String,
}
impl Picks {
    pub const LIMIT: usize = 3;
    pub fn valid_slots(slots: &[u8]) -> bool {
        (1..=Self::LIMIT).contains(&slots.len())
            && slots
                .iter()
                .enumerate()
                .all(|(i, n)| usize::from(*n) < Catalog::MAX && !slots[..i].contains(n))
    }
}
impl Catalog {
    fn selected(&self, slots: &[u8]) -> Option<Vec<&Card>> {
        if !Picks::valid_slots(slots) {
            return None;
        }
        slots
            .iter()
            .map(|i| {
                self.cards.get(usize::from(*i)).filter(|c| {
                    c.approved && !c.title.trim().is_empty() && !c.facts.trim().is_empty()
                })
            })
            .collect()
    }
    pub fn pick(&self, slots: &[u8]) -> Option<Picks> {
        let cards = self.selected(slots)?;
        let payload = serde_json::to_vec(&(slots, cards)).ok()?;
        Some(Picks {
            slots: slots.to_vec(),
            digest: format!("{:x}", Sha256::digest(payload)),
        })
    }
    pub fn resolve(&self, picks: &Picks) -> Option<Vec<&Card>> {
        if &self.pick(&picks.slots)? != picks {
            return None;
        }
        self.selected(&picks.slots)
    }
    pub fn chosen_references(&self, picks: &Picks) -> Option<Vec<Reference>> {
        Some(
            self.resolve(picks)?
                .into_iter()
                .map(Reference::from)
                .collect(),
        )
    }
}
impl From<&Card> for Reference {
    fn from(c: &Card) -> Self {
        Self {
            code: c.code.clone(),
            title: c.title.clone(),
            facts: c.facts.clone(),
        }
    }
}

fn normalized(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
impl Catalog {
    pub const MAX: usize = 64;
    pub fn validate(&self) -> Result<(), String> {
        if self.cards.len() > Self::MAX {
            return Err("每个房间最多 64 条资料".into());
        }
        let mut size = 0;
        let mut codes = HashSet::new();
        for (i, c) in self.cards.iter().enumerate() {
            if c.code.trim().is_empty()
                || c.code.len() > 64
                || !c
                    .code
                    .chars()
                    .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.'))
                || !codes.insert(c.code.to_lowercase())
            {
                return Err(format!("第 {} 条资料编号为空、过长或重复", i + 1));
            }
            if c.title.chars().count() > 80
                || c.aliases.chars().count() > 180
                || c.facts.chars().count() > 800
                || c.script.chars().count() > 2000
            {
                return Err(format!("资料 {} 超出字段长度", c.code));
            }
            if c.approved && (c.title.trim().is_empty() || c.facts.trim().is_empty()) {
                return Err(format!("资料 {} 缺少名称或事实内容，无法审核", c.code));
            }
            size += c.code.len() + c.title.len() + c.aliases.len() + c.facts.len() + c.script.len();
        }
        if size > 96 * 1024 {
            return Err("资料总大小超过 96 KiB".into());
        }
        Ok(())
    }
    pub fn published(&self) -> Self {
        Self {
            cards: self.cards.iter().filter(|c| c.approved).cloned().collect(),
        }
    }
    fn matches(&self, query: &str) -> Vec<Reference> {
        let q = normalized(query);
        let mut matches: Vec<_> = self
            .cards
            .iter()
            .filter(|c| c.approved)
            .filter_map(|c| {
                let score = std::iter::once(c.title.as_str())
                    .chain(std::iter::once(c.code.as_str()))
                    .chain(c.aliases.split([',', '，', '、', ';', '；', '\n']))
                    .map(normalized)
                    .filter(|term| !term.is_empty() && q.contains(term))
                    .map(|s| s.chars().count())
                    .max()?;
                Some((score, c))
            })
            .collect();
        matches.sort_by(|(a, x), (b, y)| b.cmp(a).then(x.code.cmp(&y.code)));
        matches
            .into_iter()
            .take(3)
            .map(|(_, c)| Reference::from(c))
            .collect()
    }
    /// Explicit product names win. A short follow-up can reuse the last mentioned item.
    pub fn lookup(&self, query: &str, previous: Option<&str>) -> Vec<Reference> {
        let direct = self.matches(query);
        if !direct.is_empty() {
            return direct;
        }
        if (["它", "这个", "这款", "刚才"]
            .iter()
            .any(|word| query.contains(word))
            || [
                "价格是",
                "容量是",
                "什么颜色",
                "多少钱",
                "库存有",
                "尺寸是",
                "怎么发货",
            ]
            .iter()
            .any(|word| query.trim().starts_with(word)))
            && let Some(prev) = previous
        {
            return self.matches(prev);
        }
        vec![]
    }

    /// A CSV import is atomic and always enters draft state. Identical imports cannot silently replace approved facts.
    pub fn import_csv(&mut self, bytes: &[u8]) -> Result<usize, String> {
        if bytes.len() > 256 * 1024 {
            return Err("CSV 超过 256 KiB".into());
        }
        let mut csv = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_reader(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes));
        let headers = csv.headers().map_err(|e| e.to_string())?;
        if !headers
            .iter()
            .eq(["编号", "类型", "名称", "别名", "事实", "话术"])
        {
            return Err("CSV 表头应为：编号,类型,名称,别名,事实,话术".into());
        }
        let mut next = self.clone();
        let before = next.cards.len();
        for row in csv.records() {
            let row = row.map_err(|e| e.to_string())?;
            let kind = match &row[1] {
                "商品" => Type::Product,
                "知识" => Type::Knowledge,
                _ => return Err("类型应为商品或知识".into()),
            };
            next.cards.push(Card {
                code: row[0].into(),
                kind,
                title: row[2].into(),
                aliases: row[3].into(),
                facts: row[4].into(),
                script: row[5].into(),
                approved: false,
            });
            if next.cards.len() > Self::MAX {
                return Err("导入后超过房间资料数量上限".into());
            }
        }
        next.validate()?;
        let count = next.cards.len() - before;
        *self = next;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_bind_ordered_approved_rows_and_their_exact_versions() {
        let mut catalog = Catalog {
            cards: (0..5)
                .map(|i| Card {
                    code: format!("code{i}"),
                    title: format!("产品 {i}"),
                    facts: format!("内容 {i}"),
                    script: "private line".into(),
                    approved: i != 3,
                    ..Default::default()
                })
                .collect(),
        };
        for slots in [
            &[][..],
            &[3],
            &[0, 3],
            &[0, 1, 0],
            &[0, 1, 2, 4],
            &[8],
            &[64],
        ] {
            assert!(catalog.pick(slots).is_none());
        }
        let chosen = catalog.pick(&[2, 1, 0]).unwrap();
        let json = serde_json::to_string(&chosen).unwrap();
        for marker in ["code", "private", "产品", "内容"] {
            assert!(!json.contains(marker));
        }
        let roundtrip = serde_json::from_str::<Picks>(&json).unwrap();
        let refs = catalog.chosen_references(&roundtrip).unwrap();
        assert_eq!(
            refs.iter().map(|r| r.code.as_str()).collect::<Vec<_>>(),
            ["code2", "code1", "code0"]
        );
        let mut forged = chosen.clone();
        forged.slots.reverse();
        assert!(catalog.resolve(&forged).is_none());
        let mut wire = serde_json::to_value(&chosen).unwrap();
        wire["facts"] = "arbitrary text".into();
        assert!(serde_json::from_value::<Picks>(wire).is_err());
        catalog.cards[1].approved = false;
        assert!(catalog.resolve(&chosen).is_none());
        catalog.cards[1].approved = true;
        catalog.cards[1].facts.push('a');
        assert!(catalog.resolve(&chosen).is_none());
    }
    #[test]
    fn csv_import_is_atomic_and_review_is_required_for_retrieval() {
        let mut lib = Catalog::default();
        let csv = "编号,类型,名称,别名,事实,话术\nC1,商品,砂橘样杯,样杯,\"颜色为雾青色，容量 350 毫升。\n适合冷水。\",讲解本款水杯。\n";
        assert_eq!(lib.import_csv(csv.as_bytes()).unwrap(), 1);
        assert!(lib.lookup("样杯是什么颜色", None).is_empty());
        lib.cards[0].approved = true;
        assert_eq!(lib.lookup("你们的样杯怎么样", None)[0].code, "C1");
        assert_eq!(
            lib.lookup("它的颜色呢", Some("你们的样杯怎么样"))[0].code,
            "C1"
        );
        assert!(
            lib.lookup("陌生商品价格多少", Some("你们的样杯怎么样"))
                .is_empty()
        );
        let snapshot = lib.clone();
        assert!(lib.import_csv(csv.as_bytes()).is_err());
        assert_eq!(lib, snapshot);
    }
}
