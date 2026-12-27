//! What shoppers propose, and what each side gets.

use super::enums::{OfferStatus, TransportMode};
use super::money::is_valid_amount;
use super::pricing::PackageSize;
use super::settings::{ALL_BPS, Settings};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const EURO_DECIMALS: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewOffer {
    /// What the shopper asks for everything, in euros.
    pub price: Decimal,
    /// What the shop asks for one item, in euros.
    pub item_price: Decimal,
    pub goods_type_id: Uuid,
    pub package_size_id: Uuid,
    /// Of the whole parcel.
    pub weight_g: i32,
}

impl NewOffer {
    pub fn is_valid(&self, size: &PackageSize) -> bool {
        let is_price = |price| is_valid_amount(price, EURO_DECIMALS) && price > Decimal::ZERO;
        is_price(self.price) && is_price(self.item_price) && size.id == self.package_size_id && (1..=size.max_weight_g).contains(&self.weight_g)
    }

    /// Whether the shopper asks for at least what the items cost.
    pub fn covers(&self, quantity: i32) -> bool {
        self.item_price * Decimal::from(quantity) <= self.price
    }
}

/// How the shopper's price is shared out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payout {
    /// Before they order.
    pub advance: Decimal,
    /// Once the carrier has checked the goods.
    pub balance: Decimal,
    /// Sapotea's share.
    pub commission: Decimal,
}

/// With the verified price of all the items, the advance covers them. Otherwise it is a share of
/// the price. Either way, what is left covers the commission.
pub fn payout(price: Decimal, item_total: Option<Decimal>, settings: &Settings) -> Payout {
    let share = |bps: i32| (price * Decimal::from(bps) / Decimal::from(ALL_BPS)).round_dp_with_strategy(EURO_DECIMALS, RoundingStrategy::MidpointAwayFromZero);
    let commission = share(settings.commission_bps);
    let most = price - commission;
    let advance = item_total.unwrap_or_else(|| share(settings.advance_bps)).min(most);
    Payout {
        advance,
        balance: most - advance,
        commission,
    }
}

/// A price for one carrier and transport mode, which the customer may choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferOption {
    pub id: Uuid,
    pub carrier: String,
    /// Shown first.
    pub preferred: bool,
    pub mode: TransportMode,
    pub total_euros: Decimal,
    /// In the customer's currency.
    pub total: Decimal,
    pub currency: String,
    /// From the carrier's reception of the parcel to the customer.
    pub lead_days_min: i32,
    pub lead_days_max: i32,
}

/// An offer as the customer sees it: neither the item's price, nor who gets what.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceivedOffer {
    pub id: Uuid,
    /// The organisation's public name.
    pub shopper: String,
    /// Unix time in seconds.
    pub expires_at: i64,
    pub options: Vec<OfferOption>,
    /// Once the customer has accepted this offer.
    pub accepted_option_id: Option<Uuid>,
}

/// An offer as its shopper sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnOffer {
    pub id: Uuid,
    pub request_id: Uuid,
    pub product: String,
    pub store: String,
    pub quantity: i32,
    pub price: Decimal,
    pub item_price: Decimal,
    pub status: OfferStatus,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptOffer {
    pub option_id: Uuid,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::places::Currency;
    use rust_decimal::dec;

    #[test]
    fn payouts_match_the_worked_example() {
        let settings = Settings {
            commission_bps: 800,
            advance_bps: 8000,
            price_tolerance_bps: 200,
            request_open_hours: 168,
            max_open_requests: 5,
            offer_valid_hours: 24,
            order_deadline_hours: 12,
            delivery_code_digits: 4,
            delivery_code_attempts: 3,
            delivery_attempts: 2,
        };
        for (price, item_total, advance, balance, commission) in [
            (dec!(80), Some(dec!(70)), dec!(70), dec!(3.60), dec!(6.40)),
            (dec!(80), None, dec!(64), dec!(9.60), dec!(6.40)),
            // Never more than what is left after the commission.
            (dec!(80), Some(dec!(90)), dec!(73.60), dec!(0), dec!(6.40)),
            (dec!(0.99), None, dec!(0.79), dec!(0.12), dec!(0.08)),
        ] {
            assert_eq!(payout(price, item_total, &settings), Payout { advance, balance, commission }, "{price} {item_total:?}");
        }
        let franc = Currency {
            code: "XOF".into(),
            decimals: 0,
            per_euro: dec!(655.957),
        };
        assert_eq!(franc.from_euros(dec!(100)), dec!(65596));
    }
}
