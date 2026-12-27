//! Where the device is.

use common::model::request::Position;

/// Asks the browser, which asks the user. `None` if either refuses.
#[cfg(feature = "hydrate")]
pub fn locate(done: impl Fn(Option<Position>) + Clone + 'static) {
    use leptos::prelude::window;
    use wasm_bindgen::prelude::Closure;
    use wasm_bindgen::{JsCast, JsValue};
    use web_sys::Position as Found;

    const E6: f64 = 1_000_000.0;

    let Ok(geolocation) = window().navigator().geolocation() else {
        return done(None);
    };
    let (on_success, on_error) = (done.clone(), done.clone());
    let success = Closure::once_into_js(move |found: Found| {
        let coordinates = found.coords();
        let e6 = |degrees: f64| (degrees * E6).round() as i32;
        on_success(Some(Position {
            latitude_e6: e6(coordinates.latitude()),
            longitude_e6: e6(coordinates.longitude()),
        }));
    });
    let error = Closure::once_into_js(move |_: JsValue| on_error(None));
    if geolocation.get_current_position_with_error_callback(success.unchecked_ref(), Some(error.unchecked_ref())).is_err() {
        done(None);
    }
}

/// The server has no device.
#[cfg(not(feature = "hydrate"))]
pub fn locate(_: impl Fn(Option<Position>) + Clone + 'static) {}
