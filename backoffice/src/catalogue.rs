//! Choices that shoppers and carriers make to describe a parcel.

use crate::i18n::{Locale, td_string};
use common::model::money::parse;
use common::model::pricing::{Catalogue, GoodsType, PackageSize};
use leptos::prelude::*;
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use uuid::Uuid;

const GRAMS_PER_KG: i32 = 1000;

/// Whole grams, from kilograms that someone typed.
pub fn grams(input: &str) -> Option<i32> {
    let grams = parse(input)?.checked_mul(Decimal::from(GRAMS_PER_KG))?;
    if grams.is_integer() { grams.to_i32() } else { None }
}

pub fn kilograms(grams: i32) -> String {
    (Decimal::from(grams) / Decimal::from(GRAMS_PER_KG)).normalize().to_string()
}

pub fn goods_name(locale: Locale, goods: &GoodsType) -> String {
    if locale == Locale::fr { goods.name_fr.clone() } else { goods.name_en.clone() }
}

pub fn size_name(locale: Locale, size: &PackageSize) -> String {
    let name = if locale == Locale::fr { &size.name_fr } else { &size.name_en };
    let cm = |mm: i32| Decimal::from(mm) / Decimal::TEN;
    let up_to = td_string!(locale, shopper.up_to);
    format!(
        "{name} - {} × {} × {} cm, {up_to} {} kg",
        cm(size.length_mm),
        cm(size.width_mm),
        cm(size.height_mm),
        kilograms(size.max_weight_g)
    )
}

/// What can still be chosen, and what was chosen before.
pub fn goods_options(locale: Locale, catalogue: &Catalogue, chosen: Option<Uuid>) -> impl IntoView + use<> {
    let goods = catalogue.goods_types.iter().filter(|goods| goods.active || chosen == Some(goods.id));
    goods
        .map(|goods| view! { <option value=goods.id.to_string() selected=chosen == Some(goods.id)>{goods_name(locale, goods)}</option> })
        .collect_view()
}

pub fn size_options(locale: Locale, catalogue: &Catalogue, chosen: Option<Uuid>) -> impl IntoView + use<> {
    let sizes = catalogue.package_sizes.iter().filter(|size| size.active || chosen == Some(size.id));
    sizes
        .map(|size| view! { <option value=size.id.to_string() selected=chosen == Some(size.id)>{size_name(locale, size)}</option> })
        .collect_view()
}
