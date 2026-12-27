use crate::error::ApiError;
use crate::is_local_env;
use crate::whatsapp::Incoming;
use common::model::enums::Locale;
use common::model::error::ErrorCode;
use common::model::phone::Phone;
use common::model::validation::is_valid_email;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use rust_i18n::t;
use std::borrow::Cow;
use std::env;
use std::error::Error;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email {
    /// Names the kind of email in the log.
    pub kind: Cow<'static, str>,
    pub to: String,
    pub subject: String,
    pub body: String,
}

pub struct Smtp {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    /// Whoever answers an email writes to support.
    reply_to: Option<Mailbox>,
}

#[derive(Clone)]
pub enum Mailer {
    Smtp(Arc<Smtp>),
    /// Development: writes emails to the log.
    Log,
    /// Tests: keeps emails.
    Memory(Arc<Mutex<Vec<Email>>>),
    Disabled,
}

impl Mailer {
    pub fn from_env() -> Self {
        match smtp_from_env() {
            Ok(mailer) => mailer,
            Err(_) if is_local_env() => {
                tracing::info!("SMTP is not configured: emails are written to this log");
                Self::Log
            }
            Err(error) => {
                tracing::error!(action = "email.configure", %error, "SMTP is not configured: no email will be sent");
                Self::Disabled
            }
        }
    }

    pub async fn send(&self, email: Email) -> Result<(), SendError> {
        match self {
            Self::Smtp(smtp) => send_smtp(smtp, email).await?,
            Self::Log => tracing::info!("email\nTo: {}\nSubject: {}\n\n{}", email.to, email.subject, email.body),
            Self::Memory(emails) => emails.lock().expect("no test panicked while sending").push(email),
            Self::Disabled => {
                return Err(SendError {
                    retryable: true,
                    reason: "SMTP is not configured".into(),
                });
            }
        }
        Ok(())
    }
}

/// Never holds the mail server's own message, which can quote the address.
#[derive(Debug)]
pub struct SendError {
    pub retryable: bool,
    pub reason: String,
}

impl From<lettre::transport::smtp::Error> for SendError {
    fn from(error: lettre::transport::smtp::Error) -> Self {
        let reason = match error.status() {
            Some(code) => format!("the mail server answered {code}"),
            None if error.is_timeout() => "timeout".into(),
            None => "connection failed".into(),
        };
        // Bad credentials are a permanent error too, but ours to fix, and not the email's fault.
        let code = error.status().map(u16::from);
        Self {
            retryable: !error.is_permanent() || matches!(code, Some(530 | 535)),
            reason,
        }
    }
}

/// Receives answers to our emails, and what people write to us on WhatsApp.
pub fn support_email() -> Option<String> {
    env::var("SUPPORT_EMAIL").ok().filter(|address| is_valid_email(address))
}

fn reply_to() -> Option<Mailbox> {
    let address = support_email().and_then(|address| address.parse().ok());
    if address.is_none() {
        tracing::warn!(action = "email.configure", "SUPPORT_EMAIL has no valid address: answers go to SES_FROM_EMAIL");
    }
    address
}

fn smtp_from_env() -> Result<Mailer, Box<dyn Error>> {
    let var = |name: &str| env::var(name).map_err(|_| format!("{name} is not set"));
    let credentials = Credentials::new(var("SES_ACCESS_KEY_ID")?, var("SES_SECRET_ACCESS_KEY")?);
    let transport = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&var("SES_SMTP_HOST")?)?.credentials(credentials).build();
    Ok(Mailer::Smtp(Arc::new(Smtp {
        transport,
        from: var("SES_FROM_EMAIL")?.parse()?,
        reply_to: reply_to(),
    })))
}

async fn send_smtp(smtp: &Smtp, email: Email) -> Result<(), SendError> {
    smtp.transport.send(message(smtp.from.clone(), smtp.reply_to.clone(), email)?).await?;
    Ok(())
}

