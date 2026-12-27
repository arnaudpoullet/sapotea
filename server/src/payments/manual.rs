//! Transfers to our own numbers. The customer says they paid, and an admin looks for the money.

use common::model::payment::{Checkout, TransferAccount};
use common::model::phone::Phone;
use std::env;

/// The variables, and the brands as customers know them.
const ACCOUNTS: [(&str, &str); 2] = [("PAYMENT_ORANGE_MONEY_NUMBER", "Orange Money"), ("PAYMENT_WAVE_NUMBER", "Wave")];

pub struct Manual {
    accounts: Vec<TransferAccount>,
}

impl Manual {
    pub fn new(accounts: Vec<TransferAccount>) -> Self {
        Self { accounts }
    }

    pub fn from_env() -> Option<Self> {
        let mut accounts = Vec::new();
        for (variable, name) in ACCOUNTS {
            let Some(value) = env::var(variable).ok().filter(|value| !value.is_empty()) else { continue };
            match Phone::parse(&value) {
                Some(number) => accounts.push(TransferAccount { name: name.into(), number }),
                None => tracing::error!(action = "payments.configure", variable, "not a phone number with its country code"),
            }
        }
        if accounts.is_empty() {
            tracing::error!(action = "payments.configure", "no number to pay to: customers cannot pay");
            return None;
        }
        Some(Self::new(accounts))
    }

    pub fn checkout(&self) -> Checkout {
        Checkout::Transfer(self.accounts.clone())
    }
}
