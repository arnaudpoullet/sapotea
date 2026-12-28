use crate::model::enums::{DeliveryMode, Locale, PaymentProvider, PayoutStatus, RequestStatus, SocialProvider, TrackingProvider};
use crate::model::parcel::ParcelView;
use crate::model::request::RequestFlag;
use const_format::concatcp;
use uuid::Uuid;

/// First URL segment of every front-office page, by language.
pub const SEGMENT_FR: &str = "fr";
pub const SEGMENT_EN: &str = "en";

/// Front-office pages that the SPAs link to.
pub const SEGMENT_FORGOT_FR: &str = "mot-de-passe-oublie";
pub const SEGMENT_FORGOT_EN: &str = "forgot-password";
pub const SEGMENT_REGISTER_FR: &str = "inscription";
pub const SEGMENT_REGISTER_EN: &str = "register";
pub const PAGE_REGISTER_FR: &str = concatcp!("/", SEGMENT_FR, "/", SEGMENT_REGISTER_FR);
pub const PAGE_REGISTER_EN: &str = concatcp!("/", SEGMENT_EN, "/", SEGMENT_REGISTER_EN);
pub const SEGMENT_ACCOUNT_FR: &str = "compte";
pub const SEGMENT_ACCOUNT_EN: &str = "account";
pub const PAGE_ACCOUNT_FR: &str = concatcp!("/", SEGMENT_FR, "/", SEGMENT_ACCOUNT_FR);
pub const PAGE_ACCOUNT_EN: &str = concatcp!("/", SEGMENT_EN, "/", SEGMENT_ACCOUNT_EN);
pub const PAGE_FORGOT_FR: &str = concatcp!("/", SEGMENT_FR, "/", SEGMENT_FORGOT_FR);
pub const PAGE_FORGOT_EN: &str = concatcp!("/", SEGMENT_EN, "/", SEGMENT_FORGOT_EN);

pub const SEGMENT_REQUESTS_FR: &str = "mes-demandes";
pub const SEGMENT_REQUESTS_EN: &str = "my-requests";

/// A customer's page about one request.
pub fn page_request(locale: Locale, request_id: Uuid) -> String {
    match locale {
        Locale::Fr => format!("/{SEGMENT_FR}/{SEGMENT_REQUESTS_FR}/{request_id}"),
        Locale::En => format!("/{SEGMENT_EN}/{SEGMENT_REQUESTS_EN}/{request_id}"),
    }
}

pub const API_BASE: &str = "/api";

/// Relative paths, registered by the server.
pub const PATH_HEALTH: &str = "/health";

/// Countries, currencies and cities. Public: the first page of a customer needs them.
pub const PATH_PLACES: &str = "/places";

/// Types of goods and package sizes. Public.
pub const PATH_CATALOGUE: &str = "/catalogue";

/// What shops sell, and where carriers deliver. Public.
pub const PATH_STORES: &str = "/stores";
pub const PATH_DESTINATIONS: &str = "/destinations";

/// A customer's requests
pub const PATH_REQUESTS: &str = "/requests";
pub const PATH_REQUEST: &str = "/requests/{request_id}";
pub const PATH_REQUEST_CANCELLATION: &str = "/requests/{request_id}/cancellation";
pub const PATH_REQUEST_RESUBMISSION: &str = "/requests/{request_id}/resubmission";

pub const PATH_REQUEST_OFFERS: &str = "/requests/{request_id}/offers";
/// Paying an offer accepts it.
pub const PATH_DIFFERENCE_PAYMENTS: &str = "/requests/{request_id}/difference/payments";
pub const PATH_REQUEST_PAYMENTS: &str = "/requests/{request_id}/payments";
pub const PATH_PAYMENT_DECLARATION: &str = "/requests/{request_id}/payments/{payment_id}/declaration";

