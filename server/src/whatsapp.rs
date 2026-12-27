//! Meta's WhatsApp Cloud API. See `docs/agents/whatsapp.md`.

use common::model::phone::Phone;
use common::model::validation::is_valid_email;
use hmac::{Hmac, KeyInit, Mac};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::env;
use std::time::Duration;

const API_URL: &str = "https://graph.facebook.com/v27.0";
const TIMEOUT: Duration = Duration::from_secs(10);
const CODE_PREFIX: &str = "SAP-";
// Without letters and digits that look alike. 32 of them, so that a random byte picks fairly.
const CODE_ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LENGTH: usize = 10;

pub struct Settings {
    pub api_url: String,
    /// The number users write to.
    pub number: Phone,
    /// Meta's id for that number.
    pub phone_number_id: String,
    pub access_token: String,
    /// Signs what Meta sends us.
    pub app_secret: String,
    /// We choose it, and Meta repeats it when we register the webhook.
    pub verify_token: String,
    /// Receives the messages that have no code. Without it, they are ignored.
    pub support_email: Option<String>,
}

pub struct WhatsApp {
    settings: Settings,
    client: Client,
}

impl WhatsApp {
    pub fn new(settings: Settings) -> Self {
        let client = Client::builder().timeout(TIMEOUT).build().expect("the HTTP client is valid");
        Self { settings, client }
    }

    /// `None`, and the feature is off, unless every variable is set.
    pub fn from_env() -> Option<Self> {
        let names = ["WHATSAPP_NUMBER", "WHATSAPP_PHONE_NUMBER_ID", "WHATSAPP_ACCESS_TOKEN", "WHATSAPP_APP_SECRET", "WHATSAPP_VERIFY_TOKEN"];
        let values = names.map(|name| env::var(name).ok().filter(|value| !value.is_empty()));
        if values.iter().all(Option::is_none) {
            tracing::info!(action = "whatsapp.configure", "WhatsApp is not configured: phone numbers cannot be verified");
            return None;
        }
        let missing: Vec<&str> = names.iter().zip(&values).filter(|(_, value)| value.is_none()).map(|(name, _)| *name).collect();
        let [Some(number), Some(phone_number_id), Some(access_token), Some(app_secret), Some(verify_token)] = values else {
            tracing::error!(action = "whatsapp.configure", missing = missing.join(", "), "WhatsApp is off: some variables are missing");
            return None;
        };
        let Some(number) = Phone::parse(&number) else {
            tracing::error!(action = "whatsapp.configure", "WhatsApp is off: WHATSAPP_NUMBER needs its country code, such as +33612345678");
            return None;
        };
        Some(Self::new(Settings {
            api_url: API_URL.into(),
            number,
            phone_number_id,
            access_token,
            app_secret,
            verify_token,
            support_email: support_email(),
        }))
    }

    pub fn support_email(&self) -> Option<&str> {
        self.settings.support_email.as_deref()
    }

    /// Opens WhatsApp with a message to us already written.
    pub fn link(&self, text: &str) -> String {
        let number = self.settings.number.as_str().trim_start_matches('+');
        let url = Url::parse_with_params(&format!("https://wa.me/{number}"), [("text", text)]).expect("the number has only digits");
        // WhatsApp shows a "+" as it is. Real ones are already encoded.
        url.as_str().replace('+', "%20")
    }

    pub fn accepts_verify_token(&self, token: &str) -> bool {
        // Comparing their codes takes the same time whatever the token.
        let expected = self.mac(self.settings.verify_token.as_bytes()).finalize().into_bytes();
        self.mac(token.as_bytes()).verify_slice(&expected).is_ok()
    }

    /// Whether Meta sent this body, according to its `X-Hub-Signature-256` header.
    pub fn accepts_signature(&self, body: &[u8], header: &str) -> bool {
        let Some(signature) = header.strip_prefix("sha256=").and_then(|signature| hex::decode(signature).ok()) else {
            return false;
        };
        self.mac(body).verify_slice(&signature).is_ok()
    }

