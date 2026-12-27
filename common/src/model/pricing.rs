//! What a carrier charges for a parcel. Euros are `Decimal`s, weights are grams, lengths are millimetres.

use super::enums::{DeliveryMode, RateMethod, SurchargeKind, TransportMode};
use super::money::is_valid_amount;
use super::places::{EURO, is_country_code};
use super::validation::is_valid_name;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy, dec};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const EURO_DECIMALS: u32 = 2;
const GRAMS_PER_KG: Decimal = dec!(1000);
const MM3_PER_M3: Decimal = dec!(1_000_000_000);
const MAX_PERCENT: Decimal = dec!(100);
const MAX_SIDE_MM: i32 = 10_000;
const MAX_WEIGHT_G: i32 = 1_000_000;
/// Cubic centimetres per kilogram. 5000 and 6000 are usual.
const DIVISORS: std::ops::RangeInclusive<i32> = 1_000..=10_000;
const MAX_LEAD_DAYS: i32 = 365;
/// The end of the year 9999.
const LAST_SECOND: i64 = 253_402_300_799;
const MAX_LINES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoodsType {
    pub id: Uuid,
    pub name_fr: String,
    pub name_en: String,
    /// Whether shoppers may still choose it.
    pub active: bool,
}

/// What a shopper picks instead of measuring a parcel that does not exist yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageSize {
    pub id: Uuid,
    pub name_fr: String,
    pub name_en: String,
    pub length_mm: i32,
    pub width_mm: i32,
    pub height_mm: i32,
    pub max_weight_g: i32,
    /// Whether shoppers may still choose it.
    pub active: bool,
}

/// Shared by every carrier, so that one offer can be priced for each of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalogue {
    pub goods_types: Vec<GoodsType>,
    pub package_sizes: Vec<PackageSize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parcel {
    pub goods_type_id: Uuid,
    pub weight_g: i32,
    pub length_mm: i32,
    pub width_mm: i32,
    pub height_mm: i32,
}

/// One line of a rate card. The first that fits a parcel gives its price.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateRule {
    /// Any type if empty.
    pub goods_type_id: Option<Uuid>,
    pub max_weight_g: Option<i32>,
    /// Limits the longest side.
    pub max_side_mm: Option<i32>,
    pub method: RateMethod,
    /// For the parcel, a kilogram or a cubic metre, depending on the method.
    pub price: Decimal,
    /// Cubic centimetres per kilogram, for the volumetric methods.
    pub divisor: Option<i32>,
    pub minimum: Decimal,
    /// Weights are charged in steps of this many grams.
    pub round_up_to_g: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Surcharge {
    pub name: String,
    pub kind: SurchargeKind,
    pub amount: Decimal,
    /// Any mode if empty.
    pub delivery_mode: Option<DeliveryMode>,
    /// Any city if empty.
    pub city_id: Option<Uuid>,
}

/// What a carrier charges between two countries, by air or by sea.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateCardDetails {
    pub origin: String,
    pub destination: String,
    pub mode: TransportMode,
    pub currency: String,
    /// Unix time in seconds.
    pub valid_from: i64,
    /// Unix time in seconds. Without one, the card is valid until another replaces it.
    pub valid_until: Option<i64>,
    /// From the carrier's reception in the origin country to the arrival in the other.
    pub lead_days_min: i32,
    pub lead_days_max: i32,
    /// By priority.
    pub rules: Vec<RateRule>,
    pub surcharges: Vec<Surcharge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateCard {
    pub id: Uuid,
    pub organisation_id: Uuid,
    /// Sent back with a change, which fails if someone else made one since.
    pub version: i32,
    pub details: RateCardDetails,
}

/// Whether a card gives the prices of new offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardState {
    Current,
    Upcoming,
    /// Ended, or replaced by a newer one.
    Past,
}