/// In the back-office.
pub const PATH_SHOPPER_APPLICATION: &str = "/shopper-application";
/// Nested in an approved shopper organisation, like `PATH_REQUESTS` and `PATH_REQUEST_OFFERS`.
/// The commission and advance, to show a shopper what they will receive.
pub const PATH_SHOPPER_TERMS: &str = "/terms";
pub const PATH_OWN_OFFERS: &str = "/offers";
pub const PATH_OWN_OFFER: &str = "/offers/{offer_id}";
pub const PATH_ORDERS: &str = "/orders";
pub const PATH_ORDER_CONFIRMATION: &str = "/orders/{request_id}/confirmation";
pub const PATH_ORDER_UNAVAILABILITY: &str = "/orders/{request_id}/unavailability";
pub const PATH_ORDER_PURCHASE: &str = "/orders/{request_id}/purchase";

pub const AUTH_BASE: &str = "/auth";
pub const PATH_REGISTER: &str = "/register";
pub const PATH_CONFIRM: &str = "/confirm";
pub const PATH_RESEND_CONFIRMATION: &str = "/confirm/resend";
pub const PATH_LOGIN: &str = "/login";
pub const PATH_LOGOUT: &str = "/logout";
pub const PATH_FORGOT_PASSWORD: &str = "/password/forgot";
pub const PATH_RESET_PASSWORD: &str = "/password/reset";
pub const PATH_PHONE: &str = "/phone";
pub const PATH_PHONE_VERIFICATION: &str = "/phone/verification";
pub const PATH_SOCIAL_PROVIDERS: &str = "/social";
pub const PATH_SOCIAL_START: &str = "/social/{provider}";
pub const PATH_SOCIAL_CALLBACK: &str = "/social/{provider}/callback";
pub const BACKOFFICE_BASE: &str = "/backoffice";
pub const ADMIN_BASE: &str = "/admin";
/// The signed-in user, if allowed into the group it is nested in.
pub const PATH_ME: &str = "/me";

pub const WEBHOOKS_BASE: &str = "/webhooks";
pub const PATH_WHATSAPP: &str = "/whatsapp";
pub const PATH_PAYMENT_WEBHOOK: &str = "/payments/{provider}";
pub const PATH_TRACKING_WEBHOOK: &str = "/tracking/{provider}";
/// Plays the provider's page, on a developer's machine.
pub const PATH_STUB_CHECKOUT: &str = "/stub-checkout/{payment_id}";
/// Called by Cloud Scheduler
pub const TASKS_BASE: &str = "/tasks";
pub const PATH_SEND_EMAILS: &str = "/send-emails";
pub const PATH_EXPIRE_REQUESTS: &str = "/expire-requests";
pub const PATH_UPDATE_TRACKING: &str = "/update-tracking";

/// Back-office
pub const PATH_ACCEPT_INVITATION: &str = "/invitations/{invitation_id}/accept";
/// The paths below it are nested in it.
pub const PATH_ORGANISATION: &str = "/organisations/{organisation_id}";
pub const PATH_TEAM: &str = "/team";
pub const PATH_INVITATIONS: &str = "/invitations";
pub const PATH_INVITATION: &str = "/invitations/{invitation_id}";
pub const PATH_MEMBER: &str = "/members/{user_id}";

/// Also under the admin base, for pickup points.
pub const PATH_SITES: &str = "/sites";
pub const PATH_SITE: &str = "/sites/{site_id}";
pub const PATH_SITE_ACTIVE: &str = "/sites/{site_id}/active";

pub const PATH_DELIVERY_ZONES: &str = "/delivery-zones";
pub const PATH_DELIVERY_ZONE: &str = "/delivery-zones/{city_id}/{mode}";

/// Nested in an organisation. Admins use `PATH_ADMIN_RATE_CARDS`.
pub const PATH_RATE_CARDS: &str = "/rate-cards";

/// Nested in a shopper organisation.
pub const PATH_ORDER_TRACKING: &str = "/orders/{request_id}/tracking";

