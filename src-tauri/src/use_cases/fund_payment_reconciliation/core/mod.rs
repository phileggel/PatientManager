/// Core reconciliation algorithm (pure matching logic)
pub(super) mod processor;
pub(super) mod types;

pub(super) use processor::ReconciliationProcessor;
pub(super) use types::{InternalAmount, MAX_GROUP_CANDIDATES};
