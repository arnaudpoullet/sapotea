//! Where goods are bought and delivered, and what they are paid in.

use super::money::{has_at_most, is_valid_amount};
use super::validation::is_valid_name;
use rust_decimal::{Decimal, RoundingStrategy, dec};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What shoppers and carriers price in. Every other rate is relative to it.
pub const EURO: &str = "EUR";
const EURO_DECIMALS: i16 = 2;
const MAX_DECIMALS: i16 = 3;
/// As stored in Postgres.
const RATE_DECIMALS: u32 = 6;
/// Keeps every converted amount far from an overflow.
const MAX_RATE: Decimal = dec!(1_000_000);
const CURRENCY_LETTERS: usize = 3;
const COUNTRY_LETTERS: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Currency {
    /// ISO 4217, such as `XOF`.
    pub code: String,
    /// Digits after the decimal point.
    pub decimals: i16,
    /// How many units one euro is worth.
    pub per_euro: Decimal,
    /// Customers don't pay for a heavier parcel when it costs less than this.
    pub min_difference: Decimal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Country {
    /// ISO 3166, such as `SN`.
    pub code: String,
    pub currency: String,
    pub name_fr: String,
    pub name_en: String,
    /// Goods can be bought there.
    pub origin: bool,
    /// Goods can be delivered there.
    pub destination: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct City {
    pub id: Uuid,
    pub country: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewCity {
    pub country: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Places {
    pub currencies: Vec<Currency>,
    pub countries: Vec<Country>,
    pub cities: Vec<City>,
}

fn is_code(code: &str, letters: usize) -> bool {
    code.len() == letters && code.bytes().all(|byte| byte.is_ascii_uppercase())
}

/// Whether it looks like a country's code. Postgres refuses some other texts with an error.
pub fn is_country_code(code: &str) -> bool {
    is_code(code, COUNTRY_LETTERS)
}

impl Currency {
    /// Rounded to the smallest amount that people can pay.
    pub fn from_euros(&self, amount: Decimal) -> Decimal {
        let decimals = u32::from(self.decimals.unsigned_abs());
        (amount * self.per_euro).round_dp_with_strategy(decimals, RoundingStrategy::MidpointAwayFromZero)
    }

    pub fn is_valid(&self) -> bool {
        let is_euro = self.decimals == EURO_DECIMALS && self.per_euro == Decimal::ONE;
        is_code(&self.code, CURRENCY_LETTERS)
            && (0..=MAX_DECIMALS).contains(&self.decimals)
            && self.per_euro > Decimal::ZERO
            && self.per_euro <= MAX_RATE
            && has_at_most(self.per_euro, RATE_DECIMALS)
            && is_valid_amount(self.min_difference, u32::from(self.decimals.unsigned_abs()))
            && (self.code != EURO || is_euro)
    }
}

impl Country {
    pub fn is_valid(&self) -> bool {
        is_country_code(&self.code) && is_valid_name(&self.name_fr) && is_valid_name(&self.name_en)
    }
}
