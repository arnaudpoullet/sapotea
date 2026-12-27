use super::offer::Rates;
use serde::{Deserialize, Serialize};

pub const ALL_BPS: i64 = 10_000;
const MIN_CODE_DIGITS: i32 = 4;
const MAX_CODE_DIGITS: i32 = 8;

/// The business rules an admin may tune. Rates are in basis points: 800 is 8%.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Sapotea's share, withheld from what shoppers and carriers receive.
    pub commission_bps: i32,
    /// The share of a shopper's amount paid before they order, when the item's price is not verified.
    pub advance_bps: i32,
    /// How far the price a shopper enters may be from the verified one.
    pub price_tolerance_bps: i32,
    pub request_open_hours: i32,
    /// How many requests a customer may have open at once.
    pub max_open_requests: i32,
    pub offer_valid_hours: i32,
    /// From the customer's payment to the shopper's order.
    pub order_deadline_hours: i32,
    pub delivery_code_digits: i32,
    /// Wrong codes before the code is locked.
    pub delivery_code_attempts: i32,
    /// Failed home deliveries before the shipping goes on hold.
    pub delivery_attempts: i32,
}

impl Settings {
    pub fn rates(&self) -> Rates {
        Rates {
            commission_bps: self.commission_bps,
            advance_bps: self.advance_bps,
        }
    }

    /// What is left after the advance must cover the commission.
    pub fn is_valid(&self) -> bool {
        let share = i64::from(self.commission_bps) + i64::from(self.advance_bps);
        let digits = MIN_CODE_DIGITS..=MAX_CODE_DIGITS;
        self.fields().iter().all(|(_, value)| *value > 0) && share <= ALL_BPS && digits.contains(&self.delivery_code_digits)
    }

    pub fn fields(&self) -> [(&'static str, i32); 10] {
        [
            ("commission_bps", self.commission_bps),
            ("advance_bps", self.advance_bps),
            ("price_tolerance_bps", self.price_tolerance_bps),
            ("request_open_hours", self.request_open_hours),
            ("max_open_requests", self.max_open_requests),
            ("offer_valid_hours", self.offer_valid_hours),
            ("order_deadline_hours", self.order_deadline_hours),
            ("delivery_code_digits", self.delivery_code_digits),
            ("delivery_code_attempts", self.delivery_code_attempts),
            ("delivery_attempts", self.delivery_attempts),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn settings_keep_the_commission_covered() {
        let valid = Settings {
            commission_bps: 800,
            advance_bps: 9200,
            price_tolerance_bps: 200,
            request_open_hours: 168,
            max_open_requests: 5,
            offer_valid_hours: 24,
            order_deadline_hours: 12,
            delivery_code_digits: 4,
            delivery_code_attempts: 3,
            delivery_attempts: 2,
        };
        assert!(valid.is_valid());
        for invalid in [
            Settings { advance_bps: 9201, ..valid.clone() },
            Settings {
                commission_bps: i32::MAX,
                ..valid.clone()
            },
            Settings {
                offer_valid_hours: 0,
                ..valid.clone()
            },
            Settings {
                delivery_code_digits: 3,
                ..valid.clone()
            },
        ] {
            assert!(!invalid.is_valid(), "{invalid:?}");
        }
    }
}
