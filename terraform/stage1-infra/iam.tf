# The running server.
resource "google_service_account" "runtime" {
  account_id   = "sapotea-runtime"
  display_name = "Cloud Run runtime"
  depends_on   = [google_project_service.apis]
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
  account_id   = "sapotea-scheduler"
  display_name = "Cloud Scheduler"
  depends_on   = [google_project_service.apis]
}

# CI, which applies both stages. Managing IAM makes it as powerful as an owner, so only main may use it.
resource "google_service_account" "deploy" {
  account_id   = "sapotea-deploy"
  display_name = "CI deploy"
  depends_on   = [google_project_service.apis]
}

resource "google_project_iam_member" "deploy" {
  for_each = toset([
    "roles/artifactregistry.admin",
    "roles/cloudscheduler.admin",
    "roles/iam.serviceAccountAdmin",
    "roles/iam.serviceAccountUser",
    "roles/iam.workloadIdentityPoolAdmin",
    "roles/logging.configWriter",
    "roles/monitoring.editor",
    "roles/resourcemanager.projectIamAdmin",
    "roles/run.admin",
    "roles/secretmanager.admin",
    "roles/serviceusage.serviceUsageAdmin",
    # Includes the Terraform state.
    "roles/storage.admin",
  ])
  project = var.project_id
  role    = each.value
  member  = google_service_account.deploy.member
}

# GitHub proves its identity to Google, so no key has to be stored.
resource "google_iam_workload_identity_pool" "github" {
  workload_identity_pool_id = "github-pool"
  depends_on                = [google_project_service.apis]
}

resource "google_iam_workload_identity_pool_provider" "github" {
  workload_identity_pool_id          = google_iam_workload_identity_pool.github.workload_identity_pool_id
  workload_identity_pool_provider_id = "github-provider"
  attribute_mapping = {
    "google.subject"       = "assertion.sub"
    "attribute.repository" = "assertion.repository"
  }
  attribute_condition = "assertion.repository == '${var.github_repo}' && assertion.ref == 'refs/heads/main'"

  oidc {
    issuer_uri = "https://token.actions.githubusercontent.com"
  }
}

resource "google_service_account_iam_member" "deploy_from_github" {
  service_account_id = google_service_account.deploy.name
  role               = "roles/iam.workloadIdentityUser"
  member             = "principalSet://iam.googleapis.com/${google_iam_workload_identity_pool.github.name}/attribute.repository/${var.github_repo}"
}

output "deploy_service_account" {
  value = google_service_account.deploy.email
}

output "wif_provider" {
  value = google_iam_workload_identity_pool_provider.github.name
}