/// Nested in a carrier.
pub const PATH_PARCELS: &str = "/parcels";
pub const PATH_PARCEL_ARRIVAL: &str = "/parcels/{item_id}/arrival";
pub const PATH_PARCEL_CHECK: &str = "/parcels/{item_id}/check";
pub const PATH_PARCEL_PROBLEM: &str = "/parcels/{item_id}/problem";
pub const PATH_EXPEDITIONS: &str = "/expeditions";
pub const PATH_EXPEDITION: &str = "/expeditions/{expedition_id}";
pub const PATH_EXPEDITION_PARCEL: &str = "/expeditions/{expedition_id}/parcels/{item_id}";
pub const PATH_EXPEDITION_DEPARTURE: &str = "/expeditions/{expedition_id}/departure";
pub const PATH_EXPEDITION_ARRIVAL: &str = "/expeditions/{expedition_id}/arrival";
pub const PATH_PARCEL_LABEL: &str = "/parcels/{item_id}/label";
pub const PATH_COURIERS: &str = "/couriers";
/// Every parcel in the destination country, for those who organise deliveries.
pub const PATH_SHIPPINGS: &str = "/shippings";
/// A courier's own.
pub const PATH_DELIVERIES: &str = "/deliveries";
/// At the pickup points where the member works.
pub const PATH_PICKUPS: &str = "/pickups";
pub const PATH_SHIPPING_COURIER: &str = "/shippings/{shipping_id}/courier";
pub const PATH_SHIPPING_START: &str = "/shippings/{shipping_id}/start";
pub const PATH_SHIPPING_TRANSFER: &str = "/shippings/{shipping_id}/transfer";
pub const PATH_SHIPPING_READY: &str = "/shippings/{shipping_id}/ready";
pub const PATH_SHIPPING_DELIVERY: &str = "/shippings/{shipping_id}/delivery";
pub const PATH_SHIPPING_PROBLEM: &str = "/shippings/{shipping_id}/problem";
pub const PATH_SHIPPING_FAILURE: &str = "/shippings/{shipping_id}/failure";
/// Also for admins, for every carrier.
pub const PATH_STATEMENTS: &str = "/statements";

/// Admin
pub const PATH_ADMIN_RATE_CARDS: &str = "/organisations/{organisation_id}/rate-cards";
pub const PATH_ADMIN_RATE_CARD: &str = "/organisations/{organisation_id}/rate-cards/{rate_card_id}";
pub const PATH_SHOPPERS: &str = "/shoppers";
pub const PATH_SHOPPER_STATUS: &str = "/shoppers/{organisation_id}/status";
pub const PATH_PAYMENTS: &str = "/payments";
pub const PATH_PAYMENT_RECEIPT: &str = "/payments/{payment_id}/receipt";
pub const PATH_PAYMENT_REJECTION: &str = "/payments/{payment_id}/rejection";
pub const PATH_ORDER_PRICE: &str = "/orders/{request_id}/price";
pub const PATH_REQUEST_FLAGS: &str = "/request-flags";
pub const PATH_REQUEST_TRACKING: &str = "/requests/{request_id}/tracking";
/// Which delivery companies may carry a number. It is in the body, because URLs are logged. Also nested in a
/// shopper organisation.
pub const PATH_TRACKING_CARRIERS: &str = "/tracking-carriers";
/// Pretending that something happened, in a test environment only.
pub const PATH_TESTING: &str = "/testing";
pub const PATH_TEST_PAYMENT: &str = "/testing/payments/{payment_id}";
pub const PATH_TEST_TRACKING: &str = "/testing/requests/{request_id}/tracking";
/// We pay for a heavier parcel instead of a suspended customer.
pub const PATH_REQUEST_WAIVER: &str = "/requests/{request_id}/waiver";
pub const PATH_REQUEST_LOSS: &str = "/requests/{request_id}/loss";
/// What an admin decides about a delivery.
pub const PATH_REQUEST_CODE: &str = "/requests/{request_id}/delivery-code";
pub const PATH_REQUEST_DELIVERY: &str = "/requests/{request_id}/delivery";
pub const PATH_REQUEST_RETRY: &str = "/requests/{request_id}/delivery-retry";
pub const PATH_REQUEST_PROBLEM_END: &str = "/requests/{request_id}/problem-end";
pub const PATH_REQUEST_LOSS_REFUND: &str = "/requests/{request_id}/loss-refund";
pub const PATH_STATEMENT_PAYMENT: &str = "/organisations/{organisation_id}/statement-payments";
pub const ABS_ADMIN_STATEMENTS: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_STATEMENTS);
pub const PATH_PAYOUTS: &str = "/payouts";
pub const PATH_PAYOUT_SENT: &str = "/payouts/{payout_id}/sent";
/// Advances that shoppers have to give back.
pub const PATH_RECOVERIES: &str = "/recoveries";
pub const PATH_SUSPENSION: &str = "/users/{user_id}/suspension";
pub const PATH_GOODS_TYPES: &str = "/goods-types";
pub const PATH_PACKAGE_SIZES: &str = "/package-sizes";
pub const PATH_CARRIER_STATUS: &str = "/organisations/{organisation_id}/status";
/// The number is in the body, because URLs are logged.
pub const PATH_PHONE_RELEASE: &str = "/phone/release";
pub const PATH_SITE_APPROVAL: &str = "/sites/{site_id}/approval";
pub const PATH_CARRIER_SITE: &str = "/organisations/{organisation_id}/sites/{site_id}";
pub const PATH_ORGANISATIONS: &str = "/organisations";
pub const PATH_OWNER_INVITATION: &str = "/organisations/{organisation_id}/owner-invitation";