impl RateCard {
    /// Among all the carrier's cards, in the order that the server lists them: newest first within a route.
    pub fn state(&self, cards: &[Self], now: i64) -> CardState {
        let route = |card: &Self| (card.details.origin.clone(), card.details.destination.clone(), card.details.mode);
        let is_valid = |card: &&Self| card.details.valid_from <= now && card.details.valid_until.is_none_or(|until| until > now);
        let current = cards.iter().filter(|card| route(card) == route(self)).find(is_valid);
        match current {
            Some(current) if current.id == self.id => CardState::Current,
            _ if self.details.valid_from > now => CardState::Upcoming,
            _ => CardState::Past,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateRateCard {
    pub version: i32,
    pub details: RateCardDetails,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    /// Its position in the card.
    pub rule: usize,
    /// For the methods that charge a weight.
    pub chargeable_g: Option<i32>,
    pub base: Decimal,
    pub surcharge: Decimal,
}

impl GoodsType {
    pub fn is_valid(&self) -> bool {
        is_valid_name(&self.name_fr) && is_valid_name(&self.name_en)
    }
}

impl PackageSize {
    pub fn is_valid(&self) -> bool {
        let sides = [self.length_mm, self.width_mm, self.height_mm];
        is_valid_name(&self.name_fr) && is_valid_name(&self.name_en) && sides.iter().all(|side| (1..=MAX_SIDE_MM).contains(side)) && (1..=MAX_WEIGHT_G).contains(&self.max_weight_g)
    }

    pub fn parcel(&self, goods_type_id: Uuid, weight_g: i32) -> Parcel {
        Parcel {
            goods_type_id,
            weight_g,
            length_mm: self.length_mm,
            width_mm: self.width_mm,
            height_mm: self.height_mm,
        }
    }
}

impl Parcel {
    fn volume_mm3(&self) -> Decimal {
        Decimal::from(self.length_mm) * Decimal::from(self.width_mm) * Decimal::from(self.height_mm)
    }

    fn longest_side_mm(&self) -> i32 {
        self.length_mm.max(self.width_mm).max(self.height_mm)
    }
}

/// Up to the cent, so that a carrier never gets less than its price.
fn round_up(amount: Decimal) -> Decimal {
    amount.round_dp_with_strategy(EURO_DECIMALS, RoundingStrategy::ToPositiveInfinity)
}

fn for_weight(price_per_kg: Decimal, grams: i32) -> Decimal {
    round_up(price_per_kg * Decimal::from(grams) / GRAMS_PER_KG)
}

impl RateRule {
    fn is_valid(&self) -> bool {
        let is_volumetric = matches!(self.method, RateMethod::VolumetricWeight | RateMethod::GreaterWeight);
        is_valid_amount(self.price, EURO_DECIMALS)
            && self.price > Decimal::ZERO
            && is_valid_amount(self.minimum, EURO_DECIMALS)
            && self.max_weight_g.is_none_or(|limit| (1..=MAX_WEIGHT_G).contains(&limit))
            && self.max_side_mm.is_none_or(|limit| (1..=MAX_SIDE_MM).contains(&limit))
            && self.divisor.is_some() == is_volumetric
            && self.divisor.is_none_or(|divisor| DIVISORS.contains(&divisor))
            && (1..=MAX_WEIGHT_G).contains(&self.round_up_to_g)
    }

    fn fits(&self, parcel: &Parcel) -> bool {
        self.goods_type_id.is_none_or(|id| id == parcel.goods_type_id)
            && self.max_weight_g.is_none_or(|limit| parcel.weight_g <= limit)
            && self.max_side_mm.is_none_or(|limit| parcel.longest_side_mm() <= limit)
    }

    /// The weight to charge for, and the price before surcharges.
    fn price(&self, parcel: &Parcel) -> Option<(Option<i32>, Decimal)> {
        // Cubic centimetres per kilogram are also cubic millimetres per gram.
        let volumetric = || Some((parcel.volume_mm3() / Decimal::from(self.divisor?)).ceil());
        let real = Decimal::from(parcel.weight_g);
        let grams = match self.method {
            RateMethod::Flat | RateMethod::Volume => None,
            RateMethod::Weight => Some(real),
            RateMethod::VolumetricWeight => Some(volumetric()?),
            RateMethod::GreaterWeight => Some(volumetric()?.max(real)),
        };
        let step = Decimal::from(self.round_up_to_g);
        let chargeable = match grams {
            Some(grams) => Some(((grams / step).ceil() * step).to_i32()?),
            None => None,
        };
        let price = match chargeable {
            Some(grams) => for_weight(self.price, grams),
            None if self.method == RateMethod::Volume => round_up(self.price * parcel.volume_mm3() / MM3_PER_M3),
            None => self.price,
        };
        Some((chargeable, price.max(self.minimum)))
    }
}

impl Surcharge {
    fn is_valid(&self) -> bool {
        is_valid_name(&self.name) && is_valid_amount(self.amount, EURO_DECIMALS) && (self.kind != SurchargeKind::Percent || self.amount <= MAX_PERCENT)
    }

    fn applies(&self, delivery: DeliveryMode, city_id: Uuid) -> bool {
        self.delivery_mode.is_none_or(|mode| mode == delivery) && self.city_id.is_none_or(|city| city == city_id)
    }

    fn amount(&self, base: Decimal, grams: i32) -> Decimal {
        match self.kind {
            SurchargeKind::Fixed => self.amount,
            SurchargeKind::Percent => round_up(base * self.amount / MAX_PERCENT),
            SurchargeKind::PerKg => for_weight(self.amount, grams),
        }
    }
}

impl RateCardDetails {
    pub fn is_valid(&self) -> bool {
        self.currency == EURO
            && is_country_code(&self.origin)
            && is_country_code(&self.destination)
            && (0..=LAST_SECOND).contains(&self.valid_from)
            && self.valid_until.is_none_or(|until| until > self.valid_from && until <= LAST_SECOND)
            && 0 <= self.lead_days_min
            && self.lead_days_min <= self.lead_days_max
            && self.lead_days_max <= MAX_LEAD_DAYS
            && (1..=MAX_LINES).contains(&self.rules.len())
            && self.surcharges.len() <= MAX_LINES
            && self.rules.iter().all(RateRule::is_valid)
            && self.surcharges.iter().all(Surcharge::is_valid)
    }

    /// `None` if no rule fits the parcel: the carrier then cannot be offered for it.
    pub fn quote(&self, parcel: &Parcel, delivery: DeliveryMode, city_id: Uuid) -> Option<Quote> {
        let (rule, fitting) = self.rules.iter().enumerate().find(|(_, rule)| rule.fits(parcel))?;
        let (chargeable_g, base) = fitting.price(parcel)?;
        let applying = self.surcharges.iter().filter(|surcharge| surcharge.applies(delivery, city_id));
        let surcharge = applying.map(|surcharge| surcharge.amount(base, chargeable_g.unwrap_or(parcel.weight_g))).sum();
        Some(Quote { rule, chargeable_g, base, surcharge })
    }
}

impl Quote {
    pub fn total(&self) -> Decimal {
        self.base + self.surcharge
    }
}

#[cfg(test)]
mod tests {
    use super::CardState::*;
    use super::*;

    const SHOES: Uuid = Uuid::from_u128(1);
    const DAKAR: Uuid = Uuid::from_u128(2);

    fn rule(method: RateMethod, price: Decimal) -> RateRule {
        RateRule {
            goods_type_id: None,
            max_weight_g: None,
            max_side_mm: None,
            method,
            price,
            divisor: matches!(method, RateMethod::VolumetricWeight | RateMethod::GreaterWeight).then_some(5000),
            minimum: Decimal::ZERO,
            round_up_to_g: 1,
        }
    }

    fn card(rules: Vec<RateRule>) -> RateCardDetails {
        RateCardDetails {
            origin: "FR".into(),
            destination: "SN".into(),
            mode: TransportMode::Air,
            currency: "EUR".into(),
            valid_from: 0,
            valid_until: None,
            lead_days_min: 2,
            lead_days_max: 4,
            rules,
            surcharges: Vec::new(),
        }
    }

    fn surcharge(kind: SurchargeKind, amount: Decimal, delivery_mode: Option<DeliveryMode>, city_id: Option<Uuid>) -> Surcharge {
        Surcharge {
            name: "Extra".into(),
            kind,
            amount,
            delivery_mode,
            city_id,
        }
    }

    #[test]
    fn a_rate_card_prices_a_parcel() {
        use RateMethod::*;
        let shoebox = Parcel {
            goods_type_id: SHOES,
            weight_g: 1500,
            length_mm: 350,
            width_mm: 250,
            height_mm: 150,
        };
        let total = |rules: Vec<RateRule>| card(rules).quote(&shoebox, DeliveryMode::Home, DAKAR).map(|quote| (quote.rule, quote.chargeable_g, quote.total()));
        let by_kg = rule(Weight, dec!(10));
        for (rules, expected) in [
            (vec![by_kg.clone()], (0, Some(1500), dec!(15))),
            (vec![RateRule { round_up_to_g: 1000, ..by_kg.clone() }], (0, Some(2000), dec!(20))),
            (
                vec![RateRule {
                    minimum: dec!(10),
                    ..rule(Volume, dec!(350))
                }],
                (0, None, dec!(10)),
            ),
            (vec![rule(Volume, dec!(350))], (0, None, dec!(4.60))),
            (vec![rule(VolumetricWeight, dec!(10))], (0, Some(2625), dec!(26.25))),
            (vec![rule(GreaterWeight, dec!(10))], (0, Some(2625), dec!(26.25))),
            (
                vec![
                    RateRule {
                        max_weight_g: Some(1000),
                        ..rule(Flat, dec!(60))
                    },
                    by_kg.clone(),
                ],
                (1, Some(1500), dec!(15)),
            ),
            (
                vec![
                    RateRule {
                        max_side_mm: Some(350),
                        ..rule(Flat, dec!(60))
                    },
                    by_kg.clone(),
                ],
                (0, None, dec!(60)),
            ),
        ] {
            assert_eq!(total(rules.clone()), Some(expected), "{rules:?}");
        }
        assert_eq!(
            total(vec![RateRule {
                goods_type_id: Some(DAKAR),
                ..by_kg.clone()
            }]),
            None
        );

        let mut extra = card(vec![by_kg]);
        extra.surcharges = vec![
            surcharge(SurchargeKind::Fixed, dec!(5), Some(DeliveryMode::Home), None),
            surcharge(SurchargeKind::Percent, dec!(10), None, None),
            surcharge(SurchargeKind::PerKg, dec!(1), None, Some(SHOES)),
        ];
        let surcharged = |mode, city| extra.quote(&shoebox, mode, city).unwrap().surcharge;
        assert_eq!(surcharged(DeliveryMode::Home, DAKAR), dec!(6.50));
        assert_eq!(surcharged(DeliveryMode::PickupPoint, DAKAR), dec!(1.50));
        assert_eq!(surcharged(DeliveryMode::PickupPoint, SHOES), dec!(3));
        assert!(extra.is_valid());
    }

    #[test]
    fn one_card_applies_to_each_route() {
        let card = |id: u128, mode, valid_from, valid_until| RateCard {
            id: Uuid::from_u128(id),
            organisation_id: Uuid::nil(),
            version: 1,
            details: RateCardDetails {
                mode,
                valid_from,
                valid_until,
                ..card(Vec::new())
            },
        };
        let (air, sea) = (TransportMode::Air, TransportMode::Sea);
        let cards = [
            card(1, air, 200, None),
            card(2, air, 90, Some(100)),
            card(3, air, 50, None),
            card(4, air, 10, None),
            card(5, sea, 10, None),
        ];
        let states = |now| cards.iter().map(|card| card.state(&cards, now)).collect::<Vec<_>>();
        assert_eq!(states(95), [Upcoming, Current, Past, Past, Current]);
        assert_eq!(states(100), [Upcoming, Past, Current, Past, Current]);
        assert_eq!(states(200), [Current, Past, Past, Past, Current]);
    }
}
