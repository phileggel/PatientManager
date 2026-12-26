use std::collections::{HashMap, HashSet};

use serde::Serialize;
use specta::Type;

use super::copy::CopiedStatement;
use super::KnownData;
use crate::shared::domain::folded_text::fold;

/// What a place of a copy still holds (ASC-034); never the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub enum RealDataKind {
    Name,
    Ssn,
}

/// Where a copy still holds real data (ASC-034), counted as the unread lines are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RealDataPlace {
    pub page: u32,
    pub line: u32,
    pub kind: RealDataKind,
}

/// The words of a text, whatever their case and accents; a hyphen separates two.
fn words(text: &str) -> Vec<String> {
    fold(text)
        .replace('’', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

fn without_spaces(text: &str) -> String {
    text.split_whitespace().collect()
}

/// ASC-030 — the places of a copy that hold a patient's SSN or whole name, in order.
pub(super) fn real_data_places(copy: &CopiedStatement, known: &KnownData) -> Vec<RealDataPlace> {
    let ssns: Vec<String> = (known.ssns.iter())
        .map(|ssn| without_spaces(ssn))
        .filter(|ssn| !ssn.is_empty())
        .collect();
    // The words of a name are compared in any order: sorted on both sides.
    let mut names: HashMap<usize, HashSet<Vec<String>>> = HashMap::new();
    for name in &known.patient_names {
        let mut name = words(name);
        if name.len() >= 2 {
            name.sort_unstable();
            names.entry(name.len()).or_default().insert(name);
        }
    }
    let holds_a_name = |text: &str| {
        let words = words(text);
        names.iter().any(|(length, names)| {
            words.windows(*length).any(|found| {
                let mut found = found.to_vec();
                found.sort_unstable();
                names.contains(&found)
            })
        })
    };
    let holds_an_ssn = |text: &str| {
        let text = without_spaces(text);
        ssns.iter().any(|ssn| text.contains(ssn))
    };

    (copy.lines.iter())
        .filter(|line| !line.is_masked)
        .flat_map(|line| {
            [
                (holds_a_name(&line.text), RealDataKind::Name),
                (holds_an_ssn(&line.text), RealDataKind::Ssn),
            ]
            .into_iter()
            .filter(|(is_held, _)| *is_held)
            .map(|(_, kind)| RealDataPlace {
                page: line.page,
                line: line.line,
                kind,
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;
