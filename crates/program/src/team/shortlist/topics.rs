//! A transient view of pending questions. Keep the row handles, never the
//! question text or account identifiers, in the result.
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    hash::Hash,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group<T> {
    pub accounts: usize,
    pub ids: Vec<T>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Index {
    pub pending: Vec<Group<i64>>,
    pub shortlisted: Vec<Group<i64>>,
}

// Preserve word boundaries, case, signs, decimal points and internal
// punctuation. Similar-looking product codes can have different answers.
fn key(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(word.chars().map(|c| match c {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(u32::from(c) - 0xfee0).unwrap(),
            other => other,
        }));
    }
    out.truncate(out.trim_end_matches(['?', ' ']).len());
    out.chars().any(char::is_alphanumeric).then_some(out)
}

/// Call after moderation, expiry and filtering. Each row occurs once.
/// The caller scopes account keys to their source. Repeated messages from
/// one account remain individually addressable but add no ranking weight.
pub fn group<'a, T, A: Eq + Hash>(
    rows: impl IntoIterator<Item = (T, A, &'a str)>,
) -> Vec<Group<T>> {
    let mut positions = HashMap::new();
    let mut buckets: Vec<(Vec<T>, HashSet<A>)> = Vec::new();
    for (id, who, text) in rows {
        let Some(name) = key(text) else { continue };
        let at = *positions.entry(name).or_insert_with(|| {
            buckets.push(Default::default());
            buckets.len() - 1
        });
        buckets[at].0.push(id);
        buckets[at].1.insert(who);
    }
    let mut groups = buckets
        .into_iter()
        .filter(|(_, authors)| authors.len() >= 2)
        .map(|(ids, authors)| Group {
            accounts: authors.len(),
            ids,
        })
        .collect::<Vec<_>>();
    // Stable sorting preserves the first eligible occurrence on ties.
    groups.sort_by_key(|g| Reverse(g.accounts));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn width_and_question_marks_fold_without_merging_prices_codes_or_intent() {
        assert_eq!(key(" 试播杯　Ａ２  ??？"), key("试播杯 A2"));
        assert_eq!(key("喜欢哪只猫 ？ ？"), key("喜欢哪只猫"));
        assert_eq!(key(" ？？ ！"), None);
        assert_eq!(key("\t\n"), None);
        for (a, b) in [
            ("5.0", "50"),
            ("5", "-5"),
            ("A 2", "A2"),
            ("USB-C", "USBC"),
            ("红色", "不是红色"),
            ("A", "a"),
            ("甲?乙", "甲乙"),
            ("C++", "C"),
        ] {
            assert_ne!(key(a), key(b));
        }
    }

    #[test]
    fn sort_by_independent_accounts_then_queue_order_without_copying_private_fields() {
        let groups = group([
            (9, 1, "猫?"),
            (6, 1, "狗??"),
            (12, 1, "鸟"),
            (1, 1, "狗"),
            (2, 2, "猫"),
            (3, 2, "狗"),
            (11, 1, "鸟"),
            (4, 3, "狗"),
            (5, 7, "杯子"),
            (10, 8, "杯子"),
        ]);
        assert_eq!(
            groups,
            [
                Group {
                    accounts: 3,
                    ids: vec![6, 1, 3, 4]
                },
                Group {
                    accounts: 2,
                    ids: vec![9, 2]
                },
                Group {
                    accounts: 2,
                    ids: vec![5, 10]
                }
            ]
        );
        assert_eq!(
            serde_json::to_value(&groups[0]).unwrap(),
            serde_json::json!({"accounts":3,"ids":[6,1,3,4]})
        );
    }
}
