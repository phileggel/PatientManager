/// Core types for reconciliation
pub(crate) const MAX_GROUP_CANDIDATES: usize = 8;
pub(crate) const MAX_SUBSET_CANDIDATES: usize = 15;

/// Monetary amount with fixed precision to avoid floating point errors
/// Internally stored as thousandths (1/1000) to preserve precision
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct InternalAmount(pub i64);

impl InternalAmount {
    /// Create from f64 euros (used by tests for convenient initialization)
    #[cfg(test)]
    pub fn from_f64(amount: f64) -> Self {
        Self((amount * 1000.0_f64).round() as i64)
    }
}
