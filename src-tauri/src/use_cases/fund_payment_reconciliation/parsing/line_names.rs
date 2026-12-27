//! Tells the fund and the patient of a PDF line apart (FPA-032 to FPA-034). The line
//! writes both names in a row, with no mark between them.

use super::super::dto::NormalizedPdfLine;
use super::super::fund_label::{end_of_fund_number, fund_number};
use crate::context::fund::is_same_identifier;
use crate::shared::domain::folded_text::fold;

struct LineNames {
    fund: String,
    patient: String,
}

/// Writes on each line of a group its own patient and the group's fund, which it returns.
/// `None`, the lines left as they were, when the group cannot be read (FPA-073): a line
/// whose names cannot be told apart, or one with another fund than the first.
pub(super) fn read_group_names(
    lines: &mut [NormalizedPdfLine],
    total_fund_name: &str,
) -> Option<String> {
    let names: Vec<LineNames> = lines
        .iter()
        .map(|line| tell_apart(&line.fund_name, total_fund_name))
        .collect::<Option<_>>()?;
    let fund = names.first()?.fund.clone();
    if !names.iter().all(|line| is_same_fund(&line.fund, &fund)) {
        return None;
    }
    for (line, read) in lines.iter_mut().zip(names) {
        line.fund_name.clone_from(&fund);
        line.patient_name = read.patient;
    }
    Some(fund)
}

/// The fund ends after its number (FPA-032), else it is the total line's whole fund name
/// (FPA-033); what follows is the patient, and there is one (FPA-034).
fn tell_apart(names: &str, total_fund_name: &str) -> Option<LineNames> {
    let (fund, patient) = match end_of_fund_number(names) {
        Some(end) => {
            let (fund, patient) = names.split_at_checked(end)?;
            (fund.trim().to_string(), patient.trim().to_string())
        }
        None => {
            let patient = words_after_fund(names, total_fund_name)?;
            let fund: Vec<&str> = total_fund_name.split_whitespace().collect();
            (fund.join(" "), patient)
        }
    };
    (!patient.is_empty()).then_some(LineNames { fund, patient })
}

/// What follows the fund's whole name, when the line begins with it (FPA-033).
pub(super) fn words_after_fund(names: &str, fund_name: &str) -> Option<String> {
    let fund: Vec<&str> = fund_name.split_whitespace().collect();
    let words: Vec<&str> = names.split_whitespace().collect();
    let (start, rest) = words.split_at_checked(fund.len())?;
    let is_whole_name = start.iter().zip(&fund).all(|(a, b)| fold(a) == fold(b));
    (is_whole_name && !fund.is_empty()).then(|| rest.join(" "))
}

/// Whether the line carries this fund number (FPA-032).
pub(super) fn gives_fund_number(names: &str, number: &str) -> bool {
    fund_number(names) == Some(number)
}

/// Two funds are compared by their numbers, else by their names.
fn is_same_fund(a: &str, b: &str) -> bool {
    match (fund_number(a), fund_number(b)) {
        (Some(a), Some(b)) => a == b,
        _ => is_same_identifier(a, b),
    }
}

#[cfg(test)]
#[path = "line_names_tests.rs"]
mod tests;