pub const PATH_CURRENCIES: &str = "/currencies";
pub const PATH_COUNTRIES: &str = "/countries";
pub const PATH_CITIES: &str = "/cities";
pub const PATH_SETTINGS: &str = "/settings";
pub const PATH_AUDIT: &str = "/audit";

/// Absolute paths, used by clients.
pub const ABS_SOCIAL_PROVIDERS: &str = concatcp!(API_BASE, AUTH_BASE, PATH_SOCIAL_PROVIDERS);
/// Where a login leads.
pub const QUERY_NEXT: &str = "next";
/// Holds the `ErrorCode` when a social login fails.
pub const QUERY_LOGIN_ERROR: &str = "login_error";
pub const ABS_PLACES: &str = concatcp!(API_BASE, PATH_PLACES);
pub const ABS_STORES: &str = concatcp!(API_BASE, PATH_STORES);
pub const ABS_REQUESTS: &str = concatcp!(API_BASE, PATH_REQUESTS);
pub const ABS_SHOPPER_APPLICATION: &str = concatcp!(API_BASE, BACKOFFICE_BASE, PATH_SHOPPER_APPLICATION);
pub const ABS_ADMIN_REQUESTS: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_REQUESTS);
pub const ABS_ADMIN_PAYMENTS: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_PAYMENTS);
pub const ABS_ADMIN_RECOVERIES: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_RECOVERIES);
pub const ABS_EXPIRE_REQUESTS: &str = concatcp!(API_BASE, TASKS_BASE, PATH_EXPIRE_REQUESTS);
pub const ABS_ADMIN_SHOPPERS: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_SHOPPERS);
pub const ABS_ADMIN_STORES: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_STORES);
pub const ABS_CATALOGUE: &str = concatcp!(API_BASE, PATH_CATALOGUE);
pub const ABS_ADMIN_GOODS_TYPES: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_GOODS_TYPES);
pub const ABS_ADMIN_PACKAGE_SIZES: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_PACKAGE_SIZES);
pub const ABS_ADMIN_CURRENCIES: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_CURRENCIES);
pub const ABS_ADMIN_COUNTRIES: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_COUNTRIES);
pub const ABS_ADMIN_CITIES: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_CITIES);
pub const ABS_ADMIN_SITES: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_SITES);
pub const ABS_ADMIN_PHONE_RELEASE: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_PHONE_RELEASE);
pub const ABS_ADMIN_SETTINGS: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_SETTINGS);
pub const ABS_ADMIN_AUDIT: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_AUDIT);
pub const ABS_ADMIN_ORGANISATIONS: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_ORGANISATIONS);
pub const ABS_REGISTER: &str = concatcp!(API_BASE, AUTH_BASE, PATH_REGISTER);
pub const ABS_CONFIRM: &str = concatcp!(API_BASE, AUTH_BASE, PATH_CONFIRM);
pub const ABS_RESEND_CONFIRMATION: &str = concatcp!(API_BASE, AUTH_BASE, PATH_RESEND_CONFIRMATION);
pub const ABS_LOGIN: &str = concatcp!(API_BASE, AUTH_BASE, PATH_LOGIN);
pub const ABS_LOGOUT: &str = concatcp!(API_BASE, AUTH_BASE, PATH_LOGOUT);
pub const ABS_FORGOT_PASSWORD: &str = concatcp!(API_BASE, AUTH_BASE, PATH_FORGOT_PASSWORD);
pub const ABS_RESET_PASSWORD: &str = concatcp!(API_BASE, AUTH_BASE, PATH_RESET_PASSWORD);
pub const ABS_PHONE: &str = concatcp!(API_BASE, AUTH_BASE, PATH_PHONE);
pub const ABS_PHONE_VERIFICATION: &str = concatcp!(API_BASE, AUTH_BASE, PATH_PHONE_VERIFICATION);
pub const ABS_WHATSAPP_WEBHOOK: &str = concatcp!(API_BASE, WEBHOOKS_BASE, PATH_WHATSAPP);
pub const ABS_BACKOFFICE_ME: &str = concatcp!(API_BASE, BACKOFFICE_BASE, PATH_ME);
pub const ABS_ADMIN_ME: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_ME);
pub const ABS_SEND_EMAILS: &str = concatcp!(API_BASE, TASKS_BASE, PATH_SEND_EMAILS);
pub const ABS_UPDATE_TRACKING: &str = concatcp!(API_BASE, TASKS_BASE, PATH_UPDATE_TRACKING);
pub const ABS_REQUEST_FLAGS: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_REQUEST_FLAGS);
pub const ABS_TESTING: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_TESTING);
pub const ABS_TRACKING_CARRIERS: &str = concatcp!(API_BASE, ADMIN_BASE, PATH_TRACKING_CARRIERS);
pub const ABS_HEALTH: &str = concatcp!(API_BASE, PATH_HEALTH);

