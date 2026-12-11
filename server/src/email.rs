use crate::error::ApiError;
use crate::is_local_env;
use crate::observe::email_domain;
use common::model::enums::Locale;
use common::model::error::ErrorCode;
use common::model::validation::is_valid_email;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use rust_i18n::t;
use std::env;
use std::error::Error;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email {
    /// Names the kind of email in the log.
    pub kind: &'static str,
    pub to: String,
    pub subject: String,
    pub body: String,
}

pub struct Smtp {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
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

    /// Sending is best effort: a failure is logged and the user can ask again.
    pub async fn send(&self, email: Email) {
        match self {
            Self::Smtp(smtp) => {
                let domain = email_domain(&email.to).to_owned();
                let kind = email.kind;
                match send_smtp(smtp, email).await {
                    Ok(()) => tracing::info!(kind, email_domain = domain, "email sent"),
                    Err(error) => tracing::error!(action = "email.send", kind, email_domain = domain, %error, "email not sent"),
                }
            }
            Self::Log => tracing::info!("email\nTo: {}\nSubject: {}\n\n{}", email.to, email.subject, email.body),
            Self::Memory(emails) => emails.lock().expect("no test panicked while sending").push(email),
            Self::Disabled => tracing::error!(action = "email.send", kind = email.kind, "email not sent: SMTP is not configured"),
        }
    }
}

fn smtp_from_env() -> Result<Mailer, Box<dyn Error>> {
    let var = |name: &str| env::var(name).map_err(|_| format!("{name} is not set"));
    let credentials = Credentials::new(var("SES_ACCESS_KEY_ID")?, var("SES_SECRET_ACCESS_KEY")?);
    let transport = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&var("SES_SMTP_HOST")?)?.credentials(credentials).build();
    Ok(Mailer::Smtp(Arc::new(Smtp {
        transport,
        from: var("SES_FROM_EMAIL")?.parse()?,
    })))
}

async fn send_smtp(smtp: &Smtp, email: Email) -> Result<(), Box<dyn Error + Send + Sync>> {
    let message = Message::builder()
        .from(smtp.from.clone())
        .to(email.to.parse()?)
        .subject(email.subject)
        .header(ContentType::TEXT_PLAIN)
        .body(email.body)?;
    smtp.transport.send(message).await?;
    Ok(())
}

pub fn confirmation(to: &str, name: &str, link: &str, locale: Locale) -> Email {
    let locale = locale.as_ref();
    Email {
        kind: "confirmation",
        to: to.into(),
        subject: t!("confirmation.subject", locale = locale).into(),
        body: t!("confirmation.body", locale = locale, name = name, link = link).into(),
    }
}

/// Tells the owner of an address that someone tried to register with it.
pub fn already_registered(to: &str, name: &str, link: &str, locale: Locale) -> Email {
    let locale = locale.as_ref();
    Email {
        kind: "already_registered",
        to: to.into(),
        subject: t!("already_registered.subject", locale = locale).into(),
        body: t!("already_registered.body", locale = locale, name = name, link = link).into(),
    }
}

pub fn password_reset(to: &str, name: &str, link: &str, locale: Locale) -> Email {
    let locale = locale.as_ref();
    Email {
        kind: "password_reset",
        to: to.into(),
        subject: t!("password_reset.subject", locale = locale).into(),
        body: t!("password_reset.body", locale = locale, name = name, link = link).into(),
    }
}

pub fn invitation(to: &str, organisation: &str, link: &str, locale: Locale) -> Email {
    let locale = locale.as_ref();
    Email {
        kind: "invitation",
        to: to.into(),
        subject: t!("invitation.subject", locale = locale, organisation = organisation).into(),
        body: t!("invitation.body", locale = locale, organisation = organisation, email = to, link = link).into(),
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
