//! Procedure-code matching shared by the versioned benefit and exclusion rules.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Matcher {
    All,
    Codes { codes: Vec<String> },
    Range { from: String, to: String },
}
impl Matcher {
    /// Specificity: a code group beats a range, and a range beats everything.
    pub(super) fn rank(&self) -> i64 {
        match self {
            Matcher::All => 0,
            Matcher::Range { .. } => 1,
            Matcher::Codes { .. } => 2,
        }
    }
    pub(super) fn matches(&self, s: &str) -> bool {
        match self {
            Matcher::All => true,
            Matcher::Codes { codes } => codes.iter().any(|c| c == s),
            Matcher::Range { from, to } => s >= from.as_str() && s <= to.as_str(),
        }
    }
    pub(super) fn overlaps(&self, other: &Matcher) -> bool {
        match (self, other) {
            (Matcher::All, _) | (_, Matcher::All) => true,
            (Matcher::Codes { codes }, m) | (m, Matcher::Codes { codes }) => {
                codes.iter().any(|c| m.matches(c))
            }
            (Matcher::Range { from: a, to: b }, Matcher::Range { from: c, to: d }) => {
                a <= d && c <= b
            }
        }
    }
    pub(super) fn normalize(&mut self) -> ApiResult<()> {
        match self {
            Matcher::All => (),
            Matcher::Codes { codes } => {
                if codes.is_empty() || codes.len() > 100 {
                    return Err(bad("Select 1–100 procedure codes for a code group"));
                }
                let mut seen = HashSet::new();
                for s in codes {
                    *s = code(s)?;
                    if !seen.insert(s.clone()) {
                        return Err(bad("Duplicate procedure code in rule"));
                    }
                }
            }
            Matcher::Range { from, to } => {
                *from = code(from)?;
                *to = code(to)?;
                if from > to {
                    return Err(bad("Code ranges use ascending alphabetical order"));
                }
            }
        }
        Ok(())
    }
}
pub(crate) fn code(s: &str) -> ApiResult<String> {
    let s = s.trim().to_ascii_uppercase();
    if s.is_empty()
        || s.len() > 24
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return Err(bad(
            "Procedure codes require 1–24 ASCII letters, numbers, dots or hyphens",
        ));
    }
    Ok(s)
}
/// Newest version saved for one plan or enrollment.
pub(super) fn latest<'a>(events: &'a [Value], scope: &str, id: i64) -> Option<&'a Value> {
    events
        .iter()
        .filter(|e| e["scope"] == scope && e["target_id"] == id)
        .max_by_key(|e| e["revision"].as_i64().unwrap_or(0))
}
