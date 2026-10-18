# freeports-backend — development targets.
#
# Naming rule, as in the rest of the workspace: `<what>` alone does everything of that kind,
# `<what>-<which>` one slice of it (`test` = `test-unit` + `test-integration`). `make help` lists
# every target with the comment after its `##`.

CARGO ?= cargo
# Arguments passed to the binary by `make run`, e.g. `make run ARGS="--port 8080"`.
ARGS ?=
# The container engine; podman works for `image`, `image-save` and `check-image`.
CONTAINER ?= docker
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
IMAGE ?= freeports-backend:$(VERSION)
# helm runs in its official container: nothing to install.
HELM ?= $(CONTAINER) run --rm -v $(CURDIR)/deploy/helm:/charts:ro -w /charts alpine/helm:3.18.4
HELM_SOURCES = --set settings.sources.output=/data/output --set settings.sources.input_db=/data/input-db
DIST = dist

.PHONY: help all build build-release run test test-unit test-integration lint fmt fmt-check \
        pre-commit image image-save dist check check-image check-helm check-compose check-truenas \
        check-truenas-run truenas ci clean

help: ## list the targets
	@grep -hE '^[a-zA-Z_-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-18s %s\n", $$1, $$2}'

all: fmt-check lint test build ## everything a change has to pass

build: ## debug build
	$(CARGO) build

build-release: ## optimised build
	$(CARGO) build --release

run: ## start the node (configuration from file, environment, or ARGS)
	$(CARGO) run -- $(ARGS)

test: test-unit test-integration ## every test

test-unit: ## unit tests (the `mod tests` inside src/)
	$(CARGO) test --lib --bins

test-integration: ## integration tests (tests/*.rs)
	$(CARGO) test --test '*'

lint: ## clippy, warnings are errors
	$(CARGO) clippy --all-targets -- -D warnings

fmt: ## format the code
	$(CARGO) fmt

fmt-check: ## check formatting without changing anything
	$(CARGO) fmt --check

pre-commit: fmt-check lint test ## the fast gate for a commit hook

image: ## container image freeports-backend:<version>, built locally, never pushed
	$(CONTAINER) build -t $(IMAGE) .

image-save: image ## the image as a file, to `docker load` on another machine (a NAS)
	mkdir -p $(DIST)
	$(CONTAINER) save $(IMAGE) | gzip > $(DIST)/freeports-backend-$(VERSION)-image.tar.gz

dist: ## static Linux x86_64 binary in dist/, taken from the image's build stage
	mkdir -p $(DIST)
	$(CONTAINER) build --target build -t freeports-backend:build .
	id=$$($(CONTAINER) create freeports-backend:build) && { \
	  $(CONTAINER) cp $$id:/freeports-backend $(DIST)/freeports-backend-$(VERSION)-x86_64-linux-musl; \
	  status=$$?; $(CONTAINER) rm $$id >/dev/null; exit $$status; }

check: check-image check-helm check-compose check-truenas check-truenas-run ## every deployment form works

check-image: image ## the image starts on the real fixtures, is healthy, stops cleanly
	CONTAINER=$(CONTAINER) scripts/check-image.sh $(IMAGE)

check-helm: ## helm lint and render the chart
	$(HELM) lint --strict freeports-backend $(HELM_SOURCES)
	$(HELM) template check freeports-backend $(HELM_SOURCES) > /dev/null

check-compose: ## the compose file is valid
	cd deploy/compose && OUTPUT_DIR=/o INPUT_DB_DIR=/i ADDITIONAL_DIR=/a docker compose config --quiet

check-truenas: ## the TrueNAS app passes TrueNAS' own validator and renders every test-values file
	scripts/truenas.sh

check-truenas-run: image ## the compose file TrueNAS renders runs on the real fixtures and stops cleanly
	scripts/check-truenas-run.sh

truenas: ## the TrueNAS app rendered with your answers: make truenas VALUES=my-values.yaml
	@test -n "$(VALUES)" || { echo "usage: make truenas VALUES=my-values.yaml (start from deploy/truenas/freeports-backend/templates/test_values/basic-values.yaml)" >&2; exit 1; }
	scripts/truenas.sh $(VALUES)

ci: pre-commit check ## the local CI: everything a release has to pass

clean: ## remove build products
	$(CARGO) clean