/// Where the server mounts each SPA. Must match `public_url` in its Trunk.toml.
pub const BACKOFFICE_MOUNT: &str = "/backoffice";
pub const ADMIN_MOUNT: &str = "/admin";

/// Where a shopper organisation finds requests and makes offers.
pub fn page_shopping(organisation_id: Uuid) -> String {
    format!("{BACKOFFICE_MOUNT}/organisations/{organisation_id}/shopping")
}

/// Where a shopper organisation finds what customers have paid for.
pub fn page_orders(organisation_id: Uuid) -> String {
    format!("{BACKOFFICE_MOUNT}/organisations/{organisation_id}/orders")
}

/// Open with a full page load. Afterwards the user lands on `next`.
pub fn abs_social_start(provider: SocialProvider, next: &str, locale: Locale) -> String {
    format!("{ABS_SOCIAL_PROVIDERS}/{}?{QUERY_NEXT}={next}&locale={}", provider.as_ref(), locale.as_ref())
}

pub fn abs_social_callback(provider: SocialProvider) -> String {
    format!("{ABS_SOCIAL_PROVIDERS}/{}/callback", provider.as_ref())
}

/// Whether a redirect stays on this site. Deliberately strict: `//host` and `/\host` lead elsewhere.
pub fn is_local_path(path: &str) -> bool {
    path.starts_with('/') && !path.starts_with("//") && path.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"/-_".contains(&byte))
}

pub fn abs_accept_invitation(invitation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, "", PATH_ACCEPT_INVITATION, &[invitation_id])
}

pub fn abs_team(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_TEAM, &[organisation_id])
}

pub fn abs_invitations(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_INVITATIONS, &[organisation_id])
}

pub fn abs_invitation(organisation_id: Uuid, invitation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_INVITATION, &[organisation_id, invitation_id])
}

pub fn abs_member(organisation_id: Uuid, user_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_MEMBER, &[organisation_id, user_id])
}

pub fn abs_sites(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SITES, &[organisation_id])
}

pub fn abs_site(organisation_id: Uuid, site_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SITE, &[organisation_id, site_id])
}

