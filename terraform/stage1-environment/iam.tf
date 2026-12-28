# The running server. It can't read the other environment's secrets or images.
resource "google_service_account" "runtime" {
  account_id   = "${local.prefix}-runtime"
  display_name = "Cloud Run runtime, ${var.environment}"
}

resource "google_secret_manager_secret_iam_member" "runtime" {
  for_each  = google_secret_manager_secret.secrets
  secret_id = each.value.id
  role      = "roles/secretmanager.secretAccessor"
  member    = google_service_account.runtime.member
}

resource "google_storage_bucket_iam_member" "runtime_assets" {
  bucket = google_storage_bucket.assets.name
  role   = "roles/storage.objectUser"
  member = google_service_account.runtime.member
}

# Cloud Scheduler. It needs no role: the server checks its token.
resource "google_service_account" "scheduler" {
  account_id   = "${local.prefix}-scheduler"
  display_name = "Cloud Scheduler, ${var.environment}"
}
