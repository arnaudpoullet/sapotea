variable "project_id" {
  type = string
}

variable "region" {
  type    = string
  default = "europe-west1"
}

variable "image" {
  description = "The image to run, with its tag."
  type        = string
}

variable "domain" {
  description = "Public domain, such as example.com."
  type        = string

  # An unset GitHub variable arrives as an empty string.
  validation {
    condition     = can(regex("^[a-z0-9-]+([.][a-z0-9-]+)+$", var.domain))
    error_message = "domain must be a bare domain name."
  }
}

variable "email_from" {
  description = "Sender of our emails. SES must have verified it."
  type        = string

  validation {
    condition     = strcontains(var.email_from, "@")
    error_message = "email_from must be an email address."
  }
}

variable "ses_smtp_host" {
  type    = string
  default = "email-smtp.eu-west-1.amazonaws.com"
}

variable "alert_email" {
  description = "Who is told when something fails."
  type        = string

  validation {
    condition     = strcontains(var.alert_email, "@")
    error_message = "alert_email must be an email address."
  }
}

variable "social_providers" {
  description = "Among google and facebook. Add one once its secrets have values: Cloud Run refuses to start without them."
  type        = set(string)
  default     = []

  validation {
    condition     = length(setsubtract(var.social_providers, ["google", "facebook"])) == 0
    error_message = "social_providers may only contain google and facebook."
  }
}

variable "whatsapp_enabled" {
  description = "Set to true once the WhatsApp secrets have values: Cloud Run refuses to start without them."
  type        = bool
  default     = false
}

variable "environment" {
  description = "In staging, admins can pretend that money or a parcel arrived. Never use staging where real people buy."
  type        = string
  default     = "production"

  validation {
    condition     = contains(["production", "staging"], var.environment)
    error_message = "environment must be production or staging."
  }
}

variable "trackingmore_enabled" {
  description = "Set to true once the TrackingMore secrets have values: Cloud Run refuses to start without them."
  type        = bool
  default     = false
}

variable "support_email" {
  description = "Receives answers to our emails, and what people write to us on WhatsApp."
  type        = string
  default     = "contact@sapotea.com"
}

variable "payment_orange_money_number" {
  description = "Our Orange Money number, with its country code. Customers pay to it, and see it."
  type        = string
  default     = ""
}

variable "payment_wave_number" {
  description = "Our Wave number, with its country code. Customers pay to it, and see it."
  type        = string
  default     = ""
}
