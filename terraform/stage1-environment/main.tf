# What each environment has of its own, before its first deployment: a person has to add the secrets' values.

locals {
  prefix = "sapotea-${var.environment}"
  # Only the containers: a person adds the values.
  secrets = [
    "cookie_key",
    "database_url",
    "facebook_app_id",
    "facebook_app_secret",
    "google_client_id",
    "google_client_secret",
    "jwt_secret",
    "ses_access_key_id",
    "ses_secret_access_key",
    "trackingmore_api_key",
    "trackingmore_webhook_secret",
    "whatsapp_access_token",
    "whatsapp_app_secret",
    "whatsapp_number",
    "whatsapp_phone_number_id",
    "whatsapp_verify_token",
  ]
}

resource "google_secret_manager_secret" "secrets" {
  for_each  = toset(local.secrets)
  secret_id = "${local.prefix}-${each.value}"

  replication {
    auto {}
  }
}

# Uploaded images. Private: the server serves them.
resource "google_storage_bucket" "assets" {
  name                        = "${var.project_id}-${var.environment}-assets"
  location                    = var.region
  uniform_bucket_level_access = true
  public_access_prevention    = "enforced"
}