pub fn abs_site_active(organisation_id: Uuid, site_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SITE_ACTIVE, &[organisation_id, site_id])
}

pub fn abs_delivery_zones(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_DELIVERY_ZONES, &[organisation_id])
}

pub fn abs_delivery_zone(organisation_id: Uuid, city_id: Uuid, mode: DeliveryMode) -> String {
    let path = PATH_DELIVERY_ZONE.replace("{mode}", mode.as_ref());
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, &path, &[organisation_id, city_id])
}

pub fn abs_rate_cards(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_RATE_CARDS, &[organisation_id])
}

pub fn abs_admin_rate_cards(organisation_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_ADMIN_RATE_CARDS, &[organisation_id])
}

pub fn abs_admin_rate_card(organisation_id: Uuid, rate_card_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_ADMIN_RATE_CARD, &[organisation_id, rate_card_id])
}

pub fn abs_request(request_id: Uuid) -> String {
    fill("", "", PATH_REQUEST, &[request_id])
}

pub fn abs_request_cancellation(request_id: Uuid) -> String {
    fill("", "", PATH_REQUEST_CANCELLATION, &[request_id])
}

pub fn abs_request_resubmission(request_id: Uuid) -> String {
    fill("", "", PATH_REQUEST_RESUBMISSION, &[request_id])
}

/// Where goods bought in a country can be delivered.
pub fn abs_destinations(origin: &str) -> String {
    format!("{API_BASE}{PATH_DESTINATIONS}?origin={origin}")
}

pub fn abs_request_offers(request_id: Uuid) -> String {
    fill("", "", PATH_REQUEST_OFFERS, &[request_id])
}

pub fn abs_request_payments(request_id: Uuid) -> String {
    fill("", "", PATH_REQUEST_PAYMENTS, &[request_id])
}

pub fn abs_difference_payments(request_id: Uuid) -> String {
    fill("", "", PATH_DIFFERENCE_PAYMENTS, &[request_id])
}

pub fn abs_payment_declaration(request_id: Uuid, payment_id: Uuid) -> String {
    fill("", "", PATH_PAYMENT_DECLARATION, &[request_id, payment_id])
}

pub fn abs_payment_webhook(provider: PaymentProvider) -> String {
    format!("{API_BASE}{WEBHOOKS_BASE}{}", PATH_PAYMENT_WEBHOOK.replace("{provider}", provider.as_ref()))
}

pub fn abs_tracking_webhook(provider: TrackingProvider) -> String {
    format!("{API_BASE}{WEBHOOKS_BASE}{}", PATH_TRACKING_WEBHOOK.replace("{provider}", provider.as_ref()))
}

pub fn abs_order_tracking(organisation_id: Uuid, request_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_ORDER_TRACKING, &[organisation_id, request_id])
}

pub fn abs_shopper_tracking_carriers(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_TRACKING_CARRIERS, &[organisation_id])
}

pub fn abs_test_payment(payment_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_TEST_PAYMENT, &[payment_id])
}

pub fn abs_test_tracking(request_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_TEST_TRACKING, &[request_id])
}

pub fn abs_request_tracking(request_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_REQUEST_TRACKING, &[request_id])
}

pub fn abs_request_waiver(request_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_REQUEST_WAIVER, &[request_id])
}

pub fn abs_request_loss(request_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_REQUEST_LOSS, &[request_id])
}

/// `search` is a part of the request's reference.
pub fn abs_parcels(organisation_id: Uuid, view: ParcelView, search: &str, page: i64) -> String {
    let path = fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_PARCELS, &[organisation_id]);
    format!("{path}?view={}&page={page}&search={}", view.as_ref(), reference_part(search))
}

pub fn abs_parcel_arrival(organisation_id: Uuid, item_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_PARCEL_ARRIVAL, &[organisation_id, item_id])
}

pub fn abs_parcel_check(organisation_id: Uuid, item_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_PARCEL_CHECK, &[organisation_id, item_id])
}

pub fn abs_parcel_problem(organisation_id: Uuid, item_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_PARCEL_PROBLEM, &[organisation_id, item_id])
}