fn message(from: Mailbox, reply_to: Option<Mailbox>, email: Email) -> Result<Message, SendError> {
    let unusable = |reason: &str| SendError {
        retryable: false,
        reason: reason.into(),
    };
    let mut builder = Message::builder().from(from);
    if let Some(reply_to) = reply_to {
        builder = builder.reply_to(reply_to);
    }
    builder
        .to(email.to.parse().map_err(|_| unusable("invalid address"))?)
        .subject(email.subject)
        .header(ContentType::TEXT_PLAIN)
        .body(email.body)
        .map_err(|_| unusable("invalid message"))
}

pub fn confirmation(to: &str, name: &str, link: &str, locale: Locale) -> Email {
    let locale = locale.as_ref();
    Email {
        kind: "confirmation".into(),
        to: to.into(),
        subject: t!("confirmation.subject", locale = locale).into(),
        body: t!("confirmation.body", locale = locale, name = name, link = link).into(),
    }
}

/// Tells the owner of an address that someone tried to register with it.
pub fn already_registered(to: &str, name: &str, link: &str, locale: Locale) -> Email {
    let locale = locale.as_ref();
    Email {
        kind: "already_registered".into(),
        to: to.into(),
        subject: t!("already_registered.subject", locale = locale).into(),
        body: t!("already_registered.body", locale = locale, name = name, link = link).into(),
    }
}

pub fn password_reset(to: &str, name: &str, link: &str, locale: Locale) -> Email {
    let locale = locale.as_ref();
    Email {
        kind: "password_reset".into(),
        to: to.into(),
        subject: t!("password_reset.subject", locale = locale).into(),
        body: t!("password_reset.body", locale = locale, name = name, link = link).into(),
    }
}

pub fn invitation(to: &str, organisation: &str, link: &str, locale: Locale) -> Email {
    let locale = locale.as_ref();
    Email {
        kind: "invitation".into(),
        to: to.into(),
        subject: t!("invitation.subject", locale = locale, organisation = organisation).into(),
        body: t!("invitation.body", locale = locale, organisation = organisation, email = to, link = link).into(),
    }
}

/// Tells support what someone wrote to us on WhatsApp. In English, like the rest of the admin.
pub fn whatsapp_message(to: &str, message: &Incoming<'_>) -> Email {
    let sender = message.sender.as_ref().map_or("a hidden number", Phone::as_str);
    let written = match message.text {
        // Postgres cannot store this character.
        Some(text) => text.replace('\0', ""),
        None => format!("({}) Sapotea only forwards text.", message.kind),
    };
    let answer = match &message.sender {
        Some(phone) => format!("Answer from your own WhatsApp: https://wa.me/{}", phone.as_str().trim_start_matches('+')),
        None => "WhatsApp hides this person's number, so you cannot answer them.".into(),
    };
    Email {
        kind: "whatsapp_message".into(),
        to: to.into(),
        subject: format!("WhatsApp message from {sender}"),
        body: format!("{sender} wrote to Sapotea on WhatsApp:\n\n{written}\n\n--\n{answer}\nDo not reply to this email: they would not receive it."),
    }
}

/// The trimmed address, if it looks valid.
pub fn checked_email(email: &str) -> Result<&str, ApiError> {
    let email = email.trim();
    if is_valid_email(email) { Ok(email) } else { Err(ErrorCode::InvalidEmail.into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_go_to_support() {
        let email = password_reset("ada@example.com", "Ada", "https://x", Locale::En);
        let sent = message("no-reply@example.com".parse().unwrap(), "support@example.com".parse().ok(), email).unwrap();
        let headers = String::from_utf8(sent.formatted()).unwrap();
        assert!(headers.contains("From: no-reply@example.com\r\n") && headers.contains("Reply-To: support@example.com\r\n"), "{headers}");
    }

    #[test]
    fn emails_are_translated_and_filled_in() {
        for email in [confirmation, already_registered, password_reset] {
            let (fr, en) = (email("a@b.c", "Ada", "LINK", Locale::Fr), email("a@b.c", "Ada", "LINK", Locale::En));
            assert_ne!(fr.subject, en.subject);
            for body in [fr.body, en.body] {
                assert!(body.contains("Ada") && body.contains("LINK") && !body.contains("%{"), "{body}");
            }
        }
    }
}
