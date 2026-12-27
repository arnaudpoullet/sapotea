//! Calls that a page makes to the API, one at a time.

use common::model::error::ErrorCode;
use leptos::prelude::*;
use leptos::task::spawn_local;

/// The user may leave the page before an answer arrives, hence every `try_set`.
#[derive(Clone, Copy)]
pub struct Action {
    pub pending: RwSignal<bool>,
    pub error: RwSignal<Option<ErrorCode>>,
}

impl Default for Action {
    fn default() -> Self {
        Self {
            pending: RwSignal::new(false),
            error: RwSignal::new(None),
        }
    }
}

impl Action {
    /// Does nothing while an earlier call is running.
    pub fn run<T: 'static>(self, call: impl Future<Output = Result<T, ErrorCode>> + 'static, done: impl FnOnce(T) + 'static) {
        if self.pending.get_untracked() {
            return;
        }
        self.pending.set(true);
        self.error.set(None);
        spawn_local(async move {
            let result = call.await;
            if self.pending.try_set(false).is_some() {
                return;
            }
            match result {
                Ok(value) => done(value),
                Err(code) => self.error.set(Some(code)),
            }
        });
    }

    /// Fills `target`, whatever else is running.
    pub fn load<T: Send + Sync + 'static>(self, call: impl Future<Output = Result<T, ErrorCode>> + 'static, target: RwSignal<Option<T>>) {
        spawn_local(async move {
            match call.await {
                Ok(loaded) => drop(target.try_set(Some(loaded))),
                Err(code) => drop(self.error.try_set(Some(code))),
            }
        });
    }
}
