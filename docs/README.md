# freeports-backend — specification

*Status: the node is implemented — configuration, loading, every route of [api.md](api.md),
logging, the runtime (worker threads, graceful shutdown), distribution (built and checked
locally, nothing published); lazy loading of large data is not yet. Each page states its own
status. The implementation plan lives in the unversioned `agent-memory/PLAN.md`.*

## What it is

A read-only HTTP API that publishes the result of one `freeports` run together with the data
needed to interpret it, so that any number of independent frontends — the Portlight dashboard
first among them — can build views on it without parsing CSV files.

It is a **node**: whoever runs it decides which run it serves. A backend node and a frontend node
are installed and operated independently, possibly by different people; a frontend chooses which
backend it reads from.

## Pages

| Page | Covers |
|---|---|
| [data-sources.md](data-sources.md) | The three classes of data served, where they come from, the exact file contract of the additional data, consistency checks at startup |
| [api.md](api.md) | The endpoint tree: root page, views, traceability, `/data`, the query grammar (PostgREST's) |
| [metrics.md](metrics.md) | How every number in the views is computed — exposure, percentages, coverage |
| [configuration.md](configuration.md) | Every setting, on its three tiers (file, environment, command line) |
| [distribution.md](distribution.md) | Binary, container image, compose, Helm chart, TrueNAS app |

## Principles

- **Serve, never transform the source of truth.** Raw tables are served exactly as written —
  same headers, same values, no rounding ([metrics.md](metrics.md) on precision). Views are
  computed on top and say how.
- **Everything hand-made is optional.** The node starts with only a `freeports` output and an
  input database. Each additional file that is missing switches off exactly the views or fields
  that need it, with a warning in the log and in `/traceability`.
- **Traceability is recorded, not inferred.** The versions of the input database and of the format
  repository are the ones recorded for the run, never the ones that happen to be current at the
  locations today ([data-sources.md](data-sources.md#runjson)).
- **Shortcuts for frontends, a small query language for everyone else.** The views a frontend asks
  for all the time need no parameters; anything else can be composed on `/data`.
