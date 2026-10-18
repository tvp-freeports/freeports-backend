# freeports-backend

A **freeports node**: a read-only HTTP API that serves the result of one
[freeports](https://github.com/tvp-freeports) run, together with the hand-made additional files
and the input database needed to interpret it. Frontends — the Portlight dashboard first among
them — build their views on it without parsing CSV files.

Open the node's root page (`/`) in a browser: it lists every endpoint with a live example, the
run it serves, and every warning about the data. `/openapi.json` is the machine-readable
contract.

## Quick start

Each form needs the three sources: the output directory of a run, the input database it used,
and (optionally) the additional files. Every setting is an option, an environment variable
`FREEPORTS_BACKEND_*` or a key of the configuration file — see
[docs/configuration.md](docs/configuration.md).

**From source** (Rust 1.94 or later):

```sh
cargo run --release -- --output /data/out --input-db /data/input-db --additional /data/additional
# then open http://127.0.0.1:3000/
```

**Container** (built locally, nothing is pulled or pushed):

```sh
make image                       # freeports-backend:0.1.0
docker run --rm -p 3000:3000 --user "$(id -u):$(id -g)" \
  -v /data/out:/data/output:ro -v /data/input-db:/data/input-db:ro \
  -e FREEPORTS_BACKEND_OUTPUT=/data/output -e FREEPORTS_BACKEND_INPUT_DB=/data/input-db \
  freeports-backend:0.1.0
```

**Compose**: `cd deploy/compose`, copy `.env.example` to `.env`, set the data directories, then
`docker compose up -d`.

**Kubernetes**: the Helm chart in `deploy/helm/freeports-backend/`; set
`settings.sources.output` and `settings.sources.input_db`.

**TrueNAS** (25.10 or later): the app in `deploy/truenas/freeports-backend/`; how to install it
without a registry is in [docs/distribution.md](docs/distribution.md#truenas).

**Static binary**: `make dist` writes a Linux x86_64 binary with no dependencies into `dist/`.

## Documentation

- [docs/README.md](docs/README.md) — what the node is, and the specification
- [docs/api.md](docs/api.md) — every endpoint and the `/data` query grammar
- [docs/configuration.md](docs/configuration.md) — settings, logging, threads, stopping
- [docs/data-sources.md](docs/data-sources.md) — the files the node reads and how it checks them
- [docs/metrics.md](docs/metrics.md) — how the figures of the views are computed
- [docs/distribution.md](docs/distribution.md) — every way to install it, and the local CI

## Development

`make help` lists the targets. `make pre-commit` is the fast gate (format, clippy, tests);
`make ci` is the local CI that a release has to pass: it also builds the image and checks every
deployment form.
