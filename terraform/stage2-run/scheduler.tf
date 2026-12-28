resource "google_cloud_scheduler_job" "send_emails" {
  name             = "${local.prefix}-send-emails"
  schedule         = "* * * * *"
  time_zone        = "Etc/UTC"
  attempt_deadline = "120s"

  # The next run is the retry.
  retry_config {
    retry_count = 0
  }

  http_target {
    http_method = "POST"
    # ABS_SEND_EMAILS in common/src/routes.rs. Google's own address works before the domain does.
    uri = "${google_cloud_run_v2_service.server.uri}/api/tasks/send-emails"

    oidc_token {
      service_account_email = data.google_service_account.scheduler.email
      # What the server expects, whatever address is called.
      audience = local.base_url
    }
  }
}

resource "google_cloud_scheduler_job" "expire_requests" {
  name             = "${local.prefix}-expire-requests"
  schedule         = "*/5 * * * *"
  time_zone        = "Etc/UTC"
  attempt_deadline = "120s"

  # The next run is the retry.
  retry_config {
    retry_count = 0
  }

  http_target {
    http_method = "POST"
    # ABS_EXPIRE_REQUESTS in common/src/routes.rs. Google's own address works before the domain does.
    uri = "${google_cloud_run_v2_service.server.uri}/api/tasks/expire-requests"

    oidc_token {
      service_account_email = data.google_service_account.scheduler.email
      # What the server expects, whatever address is called.
      audience = local.base_url
    }
  }
}

resource "google_cloud_scheduler_job" "update_tracking" {
  name             = "${local.prefix}-update-tracking"
  schedule         = "17 * * * *"
  time_zone        = "Etc/UTC"
  attempt_deadline = "120s"

  # The next run is the retry.
  retry_config {
    retry_count = 0
  }

  http_target {
    http_method = "POST"
    # ABS_UPDATE_TRACKING in common/src/routes.rs. Google's own address works before the domain does.
    uri = "${google_cloud_run_v2_service.server.uri}/api/tasks/update-tracking"

    oidc_token {
      service_account_email = data.google_service_account.scheduler.email
      # What the server expects, whatever address is called.
      audience = local.base_url
    }
  }
}
