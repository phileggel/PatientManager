#[cfg(feature = "app")]
mod api;
mod domain;
/// Types the core and the command adapters both use (B47).
mod dto;
mod error;
mod repository;
mod same_fund;
mod service;

#[cfg(feature = "app")]
pub use api::*;
pub use domain::*;
pub use dto::*;
pub use error::*;
pub use repository::*;
pub(crate) use same_fund::{is_same_identifier, same_funds};
pub use service::*;
