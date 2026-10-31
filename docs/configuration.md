# Configuration

*Status: implemented, except the two memory settings of the later lazy-loading stage (marked
"later" below). The cache directory is read and validated but takes effect only in that stage.*

Every setting is available on **three tiers**, as in the `freeports` command: a YAML configuration
file (weakest), an environment variable, a command-line option (strongest). The tiers do not
merge: the strongest tier that names a setting supplies its whole value. A list-valued setting is a
YAML list and a repeatable option; its environment variable is never split and contributes one
element.

The configuration file is `freeports-backend.yaml` in the working directory, or the path given by
`--config` / `FREEPORTS_BACKEND_CONFIG_FILE`.

| Setting | Command line | Environment | YAML | Default |
|---|---|---|---|---|
| bind address | `--host` | `FREEPORTS_BACKEND_HOST` | `host` | `0.0.0.0` |
| port | `--port`, `-p` | `FREEPORTS_BACKEND_PORT` | `port` | `3000` |
| worker threads | `--threads`, `-j` | `FREEPORTS_BACKEND_THREADS` | `threads` | `auto` (one per CPU) |
| output source | `--output` | `FREEPORTS_BACKEND_OUTPUT` | `sources.output` | **required** |
| input-db source | `--input-db` | `FREEPORTS_BACKEND_INPUT_DB` | `sources.input_db` | **required** |
| additional source | `--additional` | `FREEPORTS_BACKEND_ADDITIONAL` | `sources.additional` | none |
| public format-repo URL | `--formats-repo-url` | `FREEPORTS_BACKEND_FORMATS_REPO_URL` | `formats_repo_url` | the URL `run.json` records |
| allowed CORS origins | `--cors-origin` (repeatable) | `FREEPORTS_BACKEND_CORS_ORIGIN` | `cors_origins` (list) | `["*"]` |
| HTTP download cache | `--cache-dir` | `FREEPORTS_BACKEND_CACHE_DIR` | `cache_dir` | a temporary directory |
| verbosity | `-v` / `-q` (counted) | `FREEPORTS_BACKEND_VERBOSITY` | `verbosity` | `info` |
| *later:* eager-load limit | `--eager-max-bytes` | `FREEPORTS_BACKEND_EAGER_MAX_BYTES` | `memory.eager_max_bytes` | to be measured |
| *later:* query cache size | `--query-cache-bytes` | `FREEPORTS_BACKEND_QUERY_CACHE_BYTES` | `memory.query_cache_bytes` | to be measured |

## Rules

| Rule | Detail |
|---|---|
| **sources** | a local directory or an `http://`/`https://` base URL ([data-sources.md](data-sources.md)); any other `scheme://` is refused. Relative paths are relative to the working directory, also when written in the file |
| **configuration file** | `--config`, else `FREEPORTS_BACKEND_CONFIG_FILE`, else `freeports-backend.yaml` in the working directory if present. A file named explicitly must exist. Unknown keys are refused at every level |
| **YAML scalars** | `port: 8080` and `port: "8080"` are the same; every value goes through the same validation as on the other tiers |
| **empty environment variable** | says nothing, like an absent one (container tooling writes `VAR=` to mean unset); a value that is not UTF-8 is ignored with a warning |
| **verbosity** | names `silent`, `error`, `warn`, `info`, `debug`, `trace`, case-insensitive. `-v` and `-q` are counted independently and move from the default `info`, clamped; they set the level only when at least one is given, and then win over the other tiers |
| **port** | `0` asks the system for any free port |
| **threads** | a positive integer or `auto` |
| **CORS origins** | `*` alone, or a list of `scheme://host[:port]` with no path and no trailing `/`; an empty YAML list allows no cross-origin call |
| **errors** | name the setting, the value and where it was written (option, variable, or file and key); a missing required source names all three places to set it |

What each level logs, to stderr, one line per event, without timestamp (the container runtime
or journald adds one) and without module path:

| Level | Adds |
|---|---|
| `error` | a node that cannot start (also before logging is set up), a server error answering a request |
| `warn` | every warning of the configuration and of the load — the same as `/traceability` lists |
| `info` | the startup summary: each source with what it holds, the target lists, the worker threads, the address listened on; the stop signal received and the end of serving |
| `debug` | one line per request: method, path and query, status, time taken |

The default is `info`, as befits a server: the startup summary is the first thing an operator
reads, and it is a handful of lines. `-q` leaves only the warnings; `-v` adds a line per request.

Worker threads: all of them serve requests, through the Tokio multi-threaded runtime. CPU-heavy
query evaluation runs on the blocking pool so it never stalls the request threads, and Polars
evaluates it on its own pool, which the node sizes to the same count: `threads` is the CPU
budget of the node. An operator who wants a different Polars pool sets `POLARS_MAX_THREADS`,
which the node then leaves alone.

Stopping: on SIGTERM (what `docker stop` and Kubernetes send) or SIGINT (Ctrl-C) the node stops
accepting connections, answers the requests already open, and exits with status 0. It sets no
deadline of its own: the container runtime's grace period, after which it sends SIGKILL, is the
deadline.

Example:

```yaml
port: 8080
sources:
  output: /data/out
  input_db: https://raw.githubusercontent.com/org/input-db/1a2b3c/
  additional: /data/additional
formats_repo_url: https://github.com/org/analysis_finance_reports_formats
cors_origins:
  - https://portlight.example.org
```
