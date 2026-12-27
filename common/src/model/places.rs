//! Where goods are bought and delivered, and what they are paid in.

use super::validation::is_valid_name;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What shoppers and carriers price in. Every other rate is relative to it.
pub const EURO: &str = "EUR";
pub const MICROS: i64 = 1_000_000;
const EURO_DECIMALS: i16 = 2;
const MAX_DECIMALS: i16 = 3;
const CURRENCY_LETTERS: usize = 3;
const COUNTRY_LETTERS: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Currency {
    /// ISO 4217, such as `XOF`.
    pub code: String,
    /// Digits after the decimal point.
    pub decimals: i16,
    /// How many millionths of a unit one euro is worth.
    pub per_euro_micros: i64,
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

impl Currency {
    pub fn is_valid(&self) -> bool {
        let is_euro = self.decimals == EURO_DECIMALS && self.per_euro_micros == MICROS;
        is_code(&self.code, CURRENCY_LETTERS) && (0..=MAX_DECIMALS).contains(&self.decimals) && self.per_euro_micros > 0 && (self.code != EURO || is_euro)
    }
}

impl Country {
    pub fn is_valid(&self) -> bool {
        is_code(&self.code, COUNTRY_LETTERS) && is_valid_name(&self.name_fr) && is_valid_name(&self.name_en)
    }
}
