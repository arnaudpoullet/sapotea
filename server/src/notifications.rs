//! What happens to someone's requests and offers. Each is stored as an email with the WhatsApp
//! message that may replace it. The outbox picks one when it sends.

use crate::error::ApiError;
use crate::fail;
use crate::outbox;
use crate::services::Services;
use common::dal::outbox::NewEmail;
use common::dal::{shoppers, users};
use common::model::enums::{AttemptReason, Locale, ProblemKind};
use common::routes::{BACKOFFICE_MOUNT, page_orders, page_request, page_shopping};
use rust_i18n::t;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum Notification {
    // To a customer.
    OfferReceived {
        request_id: Uuid,
        product: String,
    },
    /// The offer is accepted.
    PaymentReceived {
        request_id: Uuid,
        product: String,
    },
    /// An admin found no money.
    PaymentMissing {
        request_id: Uuid,
        product: String,
    },
    /// It came too late, was not the right amount, or has nothing left to pay.
    PaymentRefunded {
        request_id: Uuid,
        product: String,
    },
    /// The shopper left while an admin was looking for the payment.
    OfferLost {
        request_id: Uuid,
        product: String,
    },
    /// The shopper bought the goods.
    OrderPlaced {
        request_id: Uuid,
        product: String,
    },
    /// The shopper did not buy the goods.
    RequestRefunded {
        request_id: Uuid,
        product: String,
    },
    RefundSent {
        request_id: Uuid,
        product: String,
    },
    RequestExpired {
        request_id: Uuid,
        product: String,
    },
    /// The carrier checked the goods.
    ParcelReceived {
        request_id: Uuid,
        product: String,
    },
    /// The same, but it is heavier than announced.
    DifferenceDue {
        request_id: Uuid,
        product: String,
        /// With its currency.
        amount: String,
    },
    DifferencePaid {
        request_id: Uuid,
        product: String,
    },
    /// It left the carrier's country.
    ParcelShipped {
        request_id: Uuid,
        product: String,
    },
    ParcelArrived {
        request_id: Uuid,
        product: String,
    },
    OutForDelivery {
        request_id: Uuid,
        product: String,
        code: String,
    },
    ReadyForPickup {
        request_id: Uuid,
        product: String,
        code: String,
        /// The pickup point.
        place: String,
    },
    DeliveryFailed {
        request_id: Uuid,
        product: String,
        reason: AttemptReason,
    },
    ParcelDelivered {
        request_id: Uuid,
        product: String,
    },
    /// The carrier lost or damaged it.
    LossRefunded {
        request_id: Uuid,
        product: String,
    },
    // To every member of a shopper organisation.
    /// The customer has paid.
    OfferAccepted {
        shopper_id: Uuid,
        product: String,
        /// To confirm and to buy.
        hours: i32,
    },
    /// The goods must not be bought any more.
    OrderLost {
        shopper_id: Uuid,
        product: String,
    },
    AdvanceSent {
        shopper_id: Uuid,
        product: String,
    },
    ParcelProblem {
        shopper_id: Uuid,
        product: String,
        kind: ProblemKind,
        /// In the carrier's words.
        note: String,
    },
    /// The carrier checked the goods.
    BalanceDue {
        shopper_id: Uuid,
        product: String,
    },
    BalanceSent {
        shopper_id: Uuid,
        product: String,
    },
    ShopperApproved {
        organisation_id: Uuid,
    },
    ShopperRejected,
    ShopperSuspended,
}

