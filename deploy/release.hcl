# BuildKit shares common layers across all four release targets.
variable "BINARIES" {}
variable "REPOSITORY" {}
variable "REVISION" {}
variable "VERSION" {}
variable "BUN_VERSION" {}
variable "RUST_IMAGE" { default = "rust:bookworm" }
variable "AUTH_SCHEMA" {}
variable "DASHBOARD_SCHEMA" {}
variable "PACKAGES_WEEK" {}

group "default" {
  targets = ["auth", "dashboard", "code-check", "proxy"]
}

target "base" {
  context    = "."
  dockerfile = "deploy/Dockerfile"
  platforms  = ["linux/amd64"]
  contexts = { release-binaries = BINARIES }
  args = { BUN_VERSION = BUN_VERSION, RUST_IMAGE = RUST_IMAGE, PACKAGES_WEEK = PACKAGES_WEEK }
  labels = {
    "org.opencontainers.image.source"   = "https://github.com/${REPOSITORY}"
    "org.opencontainers.image.revision" = REVISION
    "org.opencontainers.image.version"  = VERSION
  }
}

target "auth" {
  inherits = ["base"]
  target = "native-auth"
  tags = ["homelab-release/auth:built"]
  labels = { "io.homelab.auth-schema" = AUTH_SCHEMA }
  cache-from = ["type=registry,ref=ghcr.io/${REPOSITORY}/auth:buildcache"]
  cache-to = ["type=registry,ref=ghcr.io/${REPOSITORY}/auth:buildcache,mode=min"]
}

target "dashboard" {
  inherits = ["base"]
  target = "native-backend"
  tags = ["homelab-release/homelab:built"]
  labels = { "io.homelab.dashboard-schema" = DASHBOARD_SCHEMA }
  cache-from = ["type=registry,ref=ghcr.io/${REPOSITORY}/dashboard:buildcache"]
  cache-to = ["type=registry,ref=ghcr.io/${REPOSITORY}/dashboard:buildcache,mode=min"]
}

target "code-check" {
  inherits = ["base"]
  target = "native-code-check"
  tags = ["homelab-release/code-check:built"]
  cache-from = ["type=registry,ref=ghcr.io/${REPOSITORY}/code-check:buildcache"]
  cache-to = ["type=registry,ref=ghcr.io/${REPOSITORY}/code-check:buildcache,mode=min"]
}

target "proxy" {
  inherits = ["base"]
  dockerfile = "deploy/browser-proxy/Dockerfile"
  tags = ["homelab-release/mira-browser-proxy:built"]
  cache-from = ["type=registry,ref=ghcr.io/${REPOSITORY}/mira-browser-proxy:buildcache"]
  cache-to = ["type=registry,ref=ghcr.io/${REPOSITORY}/mira-browser-proxy:buildcache,mode=min"]
}
