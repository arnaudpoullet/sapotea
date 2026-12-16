variable "project_id" {
  type = string
}

variable "region" {
  type    = string
  default = "europe-west1"
}

variable "state_bucket" {
  description = "Name of the bucket to create. Bucket names are unique across all of Google Cloud."
  type        = string
}
