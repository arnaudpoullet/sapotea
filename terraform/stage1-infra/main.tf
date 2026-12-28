# What rarely changes. A person applies it the first time, because it creates the identity that CI deploys with.

locals {
  apis = [
    "artifactregistry.googleapis.com",
    "cloudresourcemanager.googleapis.com",
    "cloudscheduler.googleapis.com",
    "iam.googleapis.com",
    "iamcredentials.googleapis.com",
    "logging.googleapis.com",
    "monitoring.googleapis.com",
    "run.googleapis.com",
    "secretmanager.googleapis.com",
    "sts.googleapis.com",
  ]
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

resource "google_project_service" "apis" {
  for_each           = toset(local.apis)
  service            = each.value
  disable_on_destroy = false
}

resource "google_artifact_registry_repository" "images" {
  repository_id = "sapotea"
  format        = "DOCKER"
  location      = var.region

  # Each deployment adds an image. Keeping the latest ones allows a rollback.
  cleanup_policies {
    id     = "keep-recent"
    action = "KEEP"
    most_recent_versions {
      keep_count = 10
    }
  }
  cleanup_policies {
    id     = "delete-old"
    action = "DELETE"
    condition {
      older_than = "30d"
    }
  }

  depends_on = [google_project_service.apis]
}

resource "google_secret_manager_secret" "secrets" {
  for_each  = toset(local.secrets)
  secret_id = "sapotea-${each.value}"

  replication {
    auto {}
  }

  depends_on = [google_project_service.apis]
}

# Uploaded images. Private: the server serves them.
resource "google_storage_bucket" "assets" {
  name                        = "${var.project_id}-assets"
  location                    = var.region
  uniform_bucket_level_access = true
  public_access_prevention    = "enforced"

  depends_on = [google_project_service.apis]
}

output "region" {
  value = var.region
}

output "image_base" {
  value = "${google_artifact_registry_repository.images.registry_uri}/server"
}
