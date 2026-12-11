variable "project_id" {
  type = string
}

variable "region" {
  type    = string
  default = "europe-west1"
}

variable "github_repo" {
  description = "The only repository allowed to deploy, as owner/name."
  type        = string
}