pub fn abs_expeditions(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_EXPEDITIONS, &[organisation_id])
}

pub fn abs_expedition(organisation_id: Uuid, expedition_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_EXPEDITION, &[organisation_id, expedition_id])
}

pub fn abs_expedition_parcel(organisation_id: Uuid, expedition_id: Uuid, item_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_EXPEDITION_PARCEL, &[organisation_id, expedition_id, item_id])
}

pub fn abs_expedition_departure(organisation_id: Uuid, expedition_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_EXPEDITION_DEPARTURE, &[organisation_id, expedition_id])
}

pub fn abs_expedition_arrival(organisation_id: Uuid, expedition_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_EXPEDITION_ARRIVAL, &[organisation_id, expedition_id])
}

pub fn abs_parcel_label(organisation_id: Uuid, item_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_PARCEL_LABEL, &[organisation_id, item_id])
}

pub fn abs_couriers(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_COURIERS, &[organisation_id])
}

pub fn abs_shippings(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SHIPPINGS, &[organisation_id])
}

pub fn abs_deliveries(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_DELIVERIES, &[organisation_id])
}

pub fn abs_pickups(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_PICKUPS, &[organisation_id])
}

pub fn abs_shipping_courier(organisation_id: Uuid, shipping_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SHIPPING_COURIER, &[organisation_id, shipping_id])
}

pub fn abs_shipping_start(organisation_id: Uuid, shipping_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SHIPPING_START, &[organisation_id, shipping_id])
}

pub fn abs_shipping_transfer(organisation_id: Uuid, shipping_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SHIPPING_TRANSFER, &[organisation_id, shipping_id])
}

pub fn abs_shipping_ready(organisation_id: Uuid, shipping_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SHIPPING_READY, &[organisation_id, shipping_id])
}

pub fn abs_shipping_delivery(organisation_id: Uuid, shipping_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SHIPPING_DELIVERY, &[organisation_id, shipping_id])
}

pub fn abs_shipping_problem(organisation_id: Uuid, shipping_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SHIPPING_PROBLEM, &[organisation_id, shipping_id])
}

pub fn abs_shipping_failure(organisation_id: Uuid, shipping_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SHIPPING_FAILURE, &[organisation_id, shipping_id])
}

pub fn abs_statements(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_STATEMENTS, &[organisation_id])
}

pub fn abs_request_code(request_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_REQUEST_CODE, &[request_id])
}

pub fn abs_request_delivery(request_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_REQUEST_DELIVERY, &[request_id])
}

pub fn abs_request_retry(request_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_REQUEST_RETRY, &[request_id])
}

pub fn abs_request_problem_end(request_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_REQUEST_PROBLEM_END, &[request_id])
}

pub fn abs_request_loss_refund(request_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_REQUEST_LOSS_REFUND, &[request_id])
}

pub fn abs_statement_payment(organisation_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_STATEMENT_PAYMENT, &[organisation_id])
}

pub fn abs_stub_checkout(payment_id: Uuid) -> String {
    fill("", "", PATH_STUB_CHECKOUT, &[payment_id])
}

pub fn abs_orders(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_ORDERS, &[organisation_id])
}

pub fn abs_order_confirmation(organisation_id: Uuid, request_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_ORDER_CONFIRMATION, &[organisation_id, request_id])
}

pub fn abs_order_unavailability(organisation_id: Uuid, request_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_ORDER_UNAVAILABILITY, &[organisation_id, request_id])
}

pub fn abs_order_purchase(organisation_id: Uuid, request_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_ORDER_PURCHASE, &[organisation_id, request_id])
}

/// Pages start at 0. `search` is a part of a request's reference: letters, digits and dashes.
pub fn abs_admin_payments(search: &str, page: i64) -> String {
    format!("{ABS_ADMIN_PAYMENTS}?page={page}&search={}", reference_part(search))
}

/// The characters that a reference can hold, which are safe in a URL.
fn reference_part(search: &str) -> String {
    search.chars().filter(|letter| letter.is_ascii_alphanumeric() || *letter == '-').collect()
}

pub fn abs_payment_receipt(payment_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_PAYMENT_RECEIPT, &[payment_id])
}

