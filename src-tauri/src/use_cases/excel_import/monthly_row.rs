//! The columns of a monthly sheet, and the cells of one of its rows.

use crate::use_cases::excel_import::excel_codec as codec;

/// The cells of a monthly-sheet row the parse reads, as typed unless said.
pub(super) struct RowCells {
    /// Trimmed (EXI-080).
    pub(super) patient_name: String,
    /// Trimmed; empty for a patient without a fund.
    pub(super) fund_identifier: String,
    pub(super) amount_str: String,
    pub(super) date_cell: String,
    pub(super) payment_method: Option<String>,
    pub(super) confirmed_payment_date_cell: String,
    pub(super) paid_amount: Option<i64>,
    pub(super) awaited_amount: Option<i64>,
}

impl RowCells {
    pub(super) fn read(row: &[calamine::Data], idx: &ColIdx) -> Self {
        // EXI-080 — names are compared trimmed at their ends, then lowercased.
        let patient_name = row
            .get(idx.patient)
            .map(|c| c.to_string().trim().to_string())
            .unwrap_or_default();
        let fund_identifier_raw = row.get(idx.fund).map(|c| c.to_string()).unwrap_or_default();
        // Treat NO_FUND_PLACEHOLDER as no fund (patient without fund).
        let fund_identifier = match fund_identifier_raw.trim() {
            s if s.is_empty() || s == codec::NO_FUND_PLACEHOLDER => String::new(),
            id => id.to_string(),
        };
        let amount_str = row
            .get(idx.amount)
            .map(|c| c.to_string())
            .unwrap_or_default();
        let date_cell = row.get(idx.date).map(|c| c.to_string()).unwrap_or_default();

        // Extract payment fields using dynamic indices
        let payment_method = row
            .get(idx.payment_method)
            .map(|c| c.to_string())
            .and_then(|s| {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            });
        let confirmed_payment_date_cell = row
            .get(idx.confirmed_payment_date)
            .map(|c| c.to_string())
            .unwrap_or_default();
        let paid_amount = row
            .get(idx.paid_amount)
            .map(|c| c.to_string())
            .and_then(|s| s.trim().parse::<f64>().ok())
            .map(|v| (v * 1000.0).round() as i64);
        let awaited_amount = row
            .get(idx.awaited_amount)
            .map(|c| c.to_string())
            .and_then(|s| s.trim().parse::<f64>().ok())
            .map(|v| (v * 1000.0).round() as i64);

        Self {
            patient_name,
            fund_identifier,
            amount_str,
            date_cell,
            payment_method,
            confirmed_payment_date_cell,
            paid_amount,
            awaited_amount,
        }
    }
}

/// Dynamic column index mapping for monthly procedure sheets.
///
/// Supports two formats detected from the header row (ligne 2):
/// - New: CODE | NOM DOCTOLIB | NOM SECU | CAISSE | ADRESSE | TARIF | DATE | ENVOI | T | REMBSE | Versé | En attente | ...
/// - Old: CODE | NOM           |           CAISSE | ADRESSE | TARIF | DATE | ENVOI | T | REMBSE | Versé | En attente | ...
pub(super) struct ColIdx {
    pub(super) patient: usize,
    pub(super) fund: usize,
    pub(super) amount: usize,
    pub(super) date: usize,
    pub(super) payment_method: usize,
    pub(super) confirmed_payment_date: usize,
    pub(super) paid_amount: usize,
    pub(super) awaited_amount: usize,
}

impl ColIdx {
    /// Detect column indices from a header row.
    /// Returns None if essential columns (CAISSE, TARIF, DATE) are not found.
    ///
    /// Both formats share the same offsets relative to CAISSE:
    ///   T = CAISSE+5, REMBSE = CAISSE+6, Versé = CAISSE+7, En attente = CAISSE+8
    pub(super) fn from_header_row(row: &[calamine::Data]) -> Option<Self> {
        use codec::monthly_header as h;

        let mut fund = None;
        let mut amount = None;
        let mut date = None;
        let mut payment_method = None;
        let mut confirmed_payment_date = None;
        let mut paid_amount = None;
        let mut awaited_amount = None;

        for (i, cell) in row.iter().enumerate() {
            let val = cell.to_string();
            let trimmed = val.trim();
            let upper = trimmed.to_uppercase();
            match upper.as_str() {
                s if s == h::FUND => fund = Some(i),
                s if s == h::AMOUNT => amount = Some(i),
                s if s == h::DATE => date = Some(i),
                s if s == h::PAYMENT_METHOD => payment_method = Some(i),
                s if s == h::CONFIRMED_PAYMENT_DATE => confirmed_payment_date = Some(i),
                _ => {}
            }
            // Case-sensitive matches for accented labels.
            match trimmed {
                s if s == h::PAID_AMOUNT => paid_amount = Some(i),
                s if s == h::AWAITED_AMOUNT => awaited_amount = Some(i),
                _ => {}
            }
        }

        let fund = fund?;
        let amount = amount?;
        let date = date?;

        // Default offsets relative to the fund column when optional labels
        // are absent from the header row. These are parser fallback logic
        // (heuristic), not document data mapping — they intentionally stay
        // inline rather than being promoted to the codec.
        Some(ColIdx {
            patient: h::PATIENT_COL,
            fund,
            amount,
            date,
            payment_method: payment_method.unwrap_or(fund + 5),
            confirmed_payment_date: confirmed_payment_date.unwrap_or(fund + 6),
            paid_amount: paid_amount.unwrap_or(fund + 7),
            awaited_amount: awaited_amount.unwrap_or(fund + 8),
        })
    }
}
