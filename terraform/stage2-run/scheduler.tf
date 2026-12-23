resource "google_cloud_scheduler_job" "send_emails" {
  name             = "sapotea-send-emails"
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
