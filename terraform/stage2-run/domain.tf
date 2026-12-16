# The deploy service account must be a verified owner of the domain, in Google Search Console.
resource "google_cloud_run_domain_mapping" "main" {
  name     = var.domain
  location = var.region

  metadata {
    namespace = var.project_id
  }

  spec {
    route_name = google_cloud_run_v2_service.server.name
  }
}

output "dns_records" {
  description = "To create where the domain's DNS is managed. Google then issues the certificate."
  value       = google_cloud_run_domain_mapping.main.status[0].resource_records
}
