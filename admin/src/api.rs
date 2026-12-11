use common::model::health::HealthResponse;
use common::routes::ABS_HEALTH;
use gloo_net::Error;
use gloo_net::http::Request;

pub async fn health() -> Result<HealthResponse, Error> {
    let response = Request::get(ABS_HEALTH).send().await?;
    if !response.ok() {
        return Err(Error::GlooError(format!("status {}", response.status())));
    }
    response.json().await
}
