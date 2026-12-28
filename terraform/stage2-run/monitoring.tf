resource "google_monitoring_notification_channel" "email" {
  display_name = "Sapotea ${var.environment} alerts"
  type         = "email"
  labels = {
    email_address = var.alert_email
  }
}

# The server logs every unexpected failure as an error, and Cloud Scheduler every call that fails.
resource "google_monitoring_alert_policy" "errors" {
  display_name = "Sapotea ${var.environment} errors"
  combiner     = "OR"

  conditions {
    display_name = "An error was logged"
    condition_matched_log {
      filter = <<-EOT
        severity>=ERROR
        (
          (resource.type="cloud_run_revision" AND resource.labels.service_name="${google_cloud_run_v2_service.server.name}")
          OR (resource.type="cloud_scheduler_job" AND resource.labels.job_id="${google_cloud_scheduler_job.send_emails.name}")
        )
      EOT
    }
  }

  alert_strategy {
    # One email per hour at most, however many errors.
    notification_rate_limit {
      period = "3600s"
    }
    auto_close = "86400s"
  }

  notification_channels = [google_monitoring_notification_channel.email.id]
}
