/// Fund caching to eliminate N+1 queries
use crate::context::fund::{is_same_identifier, same_funds, Fund, FundRepository};
use crate::context::procedure::Procedure;
use crate::shared::domain::folded_text::fold_words;
use crate::shared::logger::BACKEND;
use crate::use_cases::fund_payment_reconciliation::dto::{AnomalyType, NormalizedPdfLine};
use crate::use_cases::fund_payment_reconciliation::fund_label::fund_identifier_of;
use std::sync::Arc;

/// Cache of all funds loaded at reconciliation start
pub(crate) struct FundCache {
    funds: Vec<Fund>,
}

impl FundCache {
    /// Build fund cache by loading all funds once
    /// Instead of calling fund_repository.read_fund() N times, load all once
    pub(crate) async fn build(fund_repository: Arc<dyn FundRepository>) -> anyhow::Result<Self> {
        tracing::debug!(target: BACKEND, "Building fund cache (single query instead of N lookups)");

        let funds = fund_repository.read_all_funds().await?;

        tracing::info!(
            target: BACKEND,
            fund_count = funds.len(),
            "Fund cache built with {} funds",
            funds.len()
        );

        Ok(Self { funds })
    }

    /// The recorded funds a statement's label names (FPA-055): none when it is
    /// unknown, several when one is recorded twice.
    pub(crate) fn fund_ids_of(&self, label: &str) -> Vec<String> {
        same_funds(&self.funds, &fund_identifier_of(label))
            .into_iter()
            .map(|fund| fund.id.clone())
            .collect()
    }

    /// Check fund anomaly using pre-loaded cache instead of DB lookup
    /// This replaces check_fund_anomaly() in reconciliation to avoid N+1 queries
    pub(crate) fn check_fund_anomaly(
        &self,
        pdf_line: &NormalizedPdfLine,
        procedure: &Procedure,
    ) -> Option<AnomalyType> {
        if let Some(db_fund_id) = &procedure.fund_id {
            if let Some(fund) = self.funds.iter().find(|fund| fund.id == *db_fund_id) {
                // FPA-110 — whole words: the fund 93 is not in "CPAM n° 931".
                let label = &pdf_line.fund_name;
                let fund_matches =
                    is_same_identifier(&fund_identifier_of(label), &fund.fund_identifier)
                        || holds_words(label, &fund.name)
                        || holds_words(label, &fund.fund_identifier);
                if !fund_matches {
                    return Some(AnomalyType::FundMismatch);
                }
            }
        }
        None
    }
}

/// Whether a text holds these words, whole and in this order, case and accents ignored.
fn holds_words(text: &str, words: &str) -> bool {
    format!(" {} ", fold_words(text)).contains(&format!(" {} ", fold_words(words)))
}

