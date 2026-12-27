use crate::session::error_text;
use common::client;
use common::model::audit::AuditEntry;
use common::model::error::ErrorCode;
use common::routes::abs_audit;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::web_sys::js_sys::Date;
use leptos::web_sys::js_sys::wasm_bindgen::JsValue;
use ui::style::BUTTON;

const MILLIS_PER_SECOND: f64 = 1000.0;

fn local_time(seconds: i64) -> String {
    let date = Date::new(&JsValue::from_f64(seconds as f64 * MILLIS_PER_SECOND));
    date.to_locale_string("en-GB", &JsValue::UNDEFINED).into()
}

#[component]
pub fn AuditPage() -> impl IntoView {
    let page = RwSignal::new(0_i64);
    let entries = RwSignal::new(Vec::<AuditEntry>::new());
    let error = RwSignal::new(None::<ErrorCode>);
    Effect::new(move |_| {
        let wanted = page.get();
        spawn_local(async move {
            let result = client::get(&abs_audit(wanted, None)).await;
            // An older answer must not replace a newer page.
            if page.try_get_untracked() != Some(wanted) {
                return;
            }
            match result {
                Ok(loaded) => entries.set(loaded),
                Err(code) => error.set(Some(code)),
            }
        });
    });
    let row = |entry: AuditEntry| {
        view! {
            <tr class="border-t border-ink/30">
                <td class="p-2">{local_time(entry.at)}</td>
                <td class="p-2">{entry.actor.unwrap_or_else(|| "Deleted account".to_owned())}</td>
                <td class="p-2">{entry.action.as_ref().replace('_', " ")}</td>
                <td class="p-2">{entry.organisation}</td>
                <td class="p-2">{entry.site}</td>
                <td class="p-2">{entry.subject}</td>
                <td class="p-2">{entry.detail}</td>
            </tr>
        }
    };
    view! {
        <h1 class="text-3xl">"Audit log"</h1>
        <div class="my-4 overflow-x-auto">
            <table class="text-left">
                <thead>
                    <tr>
                        <th class="p-2">"When"</th>
                        <th class="p-2">"Who"</th>
                        <th class="p-2">"What"</th>
                        <th class="p-2">"Carrier"</th>
                        <th class="p-2">"Site"</th>
                        <th class="p-2">"Member"</th>
                        <th class="p-2">"Details"</th>
                    </tr>
                </thead>
                <tbody>{move || entries.get().into_iter().map(row).collect_view()}</tbody>
            </table>
        </div>
        <div class="flex gap-4">
            <button class=BUTTON disabled=move || page.get() == 0 on:click=move |_| page.update(|page| *page -= 1)>"Newer"</button>
            <button class=BUTTON disabled=move || entries.with(Vec::is_empty) on:click=move |_| page.update(|page| *page += 1)>"Older"</button>
        </div>
        <p role="alert">{move || error.get().map(error_text)}</p>
    }
}