    fn mac(&self, message: &[u8]) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(self.settings.app_secret.as_bytes()).expect("HMAC accepts any key length");
        mac.update(message);
        mac
    }

    /// Free text is only allowed within 24 hours of a message from the user.
    pub async fn reply(&self, to: &Phone, text: &str) -> Result<(), reqwest::Error> {
        let Settings {
            api_url,
            phone_number_id,
            access_token,
            ..
        } = &self.settings;
        let body = Reply {
            messaging_product: "whatsapp",
            recipient_type: "individual",
            to,
            kind: "text",
            text: ReplyText { body: text },
        };
        let request = self.client.post(format!("{api_url}/{phone_number_id}/messages")).bearer_auth(access_token).json(&body);
        request.send().await?.error_for_status()?;
        Ok(())
    }
}

#[derive(Serialize)]
struct Reply<'a> {
    messaging_product: &'a str,
    recipient_type: &'a str,
    to: &'a Phone,
    #[serde(rename = "type")]
    kind: &'a str,
    text: ReplyText<'a>,
}

#[derive(Serialize)]
struct ReplyText<'a> {
    body: &'a str,
}

fn support_email() -> Option<String> {
    let address = env::var("WHATSAPP_SUPPORT_EMAIL").ok().filter(|address| !address.is_empty());
    let valid = address.filter(|address| is_valid_email(address));
    if valid.is_none() {
        tracing::warn!(action = "whatsapp.configure", "WHATSAPP_SUPPORT_EMAIL has no valid address: what people write on WhatsApp is ignored");
    }
    valid
}

pub fn new_code() -> String {
    let random: [u8; CODE_LENGTH] = rand::random();
    let code: String = random.iter().map(|byte| char::from(CODE_ALPHABET[usize::from(*byte) % CODE_ALPHABET.len()])).collect();
    format!("{CODE_PREFIX}{code}")
}

/// Finds a code anywhere in a message, because people add text around it.
pub fn find_code(message: &str) -> Option<&str> {
    message.match_indices(CODE_PREFIX).find_map(|(start, _)| {
        let end = start + CODE_PREFIX.len() + CODE_LENGTH;
        let code = message.get(start..end)?;
        code.bytes().skip(CODE_PREFIX.len()).all(|byte| CODE_ALPHABET.contains(&byte)).then_some(code)
    })
}

/// The parts we use of what Meta posts. It also reports deliveries, which have no messages.
#[derive(Deserialize)]
pub struct Notification {
    #[serde(default)]
    entry: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    changes: Vec<Change>,
}

#[derive(Deserialize)]
struct Change {
    value: Value,
}

#[derive(Deserialize)]
struct Value {
    #[serde(default)]
    messages: Vec<Message>,
}

#[derive(Deserialize)]
struct Message {
    /// Missing when WhatsApp hides the number of someone who has a username.
    from: Option<String>,
    /// Meta's id for the sender.
    #[serde(default)]
    from_user_id: String,
    #[serde(rename = "type", default)]
    kind: String,
    text: Option<Text>,
}

#[derive(Deserialize)]
struct Text {
    body: String,
}

/// A message that someone sent us.
pub struct Incoming<'a> {
    /// `None` when WhatsApp hides it.
    pub sender: Option<Phone>,
    /// Tells senders apart, even those without a number.
    pub sender_key: &'a str,
    /// Meta's name for what it holds, such as `text` or `image`.
    pub kind: &'a str,
    pub text: Option<&'a str>,
}

impl Notification {
    pub fn messages(&self) -> impl Iterator<Item = Incoming<'_>> {
        let messages = self.entry.iter().flat_map(|entry| &entry.changes).flat_map(|change| &change.value.messages);
        messages.map(|message| Incoming {
            // Meta sends the digits without a plus.
            sender: message.from.as_ref().and_then(|from| Phone::parse(&format!("+{}", from.trim_start_matches('+')))),
            sender_key: message.from.as_ref().unwrap_or(&message.from_user_id),
            kind: &message.kind,
            text: message.text.as_ref().map(|text| text.body.as_str()),
        })
    }
}