#[cfg(test)]
impl FundCache {
    /// Helper for creating test fixtures with predefined funds
    pub fn for_test(funds: Vec<Fund>) -> Self {
        Self { funds }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::fund::FundRepository;
    use async_trait::async_trait;

    struct MockFundRepository {
        funds: Vec<Fund>,
    }

    #[async_trait]
    impl FundRepository for MockFundRepository {
        async fn create_fund(&self, _: &str, _: &str) -> anyhow::Result<Fund> {
            unimplemented!()
        }
        async fn read_fund(&self, _: &str) -> anyhow::Result<Option<Fund>> {
            unimplemented!()
        }
        async fn read_all_funds(&self) -> anyhow::Result<Vec<Fund>> {
            Ok(self.funds.clone())
        }
        async fn update_fund(&self, _: Fund) -> anyhow::Result<Fund> {
            unimplemented!()
        }
    }

    fn create_pdf_line(fund_name: &str) -> NormalizedPdfLine {
        use chrono::NaiveDate;
        NormalizedPdfLine {
            line_index: 0,
            payment_date: NaiveDate::from_ymd_opt(2025, 5, 15).unwrap(),
            invoice_number: "INV001".to_string(),
            fund_name: fund_name.to_string(),
            patient_name: "Test Patient".to_string(),
            ssn: "123456789".to_string(),
            nature: "SF".to_string(),
            procedure_start_date: NaiveDate::from_ymd_opt(2025, 5, 10).unwrap(),
            procedure_end_date: NaiveDate::from_ymd_opt(2025, 5, 10).unwrap(),
            is_period: false,
            amount: 50000,
        }
    }

    fn create_procedure(fund_id: Option<&str>) -> Procedure {
        Procedure::new(
            "patient-1".to_string(),
            fund_id.map(|s| s.to_string()),
            "proc-type-1".to_string(),
            chrono::NaiveDate::from_ymd_opt(2025, 5, 10).unwrap(),
            50000,
            crate::context::procedure::PaymentMethod::None,
            None,
            None,
            None,
            crate::context::procedure::ProcedureStatus::None,
        )
        .expect("Procedure creation failed")
    }

    #[tokio::test]
    async fn test_fund_cache_build() {
        let fund = Fund::new("CPAM n° 931".to_string(), "CPAM 931".to_string())
            .expect("Fund creation failed");

        let repo = Arc::new(MockFundRepository { funds: vec![fund] });

        let result = FundCache::build(repo).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_fund_cache_empty() {
        let repo = Arc::new(MockFundRepository { funds: vec![] });
        let result = FundCache::build(repo).await;
        assert!(result.is_ok());
    }

    #[test]
    fn fpa_110_a_number_is_compared_whole() {
        for (label, identifier, expected) in [
            ("CPAM n° 931", "931", None),
            ("CPAM n°931", "931", None),
            ("CPAM n° 931", "93", Some(AnomalyType::FundMismatch)),
        ] {
            let fund = Fund::new(identifier.to_string(), "Autre".to_string()).expect("a fund");
            let proc = create_procedure(Some(&fund.id));
            let cache = FundCache::for_test(vec![fund]);

            let anomaly = cache.check_fund_anomaly(&create_pdf_line(label), &proc);
            assert_eq!(anomaly, expected, "{label}, {identifier}");
        }
    }

    #[test]
    fn fpa_110_a_label_is_compared_with_the_name_and_the_identifier_case_and_accents_ignored() {
        for (identifier, name) in [("mutuelle GENERALE", "Autre"), ("12", "MUTUELLE GENERALE")] {
            let fund = Fund::new(identifier.to_string(), name.to_string()).expect("a fund");
            let proc = create_procedure(Some(&fund.id));
            let cache = FundCache::for_test(vec![fund]);

            let anomaly = cache.check_fund_anomaly(&create_pdf_line("Mutuelle générale"), &proc);
            assert_eq!(anomaly, None, "{identifier}, {name}");
        }
    }

    #[test]
    fn test_check_fund_anomaly_mismatch() {
        let fund = Fund::new("fund-931".to_string(), "CPAM 931".to_string())
            .expect("Fund creation failed");

        let fund_id = fund.id.clone();
        let cache = FundCache::for_test(vec![fund]);
        let pdf_line = create_pdf_line("MGEN"); // Different fund
        let proc = create_procedure(Some(&fund_id));

        let anomaly = cache.check_fund_anomaly(&pdf_line, &proc);
        assert_eq!(anomaly, Some(AnomalyType::FundMismatch));
    }

    #[test]
    fn test_check_fund_anomaly_no_procedure_fund() {
        let fund = Fund::new("fund-931".to_string(), "CPAM 931".to_string())
            .expect("Fund creation failed");

        let cache = FundCache::for_test(vec![fund]);
        let pdf_line = create_pdf_line("CPAM 931");
        let proc = create_procedure(None); // No fund in procedure

        let anomaly = cache.check_fund_anomaly(&pdf_line, &proc);
        assert_eq!(anomaly, None); // No fund in procedure = no anomaly
    }

    #[test]
    fn test_check_fund_anomaly_fund_identifier_match() {
        let fund =
            Fund::new("CPAM n° 931".to_string(), "CPAM".to_string()).expect("Fund creation failed");

        let fund_id = fund.id.clone();
        let cache = FundCache::for_test(vec![fund]);
        let pdf_line = create_pdf_line("CPAM n° 931"); // Matches fund_identifier
        let proc = create_procedure(Some(&fund_id));

        let anomaly = cache.check_fund_anomaly(&pdf_line, &proc);
        assert_eq!(anomaly, None); // fund_identifier match = no anomaly
    }
}
