//! Talking to Google and Facebook: the OAuth 2 authorization-code flow.

use common::model::enums::SocialProvider;
use reqwest::{Client, Url};
use serde::Deserialize;
use std::collections::HashMap;
use std::env;
use std::time::Duration;
use strum::IntoEnumIterator;

const TIMEOUT: Duration = Duration::from_secs(10);

/// The providers with credentials. The others are not offered.
#[derive(Default)]
pub struct Social {
    client: Client,
    providers: HashMap<SocialProvider, Endpoints>,
}

pub struct Endpoints {
    pub client_id: String,
    pub client_secret: String,
    pub authorize_url: String,
    pub token_url: String,
    pub profile_url: String,
    pub scope: &'static str,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

/// Google's field names, then Facebook's.
#[derive(Debug, Deserialize)]
pub struct Profile {
    #[serde(alias = "sub")]
    pub id: String,
    pub email: Option<String>,
    email_verified: Option<bool>,
    #[serde(alias = "given_name")]
    pub first_name: Option<String>,
    #[serde(alias = "family_name")]
    pub last_name: Option<String>,
}

impl Profile {
    /// The address, if the provider vouches for it. Facebook only shares confirmed ones.
    pub fn verified_email(&self, provider: SocialProvider) -> Option<&str> {
        let verified = match provider {
            SocialProvider::Google => self.email_verified == Some(true),
            SocialProvider::Facebook => true,
        };
        self.email.as_deref().filter(|_| verified)
    }
}

impl Social {
    pub fn new(providers: HashMap<SocialProvider, Endpoints>) -> Self {
        let client = Client::builder()
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("the HTTP client is valid");
        Self { client, providers }
    }

    pub fn from_env() -> Self {
        let var = |name: &str| env::var(name).ok().filter(|value| !value.is_empty());
        let providers = SocialProvider::iter().filter_map(|provider| {
            let (id, secret) = match provider {
                SocialProvider::Google => ("GOOGLE_CLIENT_ID", "GOOGLE_CLIENT_SECRET"),
                SocialProvider::Facebook => ("FACEBOOK_APP_ID", "FACEBOOK_APP_SECRET"),
            };
            Some((provider, endpoints(provider, var(id)?, var(secret)?)))
        });
        Self::new(providers.collect())
    }

    pub fn available(&self) -> Vec<SocialProvider> {
        SocialProvider::iter().filter(|provider| self.providers.contains_key(provider)).collect()
    }

    /// Where to send the user to sign in.
    pub fn authorize_url(&self, provider: SocialProvider, redirect_uri: &str, state: &str) -> Option<Url> {
        let endpoints = self.providers.get(&provider)?;
        let parameters = [
            ("client_id", endpoints.client_id.as_str()),
            ("redirect_uri", redirect_uri),
            ("response_type", "code"),
            ("scope", endpoints.scope),
            ("state", state),
        ];
        Url::parse_with_params(&endpoints.authorize_url, parameters).ok()
    }

    /// Trades the code for the user's profile. The provider only accepts a code made for
    /// our credentials, so the profile needs no further proof.
    pub async fn profile(&self, provider: SocialProvider, redirect_uri: &str, code: &str) -> Result<Profile, reqwest::Error> {
        let endpoints = &self.providers[&provider];
        let form = [
            ("client_id", endpoints.client_id.as_str()),
            ("client_secret", endpoints.client_secret.as_str()),
            ("code", code),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect_uri),
        ];
        let response = self.client.post(&endpoints.token_url).form(&form).send().await?;
        let token: Token = response.error_for_status()?.json().await?;
        let response = self.client.get(&endpoints.profile_url).bearer_auth(token.access_token).send().await?;
        response.error_for_status()?.json().await
    }
}

fn endpoints(provider: SocialProvider, client_id: String, client_secret: String) -> Endpoints {
    let (authorize_url, token_url, profile_url, scope) = match provider {
        SocialProvider::Google => (
            "https://accounts.google.com/o/oauth2/v2/auth?prompt=select_account",
            "https://oauth2.googleapis.com/token",
            "https://openidconnect.googleapis.com/v1/userinfo",
            "openid email profile",
        ),
        SocialProvider::Facebook => (
            "https://www.facebook.com/v25.0/dialog/oauth",
            "https://graph.facebook.com/v25.0/oauth/access_token",
            "https://graph.facebook.com/v25.0/me?fields=id,email,first_name,last_name",
            "email",
        ),
    };
    Endpoints {
        client_id,
        client_secret,
        authorize_url: authorize_url.into(),
        token_url: token_url.into(),
        profile_url: profile_url.into(),
        scope,
    }
}
