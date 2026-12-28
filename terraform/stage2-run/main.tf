# What changes with each deployment.

locals {
  # Everything of an environment starts with it.
  prefix   = "sapotea-${var.environment}"
  base_url = "https://${var.domain}"

  social_secrets = {
    google   = ["GOOGLE_CLIENT_ID", "GOOGLE_CLIENT_SECRET"]
    facebook = ["FACEBOOK_APP_ID", "FACEBOOK_APP_SECRET"]
  }
  whatsapp_secrets = [
    "WHATSAPP_ACCESS_TOKEN",
    "WHATSAPP_APP_SECRET",
    "WHATSAPP_NUMBER",
    "WHATSAPP_PHONE_NUMBER_ID",
    "WHATSAPP_VERIFY_TOKEN",
  ]
  trackingmore_secrets = ["TRACKINGMORE_API_KEY", "TRACKINGMORE_WEBHOOK_SECRET"]
  # The secret of DATABASE_URL is sapotea-production-database_url.
  secrets = toset(concat(
    ["DATABASE_URL", "COOKIE_KEY", "JWT_SECRET", "SES_ACCESS_KEY_ID", "SES_SECRET_ACCESS_KEY"],
    flatten([for provider in var.social_providers : local.social_secrets[provider]]),
    var.whatsapp_enabled ? local.whatsapp_secrets : [],
    var.trackingmore_enabled ? local.trackingmore_secrets : [],
  ))
  is_staging = var.environment == "staging"
  settings = merge({
    ASSETS_BUCKET               = "${var.project_id}-${var.environment}-assets"
    BASE_URL                    = local.base_url
    PAYMENT_ORANGE_MONEY_NUMBER = var.payment_orange_money_number
    PAYMENT_WAVE_NUMBER         = var.payment_wave_number
    SCHEDULER_SERVICE_ACCOUNT   = data.google_service_account.scheduler.email
    SES_FROM_EMAIL              = var.email_from
    SES_SMTP_HOST               = var.ses_smtp_host
    SUPPORT_EMAIL               = var.support_email
  }, local.is_staging ? { ENV = "staging" } : {})
}

data "google_service_account" "runtime" {
  account_id = "${local.prefix}-runtime"
}

data "google_service_account" "scheduler" {
  account_id = "${local.prefix}-scheduler"
}

resource "google_cloud_run_v2_service" "server" {
  name     = local.prefix
  location = var.region

  template {
    service_account = data.google_service_account.runtime.email

    scaling {
      min_instance_count = 0
      # Each opens up to 7 database connections. The fake tracking provider keeps its parcels in memory.
      max_instance_count = local.is_staging ? 1 : 3
    }

    containers {
      image = var.image

      ports {
        # HTTP/2 without TLS, which Cloud Run handles.
        name           = "h2c"
        container_port = 3000
      }

      resources {
        limits = {
          cpu    = "1"
          memory = "256Mi"
        }
        # Request-based billing: no CPU between requests.
        cpu_idle = true
      }

      dynamic "env" {
        for_each = local.settings
        content {
          name  = env.key
          value = env.value
        }
      }

      dynamic "env" {
        for_each = local.secrets
        content {
          name = env.value
          value_source {
            secret_key_ref {
              secret  = "${local.prefix}-${lower(env.value)}"
              version = "latest"
            }
          }
        }
      }
    }
  }
}

# Anyone may visit.
resource "google_cloud_run_v2_service_iam_member" "public" {
  name     = google_cloud_run_v2_service.server.name
  location = var.region
  role     = "roles/run.invoker"
  member   = "allUsers"
}

output "service_url" {
  value = google_cloud_run_v2_service.server.uri
}
