//! Pretends to be a provider, in a test environment. A parcel moves when its webhook or an admin says so.

use super::{Found, WebhookError};
use axum::http::HeaderMap;
use common::model::enums::InboundStatus;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

pub const KEY_HEADER: &str = "x-stub-key";
/// Not a secret: the stub only runs where the data is fake.
pub const KEY: &str = "stub";
const ID_PREFIX: &str = "stub-";

/// Statuses by id. Lost when the server stops, like everything about a parcel that nobody sent.
#[derive(Default)]
pub struct Stub(Mutex<HashMap<String, InboundStatus>>);

#[derive(Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub status: InboundStatus,
}

pub fn id_of(number: &str) -> String {
    format!("{ID_PREFIX}{number}")
}

impl Stub {
    fn statuses(&self) -> std::sync::MutexGuard<'_, HashMap<String, InboundStatus>> {
        self.0.lock().expect("no thread panics while it holds the statuses")
    }

    pub fn register(&self, number: &str) -> Found {
        let provider_id = id_of(number);
        let status = *self.statuses().entry(provider_id.clone()).or_insert(InboundStatus::Waiting);
        Found { provider_id, status }
    }

    pub fn fetch(&self, numbers: &[String]) -> Vec<Found> {
        let statuses = self.statuses();
        let found = numbers.iter().map(|number| id_of(number));
        found
            .filter_map(|provider_id| {
                statuses.get(&provider_id).map(|status| Found {
                    status: *status,
                    provider_id: provider_id.clone(),
                })
            })
            .collect()
    }

    pub fn pretend(&self, found: &Found) {
        self.statuses().insert(found.provider_id.clone(), found.status);
    }

    pub fn stop(&self, provider_id: &str) {
        self.statuses().remove(provider_id);
    }

    pub fn read_webhook(&self, headers: &HeaderMap, body: &[u8]) -> Result<String, WebhookError> {
        if headers.get(KEY_HEADER).is_none_or(|key| key != KEY) {
            return Err(WebhookError::Forged);
        }
        let event: Event = serde_json::from_slice(body).map_err(|_| WebhookError::Unreadable)?;
        if let Some(status) = self.statuses().get_mut(&event.id) {
            *status = event.status;
        }
        Ok(event.id)
    }
}
