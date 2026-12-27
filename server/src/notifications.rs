//! What happens to someone's requests and offers. Each is stored as an email with the WhatsApp
//! message that may replace it. The outbox picks one when it sends.

use crate::error::ApiError;
use crate::fail;
use crate::outbox;
use crate::services::Services;
use common::dal::outbox::NewEmail;
use common::dal::{shoppers, users};
use common::model::enums::Locale;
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
    ShopperApproved {
        organisation_id: Uuid,
    },
    ShopperRejected,
    ShopperSuspended,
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
            Self::OfferAccepted { .. } => "offer_accepted",
            Self::OrderLost { .. } => "order_lost",
            Self::AdvanceSent { .. } => "advance_sent",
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
            | Self::OfferAccepted { product, .. }
            | Self::OrderLost { product, .. }
            | Self::AdvanceSent { product, .. } => Some(product),
            Self::ShopperApproved { .. } | Self::ShopperRejected | Self::ShopperSuspended => None,
        }
    }

    /// What Meta puts in the template.
    fn parameters(&self) -> Vec<String> {
        // Meta refuses line breaks and repeated spaces.
        let product = self.product().map(|product| product.split_whitespace().collect::<Vec<_>>().join(" "));
        product.into_iter().chain(self.hours().map(|hours| hours.to_string())).collect()
    }

    fn hours(&self) -> Option<i32> {
        if let Self::OfferAccepted { hours, .. } = self { Some(*hours) } else { None }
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
            | Self::RequestExpired { request_id, .. } => page_request(locale, *request_id),
            Self::OfferAccepted { shopper_id, .. } | Self::OrderLost { shopper_id, .. } | Self::AdvanceSent { shopper_id, .. } => page_orders(*shopper_id),
            Self::ShopperApproved { organisation_id } => page_shopping(*organisation_id),
            Self::ShopperRejected | Self::ShopperSuspended => format!("{BACKOFFICE_MOUNT}/"),
        }
    }

    /// The email's subject and body.
    fn email(&self, base_url: &str, name: &str, locale: Locale) -> (String, String) {
        let key = |part| format!("notifications.{}.{part}", self.name());
        let link = format!("{base_url}{}", self.path(locale));
        let (locale, product) = (locale.as_ref(), self.product().unwrap_or_default());
        let subject = t!(&key("subject"), locale = locale, product = product);
        let body = t!(&key("body"), locale = locale, name = name, product = product, link = link, hours = self.hours().unwrap_or_default());
        (subject.into(), body.into())
    }
}

/// In the transaction of what it tells, so that neither exists without the other. Someone whose account
/// is suspended is told nothing.
pub async fn queue(services: &Services, connection: &mut PgConnection, user_id: Uuid, notification: &Notification) -> Result<(), ApiError> {
    let contact = users::contact(&mut *connection, user_id).await.map_err(|error| fail!("notifications.contact", error, %user_id))?;
    let Some(contact) = contact else { return Ok(()) };
    let (subject, body) = notification.email(&services.base_url, &contact.first_name, contact.locale);
    let parameters = notification.parameters();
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
