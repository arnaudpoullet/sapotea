//! Checks on amounts of money, which are `Decimal`s in units of their currency.

use rust_decimal::{Decimal, dec};

/// Far above any price here, and far below what overflows a calculation.
const MAX_AMOUNT: Decimal = dec!(1_000_000);

/// Postgres rounds extra decimals silently, so they must be refused before storing an amount.
pub fn is_valid_amount(amount: Decimal, decimals: u32) -> bool {
    amount >= Decimal::ZERO && amount <= MAX_AMOUNT && has_at_most(amount, decimals)
}

/// Whether nothing is lost by keeping this many decimals.
pub fn has_at_most(value: Decimal, decimals: u32) -> bool {
    value.normalize().scale() <= decimals
}

/// Reads what someone typed, with a point or a comma.
pub fn parse(input: &str) -> Option<Decimal> {
    input.trim().replace(',', ".").parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_fits_its_currency() {
        for (amount, decimals) in [(dec!(0), 2), (dec!(80), 2), (dec!(80.50), 2), (dec!(80.000), 0), (dec!(1000000), 2)] {
            assert!(is_valid_amount(amount, decimals), "{amount}");
        }
        for (amount, decimals) in [(dec!(-1), 2), (dec!(10.005), 2), (dec!(1000000.01), 2), (dec!(1.5), 0), (Decimal::MAX, 2)] {
            assert!(!is_valid_amount(amount, decimals), "{amount}");
        }
        assert_eq!(parse(" 80,50 "), Some(dec!(80.50)));
        assert_eq!(parse("80 euros"), None);
    }
}