/// Meta refuses line breaks and repeated spaces.
fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Notification {
    /// Also the name of the template that Meta approved, and of the translations.
    fn name(&self) -> &'static str {
        match self {
            Self::OfferReceived { .. } => "offer_received",
            Self::PaymentReceived { .. } => "payment_received",
            Self::PaymentMissing { .. } => "payment_missing",
            Self::PaymentRefunded { .. } => "payment_refunded",
            Self::OfferLost { .. } => "offer_lost",
            Self::OrderPlaced { .. } => "order_placed",
            Self::RequestRefunded { .. } => "request_refunded",
            Self::RefundSent { .. } => "refund_sent",
            Self::RequestExpired { .. } => "request_expired",
            Self::ParcelReceived { .. } => "parcel_received",
            Self::DifferenceDue { .. } => "difference_due",
            Self::DifferencePaid { .. } => "difference_paid",
            Self::ParcelShipped { .. } => "parcel_shipped",
            Self::ParcelArrived { .. } => "parcel_arrived",
            Self::OutForDelivery { .. } => "out_for_delivery",
            Self::ReadyForPickup { .. } => "ready_for_pickup",
            Self::DeliveryFailed { .. } => "delivery_failed",
            Self::ParcelDelivered { .. } => "parcel_delivered",
            Self::LossRefunded { .. } => "loss_refunded",
            Self::OfferAccepted { .. } => "offer_accepted",
            Self::OrderLost { .. } => "order_lost",
            Self::AdvanceSent { .. } => "advance_sent",
            Self::ParcelProblem { .. } => "parcel_problem",
            Self::BalanceDue { .. } => "balance_due",
            Self::BalanceSent { .. } => "balance_sent",
            Self::ShopperApproved { .. } => "shopper_approved",
            Self::ShopperRejected => "shopper_rejected",
            Self::ShopperSuspended => "shopper_suspended",
        }
    }

    fn product(&self) -> Option<&str> {
        match self {
            Self::OfferReceived { product, .. }
            | Self::PaymentReceived { product, .. }
            | Self::PaymentMissing { product, .. }
            | Self::PaymentRefunded { product, .. }
            | Self::OfferLost { product, .. }
            | Self::OrderPlaced { product, .. }
            | Self::RequestRefunded { product, .. }
            | Self::RefundSent { product, .. }
            | Self::RequestExpired { product, .. }
            | Self::ParcelReceived { product, .. }
            | Self::DifferenceDue { product, .. }
            | Self::DifferencePaid { product, .. }
            | Self::ParcelShipped { product, .. }
            | Self::ParcelArrived { product, .. }
            | Self::OutForDelivery { product, .. }
            | Self::ReadyForPickup { product, .. }
            | Self::DeliveryFailed { product, .. }
            | Self::ParcelDelivered { product, .. }
            | Self::LossRefunded { product, .. }
            | Self::OfferAccepted { product, .. }
            | Self::OrderLost { product, .. }
            | Self::AdvanceSent { product, .. }
            | Self::ParcelProblem { product, .. }
            | Self::BalanceDue { product, .. }
            | Self::BalanceSent { product, .. } => Some(product),
            Self::ShopperApproved { .. } | Self::ShopperRejected | Self::ShopperSuspended => None,
        }
    }

    /// What the text needs besides the product, with its name in the translations.
    fn detail(&self, locale: Locale) -> Vec<(&'static str, String)> {
        match self {
            Self::OfferAccepted { hours, .. } => vec![("hours", hours.to_string())],
            Self::DifferenceDue { amount, .. } => vec![("amount", amount.clone())],
            Self::ParcelProblem { kind, note, .. } => {
                let key = format!("problems.{}", kind.as_ref());
                let kind = t!(&key, locale = locale.as_ref());
                vec![("problem", kind.into()), ("note", on_one_line(note))]
            }
            Self::OutForDelivery { code, .. } => vec![("code", code.clone())],
            Self::ReadyForPickup { code, place, .. } => vec![("place", on_one_line(place)), ("code", code.clone())],
            Self::DeliveryFailed { reason, .. } => {
                let key = format!("attempts.{}", reason.as_ref());
                vec![("reason", t!(&key, locale = locale.as_ref()).into())]
            }
            _ => Vec::new(),
        }
    }

    /// What Meta puts in the template.
    fn parameters(&self, locale: Locale) -> Vec<String> {
        let details = self.detail(locale).into_iter().map(|(_, value)| value);
        self.product().map(on_one_line).into_iter().chain(details).collect()
    }

    fn path(&self, locale: Locale) -> String {
        match self {
            Self::OfferReceived { request_id, .. }
            | Self::PaymentReceived { request_id, .. }
            | Self::PaymentMissing { request_id, .. }
            | Self::PaymentRefunded { request_id, .. }
            | Self::OfferLost { request_id, .. }
            | Self::OrderPlaced { request_id, .. }
            | Self::RequestRefunded { request_id, .. }
            | Self::RefundSent { request_id, .. }
            | Self::RequestExpired { request_id, .. }
            | Self::ParcelReceived { request_id, .. }
            | Self::DifferenceDue { request_id, .. }
            | Self::DifferencePaid { request_id, .. }
            | Self::ParcelShipped { request_id, .. }
            | Self::ParcelArrived { request_id, .. }
            | Self::OutForDelivery { request_id, .. }
            | Self::ReadyForPickup { request_id, .. }
            | Self::DeliveryFailed { request_id, .. }
            | Self::ParcelDelivered { request_id, .. }
            | Self::LossRefunded { request_id, .. } => page_request(locale, *request_id),
            Self::OfferAccepted { shopper_id, .. }
            | Self::OrderLost { shopper_id, .. }
            | Self::AdvanceSent { shopper_id, .. }
            | Self::ParcelProblem { shopper_id, .. }
            | Self::BalanceDue { shopper_id, .. }
            | Self::BalanceSent { shopper_id, .. } => page_orders(*shopper_id),
            Self::ShopperApproved { organisation_id } => page_shopping(*organisation_id),
            Self::ShopperRejected | Self::ShopperSuspended => format!("{BACKOFFICE_MOUNT}/"),
        }
    }

    /// The email's subject and body.
    fn email(&self, base_url: &str, name: &str, locale: Locale) -> (String, String) {
        let key = |part| format!("notifications.{}.{part}", self.name());
        let link = format!("{base_url}{}", self.path(locale));
        let details = self.detail(locale);
        let detail = |name| details.iter().find(|(part, _)| *part == name).map(|(_, value)| value.as_str()).unwrap_or_default();
        let (locale, product) = (locale.as_ref(), self.product().unwrap_or_default());
        let subject = t!(&key("subject"), locale = locale, product = product);
        let body = t!(
            &key("body"),
            locale = locale,
            name = name,
            product = product,
            link = link,
            hours = detail("hours"),
            amount = detail("amount"),
            problem = detail("problem"),
            note = detail("note"),
            code = detail("code"),
            place = detail("place"),
            reason = detail("reason")
        );
        (subject.into(), body.into())
    }
}

