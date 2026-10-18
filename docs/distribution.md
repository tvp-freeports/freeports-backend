# Distribution

*Status: implemented — image, static binary, compose, Helm chart, TrueNAS app and the local CI
that checks them. Nothing is published: every form is built and checked on the developer's
machine, and an image reaches another machine as a file.*

The backend is installable on its own, by someone who runs no frontend. Every form below ships
from this repository; the combined backend + frontend stack lives in the separate
`freeports-deploy` repository.

| Form | Where | Built or checked by |
|---|---|---|
| container image | `Dockerfile` at the repository root | `make image` → `freeports-backend:<version>`; `make check-image` |
| image as a file | for a machine without a registry (a NAS) | `make image-save` → `dist/freeports-backend-<version>-image.tar.gz` |
| standalone binary | static Linux x86_64 (musl), from the image's build stage | `make dist` → `dist/freeports-backend-<version>-x86_64-linux-musl`; or `cargo install --path .` |
| compose | `deploy/compose/compose.yaml` | `make check-compose` |
| Helm chart | `deploy/helm/freeports-backend/` | `make check-helm` |
| TrueNAS app | `deploy/truenas/freeports-backend/`, in the TrueNAS apps catalogue format | `make check-truenas`; `make truenas VALUES=…` |

In a container every setting can be given through its `FREEPORTS_BACKEND_*` environment variable,
so the image never needs rebuilding to point at other data. A variable holds one value, so
several CORS origins need the configuration file ([configuration.md](configuration.md)); the Helm
chart always writes one.

## The image

A two-stage build: `rust:1.94-alpine` compiles a static musl binary, `alpine:3.22` runs it as the
non-root user `10001`, with `EXPOSE 3000` and a `HEALTHCHECK` on `/health` (busybox `wget`, on
the port of `FREEPORTS_BACKEND_PORT`). The dependencies are compiled in a layer of their own, so a
change to `src/` recompiles only the crate; the first build compiles Polars and takes a long time
(half an hour on a 20-thread machine), a later change to `src/` about three minutes. The Dockerfile uses no BuildKit-only syntax, so the classic
builder and podman build it too.

The container's user must be able to read the data: run it as the owner of the data
(`--user`, compose's `FREEPORTS_BACKEND_UID`/`GID`, TrueNAS' *User ID*) or make the data readable
by user `10001`. The image runs with a read-only root filesystem; `/tmp` is the one writable
place it needs (a `tmpfs` in compose, an `emptyDir` in Kubernetes).

On SIGTERM the node answers the open requests and exits 0 ([configuration.md](configuration.md));
every form leaves the runtime's default grace period, 30 s, which is ample.

## Compose

`deploy/compose/compose.yaml` builds the image from this repository on first use
(`pull_policy: never`) and mounts the three source directories read-only. Copy `.env.example` to
`.env`, set the directories (and the user that can read them), then `docker compose up -d`. A
source given as a URL replaces its directory: set the variable to the URL and drop the volume.

## Helm

`deploy/helm/freeports-backend/`: a `Deployment`, a `Service`, an optional `Ingress`, and a
`ConfigMap` holding the configuration file. `values.yaml` has a `settings` block that maps
one-to-one onto the configuration file; a change of settings restarts the pods. Local sources
come from an existing `PersistentVolumeClaim` mounted read-only at `/data`; URL sources need none.
One `/health` endpoint serves the startup, liveness and readiness probes, since the node listens
only once its data is loaded and checked.

The image is not pulled from anywhere: load it into the cluster's nodes (`kind load docker-image`,
`k3s ctr images import`, `minikube image load`) or push it to a registry of your own and set
`image.repository`.

## TrueNAS

`deploy/truenas/freeports-backend/` is an app in the format of TrueNAS' own catalogue
([github.com/truenas/apps](https://github.com/truenas/apps), train `community`), for TrueNAS
25.10 and later: `app.yaml`, `ix_values.yaml`, `questions.yaml` (the install form: each source as
a host path mounted read-only or a URL, port, user, resources), a `templates/docker-compose.yaml`
written with TrueNAS' template library, which the app carries in `templates/library/base_v2_3_17`
(as every app of the catalogue does, with its hash in `app.yaml`), and test values. The default
port, 30530, was free in the catalogue (TrueNAS asks each app for a distinct one).

`make check-truenas` uses TrueNAS' own validator and renderer, the Python package
[truenas/apps_validation](https://github.com/truenas/apps_validation) at a pinned commit,
installed into `target/truenas-venv` (`scripts/truenas.sh`, `scripts/truenas.py`):
`questions.yaml` is valid, the library is intact, every test-values file renders. Two of
TrueNAS' checks are left out because they need TrueNAS' middleware, shipped only in a 3 GB
image: the schema of `app.yaml` and the generated `item.yaml`. A newer library is taken by
copying `library/<version>` of [truenas/apps](https://github.com/truenas/apps) into
`templates/library/base_v<version>` and updating `lib_version` and `lib_version_hash` (from
that repository's `library/hashes.yaml`).

Since 24.10 TrueNAS installs catalogue apps only from its official catalogue; a third-party
catalogue can no longer be added. Without publishing anything, the app is installed this way:

1. `make image-save`, copy the file to the NAS, and there `sudo docker load -i <file>`.
2. Copy `templates/test_values/basic-values.yaml`, write your answers in it (the datasets'
   paths under `/mnt`, the port, the user that can read the datasets), and run
   `make truenas VALUES=<your file>`: it renders `dist/freeports-backend-truenas.yaml`, the
   compose file TrueNAS itself would have rendered from the install form.
3. In the TrueNAS web interface, *Apps → Discover Apps → ⋮ → Install via YAML*, paste that file.

The install form of `questions.yaml` appears only for an app in the official catalogue, which
means contributing it to `truenas/apps` and publishing the image to a public registry.

## The local CI

There is no hosted CI: `make ci` runs on any developer's machine and is what a release has to
pass. First `pre-commit` (format, clippy, every test), then `check`:

- the image is built, started on the `real` fixtures, turns healthy, answers `/health` and the
  root page, and stops on SIGTERM with exit 0 (`scripts/check-image.sh`);
- the chart passes `helm lint --strict` and renders;
- the compose file is valid;
- the TrueNAS app passes TrueNAS' checks, and the compose file TrueNAS renders from
  `basic-values.yaml`, pointed at the `real` fixtures, runs with `docker compose`, turns healthy
  and stops cleanly (`scripts/check-truenas-run.sh`).

helm runs in its official container and TrueNAS' tooling in a virtual environment the script
creates, so nothing needs installing beyond Docker (with compose), git and python3.

Not built yet: an aarch64 binary or image. Without `buildx` and QEMU on the build machine there
is no cross-build; `make dist` builds x86_64 only.