pub fn abs_payment_rejection(payment_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_PAYMENT_REJECTION, &[payment_id])
}

pub fn abs_order_price(request_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_ORDER_PRICE, &[request_id])
}

pub fn abs_payouts(status: PayoutStatus) -> String {
    format!("{API_BASE}{ADMIN_BASE}{PATH_PAYOUTS}?status={}", status.as_ref())
}

pub fn abs_payout_sent(payout_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_PAYOUT_SENT, &[payout_id])
}

/// Open requests, for one store or one country if given.
pub fn abs_shopper_requests(organisation_id: Uuid, store_id: Option<Uuid>, country: Option<&str>) -> String {
    let store_id = store_id.map(|id| format!("store_id={id}"));
    let country = country.map(|code| format!("country={code}"));
    let filters: Vec<String> = store_id.into_iter().chain(country).collect();
    let path = fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_REQUESTS, &[organisation_id]);
    format!("{path}?{}", filters.join("&"))
}

/// Where a shopper makes an offer for a request.
pub fn abs_shopper_offers(organisation_id: Uuid, request_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_REQUEST_OFFERS, &[organisation_id, request_id])
}

pub fn abs_own_offers(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_OWN_OFFERS, &[organisation_id])
}

pub fn abs_shopper_offer(organisation_id: Uuid, offer_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_OWN_OFFER, &[organisation_id, offer_id])
}

pub fn abs_shopper_terms(organisation_id: Uuid) -> String {
    fill(BACKOFFICE_BASE, PATH_ORGANISATION, PATH_SHOPPER_TERMS, &[organisation_id])
}

pub fn abs_admin_request(request_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_REQUEST, &[request_id])
}

/// Pages start at 0.
pub fn abs_admin_requests(status: Option<RequestStatus>, flag: Option<RequestFlag>, page: i64) -> String {
    let status = status.map(|status| format!("&status={}", status.as_ref())).unwrap_or_default();
    let flag = flag.map(|flag| format!("&flag={}", flag.as_ref())).unwrap_or_default();
    format!("{ABS_ADMIN_REQUESTS}?page={page}{status}{flag}")
}

pub fn abs_shopper_status(organisation_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_SHOPPER_STATUS, &[organisation_id])
}

pub fn abs_suspension(user_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_SUSPENSION, &[user_id])
}

pub fn abs_carrier_status(organisation_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_CARRIER_STATUS, &[organisation_id])
}

pub fn abs_admin_site(site_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_SITE, &[site_id])
}

pub fn abs_admin_site_active(site_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_SITE_ACTIVE, &[site_id])
}

pub fn abs_site_approval(site_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_SITE_APPROVAL, &[site_id])
}

pub fn abs_carrier_site(organisation_id: Uuid, site_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_CARRIER_SITE, &[organisation_id, site_id])
}

pub fn abs_owner_invitation(organisation_id: Uuid) -> String {
    fill(ADMIN_BASE, "", PATH_OWNER_INVITATION, &[organisation_id])
}

/// Pages start at 0.
pub fn abs_audit(page: i64, organisation_id: Option<Uuid>) -> String {
    let organisation = organisation_id.map(|id| format!("&organisation_id={id}")).unwrap_or_default();
    format!("{ABS_ADMIN_AUDIT}?page={page}{organisation}")
}

/// Replaces each `{parameter}` of a route, in order.
fn fill(base: &str, parent: &str, path: &str, ids: &[Uuid]) -> String {
    let mut ids = ids.iter();
    let segments = [API_BASE, base, parent, path].concat();
    let filled: Vec<String> = segments
        .split('/')
        .map(|segment| match segment.starts_with('{') {
            true => ids.next().expect("one id per parameter").to_string(),
            false => segment.to_owned(),
        })
        .collect();
    filled.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_parameters_in_order() {
        let (organisation, user) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert_eq!(abs_member(organisation, user), format!("/api/backoffice/organisations/{organisation}/members/{user}"));
        assert_eq!(abs_accept_invitation(user), format!("/api/backoffice/invitations/{user}/accept"));
    }
}