/// In the transaction of what it tells, so that neither exists without the other. Someone whose account
/// is suspended is told nothing.
pub async fn queue(services: &Services, connection: &mut PgConnection, user_id: Uuid, notification: &Notification) -> Result<(), ApiError> {
    let contact = users::contact(&mut *connection, user_id).await.map_err(|error| fail!("notifications.contact", error, %user_id))?;
    let Some(contact) = contact else { return Ok(()) };
    let (subject, body) = notification.email(&services.base_url, &contact.first_name, contact.locale);
    let parameters = notification.parameters(contact.locale);
    let email = NewEmail {
        user_id: Some(user_id),
        template: Some(notification.name()),
        parameters: &parameters,
        locale: contact.locale,
        ..NewEmail::new(notification.name(), &contact.email, &subject, &body, outbox::DAY_MINS)
    };
    common::dal::outbox::queue(connection, &email).await.map_err(|error| fail!("notifications.queue", error, %user_id))
}

/// Like `queue`, to every active member of a shopper organisation.
pub async fn queue_for_shopper(services: &Services, connection: &mut PgConnection, shopper_id: Uuid, notification: &Notification) -> Result<(), ApiError> {
    let members = shoppers::active_members(&mut *connection, shopper_id)
        .await
        .map_err(|error| fail!("notifications.members", error, %shopper_id))?;
    for member in members {
        queue(services, connection, member, notification).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_notification_is_translated() {
        let (request_id, product) = (Uuid::nil(), "SHOES".to_owned());
        let shopper_id = request_id;
        for notification in [
            Notification::OfferReceived { request_id, product: product.clone() },
            Notification::PaymentReceived { request_id, product: product.clone() },
            Notification::PaymentMissing { request_id, product: product.clone() },
            Notification::PaymentRefunded { request_id, product: product.clone() },
            Notification::OfferLost { request_id, product: product.clone() },
            Notification::OrderPlaced { request_id, product: product.clone() },
            Notification::RequestRefunded { request_id, product: product.clone() },
            Notification::RefundSent { request_id, product: product.clone() },
            Notification::RequestExpired { request_id, product: product.clone() },
            Notification::OfferAccepted {
                shopper_id,
                product: product.clone(),
                hours: 12,
            },
            Notification::OrderLost { shopper_id, product: product.clone() },
            Notification::AdvanceSent { shopper_id, product: product.clone() },
            Notification::ParcelReceived { request_id, product: product.clone() },
            Notification::DifferenceDue {
                request_id,
                product: product.clone(),
                amount: "6 560 XOF".into(),
            },
            Notification::DifferencePaid { request_id, product: product.clone() },
            Notification::ParcelShipped { request_id, product: product.clone() },
            Notification::ParcelArrived { request_id, product: product.clone() },
            Notification::OutForDelivery {
                request_id,
                product: product.clone(),
                code: "0412".into(),
            },
            Notification::ReadyForPickup {
                request_id,
                product: product.clone(),
                code: "0412".into(),
                place: "Kiosk".into(),
            },
            Notification::DeliveryFailed {
                request_id,
                product: product.clone(),
                reason: AttemptReason::WrongAddress,
            },
            Notification::ParcelDelivered { request_id, product: product.clone() },
            Notification::LossRefunded { request_id, product: product.clone() },
            Notification::ParcelProblem {
                shopper_id,
                product: product.clone(),
                kind: ProblemKind::WrongItem,
                note: "Two left shoes".into(),
            },
            Notification::BalanceDue { shopper_id, product: product.clone() },
            Notification::BalanceSent { shopper_id, product: product.clone() },
            Notification::ShopperApproved { organisation_id: shopper_id },
            Notification::ShopperRejected,
            Notification::ShopperSuspended,
        ] {
            let [fr, en] = [Locale::Fr, Locale::En].map(|locale| notification.email("https://x", "Ada", locale));
            assert_ne!(fr.0, en.0);
            for (subject, body) in [fr, en] {
                assert!(!subject.contains("notifications.") && !subject.contains("%{"), "{subject}");
                assert!(body.contains("Ada") && body.contains("https://x/") && !body.contains("%{"), "{body}");
                assert_eq!(body.contains("SHOES"), notification.product().is_some(), "{body}");
            }
        }
    }
}
