use crate::context::fund::Fund;

/// BAS-032 — heuristic fund suggestion for an unmapped label, in priority order:
/// first prefixed extraction (`CPAM`/`CAISSE` + digits matched against a fund's
/// `fund_identifier`), then a name-match fallback scored with a minimum of 3.
/// Both strategies are whitespace-insensitive (`CPAM 93` ≡ `CPAM93`), and a
/// fallback tie between two funds suppresses the suggestion — a wrong guess is
/// worse than none. Informational only (never pre-selected, BAS-033).
pub(super) fn suggest_fund(label: &str, funds: &[Fund]) -> (Option<String>, Option<String>) {
    // Strategy 1: prefixed extraction — CPAM/CAISSE + digits → fund_identifier (BAS-032 §1)
    let cpam_re = regex::Regex::new(r"(?i)(?:CPAM|CAISSE)\s*(\d+)").ok();
    if let Some(re) = &cpam_re {
        if let Some(caps) = re.captures(label) {
            if let Some(num) = caps.get(1) {
                let identifier = num.as_str();
                if let Some(fund) = funds.iter().find(|f| f.fund_identifier == identifier) {
                    return (Some(fund.id.clone()), Some(fund.name.clone()));
                }
            }
        }
    }
    // Strategy 2: name-match fallback, min score 3 (BAS-032 §2)
    let label_upper = label.to_uppercase().replace(' ', "");
    let mut best_score = 0usize;
    let mut best_fund: Option<&Fund> = None;
    let mut ambiguous = false;
    for fund in funds {
        let fund_name_upper = fund.name.to_uppercase().replace(' ', "");
        let score = if label_upper.contains(&fund_name_upper) {
            fund_name_upper.len()
        } else if fund_name_upper.contains(&label_upper) {
            label_upper.len()
        } else {
            label_upper
                .chars()
                .zip(fund_name_upper.chars())
                .take_while(|(a, b)| a == b)
                .count()
        };
        if score < 3 {
            continue;
        }
        if score > best_score {
            best_score = score;
            best_fund = Some(fund);
            ambiguous = false;
        } else if score == best_score {
            ambiguous = true;
        }
    }
    match best_fund {
        Some(fund) if !ambiguous => (Some(fund.id.clone()), Some(fund.name.clone())),
        _ => (None, None),
    }
}
