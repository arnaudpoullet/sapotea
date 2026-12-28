# CI, which applies every stage. Managing IAM makes it as powerful as an owner of both environments, so only
# their two branches may use it.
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
  attribute_condition = "assertion.repository == '${var.github_repo}' && assertion.ref in ['refs/heads/staging', 'refs/heads/production']"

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
