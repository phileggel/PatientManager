//! How a procedure is to be paid, and the payment it is read with.

use std::str::FromStr;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{PaymentMethod, Procedure, ProcedureStatus};

/// How a procedure is to be paid, as the user chose it. A procedure with no fund may still
/// be to be paid by one (PRO-221).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExpectedPaymentMethod {
    #[default]
    Fund,
    Check,
    BankCard,
    Cash,
}

impl ExpectedPaymentMethod {
    /// Every method, so that a query's list is drawn from the rule below (B45).
    pub(crate) const ALL: [ExpectedPaymentMethod; 4] = [
        ExpectedPaymentMethod::Fund,
        ExpectedPaymentMethod::Check,
        ExpectedPaymentMethod::BankCard,
        ExpectedPaymentMethod::Cash,
    ];

    /// The methods by which a fund is to pay.
    pub(crate) fn by_a_fund() -> impl Iterator<Item = ExpectedPaymentMethod> {
        Self::ALL.into_iter().filter(|method| method.is_fund())
    }

    /// Whether a fund is to pay, and no check, card or cash of the patient's.
    pub(crate) fn is_fund(self) -> bool {
        matches!(self, ExpectedPaymentMethod::Fund)
    }

    /// SQLite-stored representation.
    pub fn as_db_str(self) -> &'static str {
        match self {
            ExpectedPaymentMethod::Fund => "FUND",
            ExpectedPaymentMethod::Check => "CHECK",
            ExpectedPaymentMethod::BankCard => "BANK_CARD",
            ExpectedPaymentMethod::Cash => "CASH",
        }
    }
}

impl FromStr for ExpectedPaymentMethod {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s {
            "FUND" => Ok(ExpectedPaymentMethod::Fund),
            "CHECK" => Ok(ExpectedPaymentMethod::Check),
            "BANK_CARD" => Ok(ExpectedPaymentMethod::BankCard),
            "CASH" => Ok(ExpectedPaymentMethod::Cash),
            _ => Err(s.to_string()),
        }
    }
}

/// The method a procedure is read with, expected or recorded. `BankTransfer` is a wire of
/// no fund: a fund's reads `Fund`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReadPaymentMethod {
    Fund,
    Check,
    BankCard,
    Cash,
    BankTransfer,
}

/// PRO-334 — the one payment a procedure is read with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ReadPayment {
    pub method: ReadPaymentMethod,
    /// The day it was paid; `None` while the payment is expected.
    #[specta(type = Option<String>)]
    pub date: Option<NaiveDate>,
}

impl Procedure {
    /// BSM-074 — waits for a check, a card payment or cash, whatever its date.
    pub(crate) fn awaits_direct_payment(&self) -> bool {
        self.payment_status == ProcedureStatus::Created
            && !self.expected_payment_method.is_fund()
            && self.awaited_amount() > 0
            && self.written_off_on().is_none()
    }

    /// PRO-221 — to be paid by `method`, in place of a fund.
    pub fn expecting(mut self, method: ExpectedPaymentMethod) -> Self {
        self.expected_payment_method = method;
        self
    }

    pub fn expected_payment_method(&self) -> ExpectedPaymentMethod {
        self.expected_payment_method
    }

    /// FPM-100 — whether a manual fund payment may take it: nothing has paid it, and a fund is
    /// to.
    pub(crate) fn may_join_fund_payment(&self) -> bool {
        self.payment_status == ProcedureStatus::Created && self.expected_payment_method.is_fund()
    }

    /// PRO-253, PRO-335 — whether the user may say again how it is to be paid: nothing is
    /// recorded for it, or an import says it paid and it still awaits an amount.
    pub fn can_change_expected_payment_method(&self) -> bool {
        let status = self.payment_status;
        !status.is_blocking() && (!status.is_paid_in_full() || self.awaited_amount() > 0)
    }

    /// PRO-334 — its recorded payment once an amount and a method are, else the expected
    /// one. Derived, never stored.
    pub(crate) fn read_payment(&self) -> ReadPayment {
        let recorded = match self.payment_method {
            _ if self.amount_paid() == 0 => None,
            PaymentMethod::None => None,
            PaymentMethod::Cash => Some(ReadPaymentMethod::Cash),
            PaymentMethod::Check => Some(ReadPaymentMethod::Check),
            PaymentMethod::BankCard => Some(ReadPaymentMethod::BankCard),
            PaymentMethod::BankTransfer if self.fund_id.is_some() => Some(ReadPaymentMethod::Fund),
            PaymentMethod::BankTransfer => Some(ReadPaymentMethod::BankTransfer),
        };
        match recorded {
            Some(method) => ReadPayment {
                method,
                date: self.confirmed_payment_date,
            },
            None => ReadPayment {
                method: match self.expected_payment_method {
                    ExpectedPaymentMethod::Fund => ReadPaymentMethod::Fund,
                    ExpectedPaymentMethod::Check => ReadPaymentMethod::Check,
                    ExpectedPaymentMethod::BankCard => ReadPaymentMethod::BankCard,
                    ExpectedPaymentMethod::Cash => ReadPaymentMethod::Cash,
                },
                date: None,
            },
        }
    }
}

#[cfg(test)]
#[path = "expected_payment_tests.rs"]
mod tests;
