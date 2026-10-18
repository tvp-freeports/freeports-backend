//! The three tiers a setting can come from, and the one table that names every setting on each.

use std::fmt;
use std::path::PathBuf;

/// Every setting of the node. `docs/configuration.md` is the reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Host,
    Port,
    Threads,
    Output,
    InputDb,
    Additional,
    FormatsRepoUrl,
    CorsOrigins,
    CacheDir,
    Verbosity,
}

impl Key {
    pub const ALL: [Self; 10] = [
        Self::Host,
        Self::Port,
        Self::Threads,
        Self::Output,
        Self::InputDb,
        Self::Additional,
        Self::FormatsRepoUrl,
        Self::CorsOrigins,
        Self::CacheDir,
        Self::Verbosity,
    ];

    /// What the setting is, in words, for messages.
    pub fn description(self) -> &'static str {
        match self {
            Self::Host => "bind address",
            Self::Port => "port",
            Self::Threads => "number of worker threads",
            Self::Output => "output source",
            Self::InputDb => "input-db source",
            Self::Additional => "additional source",
            Self::FormatsRepoUrl => "public format-repository URL",
            Self::CorsOrigins => "allowed CORS origins",
            Self::CacheDir => "HTTP download cache directory",
            Self::Verbosity => "verbosity",
        }
    }

    pub fn cli(self) -> &'static str {
        match self {
            Self::Host => "--host",
            Self::Port => "--port",
            Self::Threads => "--threads",
            Self::Output => "--output",
            Self::InputDb => "--input-db",
            Self::Additional => "--additional",
            Self::FormatsRepoUrl => "--formats-repo-url",
            Self::CorsOrigins => "--cors-origin",
            Self::CacheDir => "--cache-dir",
            Self::Verbosity => "-v/-q",
        }
    }

    pub fn env(self) -> &'static str {
        match self {
            Self::Host => "FREEPORTS_BACKEND_HOST",
            Self::Port => "FREEPORTS_BACKEND_PORT",
            Self::Threads => "FREEPORTS_BACKEND_THREADS",
            Self::Output => "FREEPORTS_BACKEND_OUTPUT",
            Self::InputDb => "FREEPORTS_BACKEND_INPUT_DB",
            Self::Additional => "FREEPORTS_BACKEND_ADDITIONAL",
            Self::FormatsRepoUrl => "FREEPORTS_BACKEND_FORMATS_REPO_URL",
            Self::CorsOrigins => "FREEPORTS_BACKEND_CORS_ORIGIN",
            Self::CacheDir => "FREEPORTS_BACKEND_CACHE_DIR",
            Self::Verbosity => "FREEPORTS_BACKEND_VERBOSITY",
        }
    }

    pub fn yaml(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Port => "port",
            Self::Threads => "threads",
            Self::Output => "sources.output",
            Self::InputDb => "sources.input_db",
            Self::Additional => "sources.additional",
            Self::FormatsRepoUrl => "formats_repo_url",
            Self::CorsOrigins => "cors_origins",
            Self::CacheDir => "cache_dir",
            Self::Verbosity => "verbosity",
        }
    }

    /// Whether the setting holds a list (a YAML list, a repeatable option, one env element).
    pub fn is_list(self) -> bool {
        self == Self::CorsOrigins
    }
}

/// Where a value came from, so that an invalid value can be traced to the place it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tier {
    File { path: PathBuf, key: &'static str },
    Env(&'static str),
    Cli(&'static str),
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File { path, key } => {
                write!(f, "configuration file `{}`, key `{key}`", path.display())
            }
            Self::Env(var) => write!(f, "environment variable `{var}`"),
            Self::Cli(flag) => write!(f, "command-line option `{flag}`"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    mod names {
        use super::*;

        #[test]
        fn every_name_is_unique_on_each_tier() {
            for name in [Key::cli, Key::env, Key::yaml, Key::description] {
                let names: HashSet<_> = Key::ALL.iter().map(|k| name(*k)).collect();
                assert_eq!(names.len(), Key::ALL.len());
            }
        }

        #[test]
        fn env_names_share_the_prefix() {
            for key in Key::ALL {
                assert!(key.env().starts_with("FREEPORTS_BACKEND_"), "{key:?}");
            }
        }
    }

    mod display {
        use super::*;

        #[test]
        fn each_tier_says_where() {
            let file = Tier::File {
                path: "/etc/b.yaml".into(),
                key: "port",
            };
            assert_eq!(
                file.to_string(),
                "configuration file `/etc/b.yaml`, key `port`"
            );
            assert_eq!(
                Tier::Env("FREEPORTS_BACKEND_PORT").to_string(),
                "environment variable `FREEPORTS_BACKEND_PORT`"
            );
            assert_eq!(
                Tier::Cli("--port").to_string(),
                "command-line option `--port`"
            );
        }
    }
}
