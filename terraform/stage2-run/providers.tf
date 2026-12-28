terraform {
  required_version = ">= 1.10"
  required_providers {
    google = {
      source  = "hashicorp/google"
      version = "~> 8.0"
    }
  }

  # The bucket and the prefix come from the command: each environment has its own state.
  backend "gcs" {}
}

provider "google" {
  project = var.project_id
  region  = var.region
}
