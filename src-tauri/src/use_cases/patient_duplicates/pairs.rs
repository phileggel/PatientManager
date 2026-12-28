//! Which patients form a candidate pair (PDU-010 to PDU-013, PDU-018). Pure: no I/O.

use std::cmp::Ordering;
use std::collections::HashSet;

use chrono::NaiveDate;
use serde::Serialize;
use specta::Type;

use super::close_names::{ComparedName, PairReason};

/// PDU-012 — what the list shows of one patient of a pair.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct PatientSummary {
    pub id: String,
    pub name: String,
    pub ssn: Option<String>,
    /// Procedures that are not deleted.
    pub procedure_count: u32,
    #[specta(type = Option<String>)]
    pub latest_procedure_date: Option<NaiveDate>,
}

/// PDU-010, PDU-018 — two patients that carry the same name, or close ones.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct DuplicatePair {
    pub reason: PairReason,
    pub first: PatientSummary,
    pub second: PatientSummary,
}

/// A pair has no direction: the smaller identifier first.
pub(super) fn pair_key(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

/// PDU-013 — within a pair: most procedures first, then the one with an INS,
/// then by identifier.
fn precedence(a: &PatientSummary, b: &PatientSummary) -> Ordering {
    let has_ssn = |p: &PatientSummary| known_ssn(p.ssn.as_deref()).is_some();
    b.procedure_count
        .cmp(&a.procedure_count)
        .then_with(|| has_ssn(b).cmp(&has_ssn(a)))
        .then_with(|| a.id.cmp(&b.id))
}

/// An SSN, a blank one being none (PAT-012).
fn known_ssn(ssn: Option<&str>) -> Option<&str> {
    ssn.map(str::trim).filter(|ssn| !ssn.is_empty())
}

/// PDU-010, PDU-018, PAT-022 — why two patients make a pair, if they do: two close names are two
/// people's when each has an SSN and they differ.
pub(super) fn pair_reason(
    (a, a_ssn): (&ComparedName, Option<&str>),
    (b, b_ssn): (&ComparedName, Option<&str>),
) -> Option<PairReason> {
    let is_two_people =
        matches!((known_ssn(a_ssn), known_ssn(b_ssn)), (Some(a), Some(b)) if a != b);
    a.reason_with(b)
        .filter(|reason| *reason == PairReason::SameName || !is_two_people)
}

/// PDU-010, PDU-011, PDU-013, PDU-018 — every two patients whose names are the same or close,
/// minus the dismissed pairs: the same names first, each group ordered by name.
pub(super) fn candidate_pairs(
    mut patients: Vec<PatientSummary>,
    dismissed: &HashSet<(String, String)>,
) -> Vec<DuplicatePair> {
    patients.sort_by(precedence);
    let compared: Vec<(ComparedName, PatientSummary)> = patients
        .into_iter()
        .map(|patient| (ComparedName::new(&patient.name), patient))
        .collect();

    let mut pairs = Vec::new();
    for (i, (name, first)) in compared.iter().enumerate() {
        for (other_name, second) in compared.iter().skip(i + 1) {
            let one = (name, first.ssn.as_deref());
            let Some(reason) = pair_reason(one, (other_name, second.ssn.as_deref())) else {
                continue;
            };
            if !dismissed.contains(&pair_key(&first.id, &second.id)) {
                let pair = DuplicatePair {
                    reason,
                    first: first.clone(),
                    second: second.clone(),
                };
                pairs.push((reason != PairReason::SameName, name.folded(), pair));
            }
        }
    }
    // Stable: two pairs of one name keep the order of their patients.
    pairs.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    pairs.into_iter().map(|(_, _, pair)| pair).collect()
}

/// PAT-021, PAT-022, PAT-025 — the recorded patients whose name is that of a new one, or close
/// to it: the same name first, then as in a pair.
pub(super) fn recorded_like(
    name: &str,
    ssn: Option<&str>,
    mut recorded: Vec<PatientSummary>,
) -> Vec<PatientSummary> {
    recorded.sort_by(precedence);
    let name = ComparedName::new(name);
    let (same, close): (Vec<_>, Vec<_>) = recorded
        .into_iter()
        .filter_map(|patient| {
            let of_patient = ComparedName::new(&patient.name);
            let reason = pair_reason((&name, ssn), (&of_patient, patient.ssn.as_deref()))?;
            Some((reason, patient))
        })
        .partition(|(reason, _)| *reason == PairReason::SameName);
    (same.into_iter().chain(close))
        .map(|(_, patient)| patient)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patient(id: &str, name: &str, ssn: Option<&str>, procedures: u32) -> PatientSummary {
        PatientSummary {
            id: id.to_string(),
            name: name.to_string(),
            ssn: ssn.map(str::to_string),
            procedure_count: procedures,
            latest_procedure_date: None,
        }
    }

    fn ids(pairs: &[DuplicatePair]) -> Vec<(&str, &str)> {
        pairs
            .iter()
            .map(|p| (p.first.id.as_str(), p.second.id.as_str()))
            .collect()
    }

    #[test]
    fn test_pdu_010_same_name_ignoring_case_accents_and_spaces_is_a_pair() {
        let pairs = candidate_pairs(
            vec![
                patient("a", "Dubois Élodie", None, 0),
                patient("b", "  dubois elodie ", None, 0),
                patient("c", "Dubois Elodie-Anne", None, 0),
            ],
            &HashSet::new(),
        );
        assert_eq!(ids(&pairs), vec![("a", "b")]);
    }

    #[test]
    fn test_pdu_010_a_dismissed_pair_is_not_proposed_in_either_direction() {
        let dismissed = HashSet::from([pair_key("b", "a")]);
        let pairs = candidate_pairs(
            vec![
                patient("a", "Martin", None, 0),
                patient("b", "Martin", None, 0),
            ],
            &dismissed,
        );
        assert!(pairs.is_empty());
    }

    #[test]
    fn test_pdu_011_three_patients_with_one_name_give_three_pairs() {
        let pairs = candidate_pairs(
            vec![
                patient("a", "Petit", None, 0),
                patient("b", "Petit", None, 0),
                patient("c", "Petit", None, 0),
            ],
            &HashSet::new(),
        );
        assert_eq!(ids(&pairs), vec![("a", "b"), ("a", "c"), ("b", "c")]);
    }

    #[test]
    fn test_pdu_013_pairs_are_ordered_by_name_ignoring_case_and_accents() {
        let pairs = candidate_pairs(
            vec![
                patient("z1", "Zola", None, 0),
                patient("z2", "Zola", None, 0),
                patient("e1", "Émile", None, 0),
                patient("e2", "emile", None, 0),
            ],
            &HashSet::new(),
        );
        assert_eq!(ids(&pairs), vec![("e1", "e2"), ("z1", "z2")]);
    }

    #[test]
    fn test_pdu_013_most_procedures_first_then_an_ins_then_the_identifier() {
        let by_count = candidate_pairs(
            vec![
                patient("a", "Martin", None, 1),
                patient("b", "Martin", None, 5),
            ],
            &HashSet::new(),
        );
        assert_eq!(ids(&by_count), vec![("b", "a")]);

        let by_ins = candidate_pairs(
            vec![
                patient("a", "Martin", None, 2),
                patient("b", "Martin", Some("1234567890123"), 2),
            ],
            &HashSet::new(),
        );
        assert_eq!(ids(&by_ins), vec![("b", "a")]);

        let by_id = candidate_pairs(
            vec![
                patient("b", "Martin", None, 2),
                patient("a", "Martin", None, 2),
            ],
            &HashSet::new(),
        );
        assert_eq!(ids(&by_id), vec![("a", "b")]);
    }

    #[test]
    fn pdu_018_close_names_come_after_the_same_ones_each_with_its_reason() {
        let pairs = candidate_pairs(
            vec![
                patient("a1", "Alice Bernard", None, 3),
                patient("a2", "Alise Bernard", None, 0),
                patient("z1", "Zoé Roux", None, 0),
                patient("z2", "Roux Zoé", None, 1),
                patient("m1", "Martin", None, 0),
                patient("m2", "MARTIN", None, 0),
            ],
            &HashSet::new(),
        );

        assert_eq!(ids(&pairs), vec![("m1", "m2"), ("a1", "a2"), ("z2", "z1")]);
        let reasons: Vec<PairReason> = pairs.iter().map(|pair| pair.reason).collect();
        assert_eq!(
            reasons,
            [
                PairReason::SameName,
                PairReason::CloseNames,
                PairReason::SwappedNames
            ]
        );
    }

    #[test]
    fn pdu_s3_close_names_with_two_ssns_are_two_people_the_same_name_is_not() {
        let one = Some("1234567890123");
        let other = Some("2234567890123");
        let pairs = |name: &str, a: Option<&str>, b: Option<&str>| {
            candidate_pairs(
                vec![patient("a", "Emma Roux", a, 0), patient("b", name, b, 0)],
                &HashSet::new(),
            )
            .len()
        };

        assert_eq!(pairs("Emmy Roux", one, other), 0);
        assert_eq!(pairs("Emmy Roux", one, None), 1);
        assert_eq!(pairs("Emma Roux", one, other), 1);
    }

    #[test]
    fn pdu_s2_a_dismissed_pair_of_close_names_is_not_proposed_again() {
        let pairs = candidate_pairs(
            vec![
                patient("a", "Léa Moreau", None, 0),
                patient("b", "Léna Moreau", None, 0),
            ],
            &HashSet::from([pair_key("b", "a")]),
        );
        assert!(pairs.is_empty());
    }

    #[test]
    fn pat_025_the_same_name_first_then_most_procedures() {
        let recorded = recorded_like(
            "claire martin",
            Some("1234567890123"),
            vec![
                patient("few", "Clare Martin", None, 1),
                patient("many", "Martin Claire", None, 9),
                patient("same", "Claire Martin", Some("2234567890123"), 0),
                patient("another", "Clairo Martin", Some("2234567890123"), 4),
                patient("far", "Hugo Petit", None, 7),
            ],
        );
        let ids: Vec<&str> = recorded.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["same", "many", "few"]);
    }
}
