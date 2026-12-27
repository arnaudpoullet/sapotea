//! What happens to someone's requests and offers. Each is stored as an email with the WhatsApp
//! message that may replace it. The outbox picks one when it sends.

use crate::error::ApiError;
use crate::fail;
use crate::outbox;
use crate::services::Services;
use common::dal::outbox::NewEmail;
use common::dal::{shoppers, users};
use common::model::enums::Locale;
use common::routes::{BACKOFFICE_MOUNT, page_request, page_shopping};
use rust_i18n::t;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum Notification {
    /// To a customer.
    OfferReceived {
        request_id: Uuid,
        product: String,
    },
    /// To the shopper who made it.
    OfferAccepted {
        shopper_id: Uuid,
        product: String,
    },
    /// To the shopper whose offer was accepted.
    OfferCancelled {
        shopper_id: Uuid,
        product: String,
    },
    /// To a customer whose shopper is no longer available.
    RequestReopened {
        request_id: Uuid,
        product: String,
    },
    /// To a customer.
    RequestExpired {
        request_id: Uuid,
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
            Self::OfferAccepted { .. } => "offer_accepted",
            Self::OfferCancelled { .. } => "offer_cancelled",
            Self::RequestReopened { .. } => "request_reopened",
            Self::RequestExpired { .. } => "request_expired",
            Self::ShopperApproved { .. } => "shopper_approved",
            Self::ShopperRejected => "shopper_rejected",
            Self::ShopperSuspended => "shopper_suspended",
        }
    }

    fn product(&self) -> Option<&str> {
        match self {
            Self::OfferReceived { product, .. }
            | Self::OfferAccepted { product, .. }
            | Self::OfferCancelled { product, .. }
            | Self::RequestReopened { product, .. }
            | Self::RequestExpired { product, .. } => Some(product),
            Self::ShopperApproved { .. } | Self::ShopperRejected | Self::ShopperSuspended => None,
        }
    }

    fn path(&self, locale: Locale) -> String {
        match self {
            Self::OfferReceived { request_id, .. } | Self::RequestReopened { request_id, .. } | Self::RequestExpired { request_id, .. } => page_request(locale, *request_id),
            Self::OfferAccepted { shopper_id: id, .. } | Self::OfferCancelled { shopper_id: id, .. } | Self::ShopperApproved { organisation_id: id } => page_shopping(*id),
            Self::ShopperRejected | Self::ShopperSuspended => format!("{BACKOFFICE_MOUNT}/"),
        }
    }

    /// The email's subject and body.
    fn email(&self, base_url: &str, name: &str, locale: Locale) -> (String, String) {
        let key = |part| format!("notifications.{}.{part}", self.name());
        let link = format!("{base_url}{}", self.path(locale));
        let (locale, product) = (locale.as_ref(), self.product().unwrap_or_default());
        let subject = t!(&key("subject"), locale = locale, product = product);
        let body = t!(&key("body"), locale = locale, name = name, product = product, link = link);
        (subject.into(), body.into())
    }
}

/// In the transaction of what it tells, so that neither exists without the other. Someone whose account
/// is suspended is told nothing.
pub async fn queue(services: &Services, connection: &mut PgConnection, user_id: Uuid, notification: &Notification) -> Result<(), ApiError> {
    let contact = users::contact(&mut *connection, user_id).await.map_err(|error| fail!("notifications.contact", error, %user_id))?;
    let Some(contact) = contact else { return Ok(()) };
    let (subject, body) = notification.email(&services.base_url, &contact.first_name, contact.locale);
    // Meta refuses line breaks and repeated spaces.
    let parameters: Vec<String> = notification.product().map(|product| product.split_whitespace().collect::<Vec<_>>().join(" ")).into_iter().collect();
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
            Notification::OfferAccepted { shopper_id, product: product.clone() },
            Notification::OfferCancelled { shopper_id, product: product.clone() },
            Notification::RequestReopened { request_id, product: product.clone() },
            Notification::RequestExpired { request_id, product },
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
