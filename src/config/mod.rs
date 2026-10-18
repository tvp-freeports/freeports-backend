//! The node's settings, resolved from three tiers: the configuration file (weakest), the
//! environment, the command line (strongest). `docs/configuration.md` is the reference.
//!
//! The tiers do not merge: the strongest tier that names a setting supplies its whole value, a
//! list included. Every tier hands over raw text, validated afterwards by one parser per setting,
//! so an invalid value is reported the same way — with the place it was written — whichever tier
//! it came from.

mod cli;
mod env;
mod file;
mod tier;
mod values;

use std::collections::HashMap;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};

pub use cli::Cli;
pub use env::EnvLookup;
pub use tier::{Key, Tier};
pub use values::{CorsOrigins, SourceLocation, Threads, Verbosity};

/// The file read when neither `--config` nor `FREEPORTS_BACKEND_CONFIG_FILE` names one.
pub const DEFAULT_CONFIG_FILE: &str = "freeports-backend.yaml";
const CONFIG_FILE_ENV: &str = "FREEPORTS_BACKEND_CONFIG_FILE";

pub const DEFAULT_PORT: u16 = 3000;
pub const DEFAULT_HOST: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sources {
    pub output: SourceLocation,
    pub input_db: SourceLocation,
    pub additional: Option<SourceLocation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub host: IpAddr,
    pub port: u16,
    pub threads: Threads,
    pub sources: Sources,
    pub formats_repo_url: Option<String>,
    pub cors_origins: CorsOrigins,
    pub cache_dir: Option<PathBuf>,
    pub verbosity: Verbosity,
    /// The configuration file that was read, if any.
    pub config_file: Option<PathBuf>,
}

impl Settings {
    pub fn bind_address(&self) -> SocketAddr {
        SocketAddr::new(self.host, self.port)
    }
}

/// The settings, plus the warnings raised while reading them (to be logged once logging is set
/// up, which itself depends on the settings).
#[derive(Debug)]
pub struct Resolved {
    pub settings: Settings,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// A value that does not parse, with the place it was written.
    Invalid {
        key: Key,
        tier: Tier,
        value: String,
        reason: String,
    },
    /// A required setting no tier gives.
    Missing(Key),
    /// The configuration file cannot be read or is not a valid configuration.
    File { path: PathBuf, reason: String },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid {
                key,
                tier,
                value,
                reason,
            } => write!(
                f,
                "invalid {} \"{value}\" from {tier}: {reason}",
                key.description()
            ),
            Self::Missing(key) => write!(
                f,
                "no {} given: set the command-line option `{}`, the environment variable `{}`, \
                 or `{}` in the configuration file",
                key.description(),
                key.cli(),
                key.env(),
                key.yaml()
            ),
            Self::File { path, reason } => {
                write!(f, "configuration file `{}`: {reason}", path.display())
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// A value as a tier wrote it, before validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RawValue {
    One(String),
    Many(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Raw {
    pub value: RawValue,
    pub tier: Tier,
}

/// What one tier says, setting by setting.
#[derive(Debug, Default)]
pub(crate) struct Layer(pub HashMap<Key, Raw>);

pub fn resolve(cli: &Cli, env: EnvLookup, cwd: &Path) -> Result<Resolved, ConfigError> {
    let mut warnings = Vec::new();
    let config_file = config_file_path(cli, env, cwd, &mut warnings);
    let file_layer = match &config_file {
        Some(path) => file::read(path)?,
        None => Layer::default(),
    };
    let layers = [cli.layer(), env::layer(env, &mut warnings), file_layer];
    let pick = |key: Key| layers.iter().find_map(|layer| layer.0.get(&key));

    let settings = Settings {
        host: scalar(pick(Key::Host), Key::Host, values::parse_host)?.unwrap_or(DEFAULT_HOST),
        port: scalar(pick(Key::Port), Key::Port, values::parse_port)?.unwrap_or(DEFAULT_PORT),
        threads: scalar(pick(Key::Threads), Key::Threads, Threads::parse)?.unwrap_or(Threads::Auto),
        sources: Sources {
            output: scalar(pick(Key::Output), Key::Output, SourceLocation::parse)?
                .ok_or(ConfigError::Missing(Key::Output))?,
            input_db: scalar(pick(Key::InputDb), Key::InputDb, SourceLocation::parse)?
                .ok_or(ConfigError::Missing(Key::InputDb))?,
            additional: scalar(
                pick(Key::Additional),
                Key::Additional,
                SourceLocation::parse,
            )?,
        },
        formats_repo_url: scalar(
            pick(Key::FormatsRepoUrl),
            Key::FormatsRepoUrl,
            values::parse_formats_repo_url,
        )?,
        cors_origins: list(pick(Key::CorsOrigins), Key::CorsOrigins, CorsOrigins::parse)?
            .unwrap_or(CorsOrigins::Any),
        cache_dir: scalar(pick(Key::CacheDir), Key::CacheDir, values::parse_cache_dir)?,
        verbosity: scalar(pick(Key::Verbosity), Key::Verbosity, Verbosity::parse)?
            .unwrap_or(Verbosity::DEFAULT),
        config_file,
    };
    Ok(Resolved { settings, warnings })
}

/// `--config`, else `FREEPORTS_BACKEND_CONFIG_FILE`, else `freeports-backend.yaml` in the working
/// directory when it exists. A file named explicitly must exist; the default one may not.
fn config_file_path(
    cli: &Cli,
    env: EnvLookup,
    cwd: &Path,
    warnings: &mut Vec<String>,
) -> Option<PathBuf> {
    let explicit = cli
        .config
        .clone()
        .or_else(|| env::var(env, CONFIG_FILE_ENV, warnings).map(PathBuf::from));
    match explicit {
        Some(path) => Some(cwd.join(path)),
        None => Some(cwd.join(DEFAULT_CONFIG_FILE)).filter(|p| p.is_file()),
    }
}

fn scalar<T>(
    raw: Option<&Raw>,
    key: Key,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Result<Option<T>, ConfigError> {
    let Some(raw) = raw else { return Ok(None) };
    let RawValue::One(text) = &raw.value else {
        unreachable!("{key:?} is a scalar setting on every tier")
    };
    parse(text)
        .map(Some)
        .map_err(|reason| ConfigError::Invalid {
            key,
            tier: raw.tier.clone(),
            value: text.clone(),
            reason,
        })
}

fn list<T>(
    raw: Option<&Raw>,
    key: Key,
    parse: impl Fn(&[String]) -> Result<T, String>,
) -> Result<Option<T>, ConfigError> {
    let Some(raw) = raw else { return Ok(None) };
    let RawValue::Many(items) = &raw.value else {
        unreachable!("{key:?} is a list setting on every tier")
    };
    parse(items)
        .map(Some)
        .map_err(|reason| ConfigError::Invalid {
            key,
            tier: raw.tier.clone(),
            value: items.join(", "),
            reason,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use std::ffi::OsString;
    use std::fs;
    use tempfile::TempDir;

    /// The two required sources, given on the command line, so a test can vary one other setting.
    const REQUIRED: [&str; 4] = ["--output", "/o", "--input-db", "/i"];

    struct Case {
        dir: TempDir,
        args: Vec<String>,
        env: HashMap<String, String>,
    }

    impl Case {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().unwrap(),
                args: vec![],
                env: HashMap::new(),
            }
        }

        fn required(mut self) -> Self {
            self.args.extend(REQUIRED.iter().map(|s| s.to_string()));
            self
        }

        fn args(mut self, args: &[&str]) -> Self {
            self.args.extend(args.iter().map(|s| s.to_string()));
            self
        }

        fn env(mut self, name: &str, value: &str) -> Self {
            self.env.insert(name.into(), value.into());
            self
        }

        /// Writes the default configuration file in the working directory.
        fn file(self, yaml: &str) -> Self {
            fs::write(self.dir.path().join(DEFAULT_CONFIG_FILE), yaml).unwrap();
            self
        }

        fn resolve(&self) -> Result<Resolved, ConfigError> {
            let cli = Cli::try_parse_from(
                std::iter::once("freeports-backend".to_string()).chain(self.args.clone()),
            )
            .unwrap();
            let env = |name: &str| self.env.get(name).map(OsString::from);
            resolve(&cli, &env, self.dir.path())
        }

        fn settings(&self) -> Settings {
            self.resolve().unwrap().settings
        }

        fn file_tier(&self, key: &'static str) -> Tier {
            Tier::File {
                path: self.dir.path().join(DEFAULT_CONFIG_FILE),
                key,
            }
        }
    }

    mod defaults {
        use super::*;

        #[test]
        fn everything_but_the_required_sources_has_a_default() {
            let s = Case::new().required().settings();
            assert_eq!(s.host, DEFAULT_HOST);
            assert_eq!(s.port, 3000);
            assert_eq!(s.threads, Threads::Auto);
            assert_eq!(s.sources.additional, None);
            assert_eq!(s.formats_repo_url, None);
            assert_eq!(s.cors_origins, CorsOrigins::Any);
            assert_eq!(s.cache_dir, None);
            assert_eq!(s.verbosity, Verbosity::Info);
            assert_eq!(s.config_file, None);
            assert_eq!(s.bind_address(), "0.0.0.0:3000".parse().unwrap());
        }

        #[test]
        fn no_warnings_when_nothing_odd_happens() {
            assert!(
                Case::new()
                    .required()
                    .resolve()
                    .unwrap()
                    .warnings
                    .is_empty()
            );
        }
    }

    mod required {
        use super::*;

        #[test]
        fn output_missing_names_all_three_places() {
            let err = Case::new()
                .args(&["--input-db", "/i"])
                .resolve()
                .unwrap_err();
            assert_eq!(err, ConfigError::Missing(Key::Output));
            let text = err.to_string();
            for name in ["--output", "FREEPORTS_BACKEND_OUTPUT", "sources.output"] {
                assert!(text.contains(name), "{text}");
            }
        }

        #[test]
        fn input_db_missing() {
            let err = Case::new().args(&["--output", "/o"]).resolve().unwrap_err();
            assert_eq!(err, ConfigError::Missing(Key::InputDb));
        }

        #[test]
        fn required_sources_may_come_from_any_tier() {
            let s = Case::new()
                .env("FREEPORTS_BACKEND_OUTPUT", "/env-o")
                .file("sources:\n  input_db: https://h.org/db\n")
                .settings();
            assert_eq!(s.sources.output, SourceLocation::LocalDir("/env-o".into()));
            assert_eq!(
                s.sources.input_db,
                SourceLocation::HttpBase("https://h.org/db/".into())
            );
        }
    }

    /// One valid sample per setting, and how to read it back from the settings.
    type Sample = (Key, &'static str, fn(&Settings) -> String);

    fn samples() -> Vec<Sample> {
        vec![
            (Key::Host, "127.0.0.1", |s| s.host.to_string()),
            (Key::Port, "8080", |s| s.port.to_string()),
            (Key::Threads, "3", |s| s.threads.count().to_string()),
            (Key::Output, "/x", |s| s.sources.output.to_string()),
            (Key::InputDb, "/x", |s| s.sources.input_db.to_string()),
            (Key::Additional, "/x", |s| {
                s.sources.additional.as_ref().unwrap().to_string()
            }),
            (Key::FormatsRepoUrl, "https://g.org/r", |s| {
                s.formats_repo_url.clone().unwrap()
            }),
            (Key::CorsOrigins, "https://a.org", |s| {
                match &s.cors_origins {
                    CorsOrigins::List(l) => l.join(","),
                    CorsOrigins::Any => "*".into(),
                }
            }),
            (Key::CacheDir, "/x", |s| {
                s.cache_dir.as_ref().unwrap().display().to_string()
            }),
            (Key::Verbosity, "debug", |s| s.verbosity.name().into()),
        ]
    }

    /// The YAML that sets `key` to `value`.
    fn yaml(key: Key, value: &str) -> String {
        match key.yaml().split_once('.') {
            Some((section, leaf)) => format!("{section}:\n  {leaf}: {value}\n"),
            None if key.is_list() => format!("{}:\n  - {value}\n", key.yaml()),
            None => format!("{}: {value}\n", key.yaml()),
        }
    }

    mod each_tier_alone {
        use super::*;

        /// The required sources go on the command line unless they are the setting under test.
        fn base(key: Key) -> Case {
            let mut case = Case::new();
            if key != Key::Output {
                case = case.args(&["--output", "/o"]);
            }
            if key != Key::InputDb {
                case = case.args(&["--input-db", "/i"]);
            }
            case
        }

        #[test]
        fn command_line() {
            for (key, sample, read) in samples() {
                let case = if key == Key::Verbosity {
                    base(key).args(&["-v"])
                } else {
                    base(key).args(&[key.cli(), sample])
                };
                assert_eq!(read(&case.settings()), sample, "{key:?}");
            }
        }

        #[test]
        fn environment() {
            for (key, sample, read) in samples() {
                let case = base(key).env(key.env(), sample);
                assert_eq!(read(&case.settings()), sample, "{key:?}");
            }
        }

        #[test]
        fn file() {
            for (key, sample, read) in samples() {
                let case = base(key).file(&yaml(key, sample));
                let s = case.settings();
                assert_eq!(read(&s), sample, "{key:?}");
                assert!(s.config_file.is_some());
            }
        }
    }

    mod precedence {
        use super::*;

        fn port(case: Case) -> u16 {
            case.required().settings().port
        }

        #[test]
        fn command_line_beats_environment() {
            assert_eq!(
                port(
                    Case::new()
                        .args(&["-p", "1"])
                        .env("FREEPORTS_BACKEND_PORT", "2")
                ),
                1
            );
        }

        #[test]
        fn command_line_beats_file() {
            assert_eq!(port(Case::new().args(&["-p", "1"]).file("port: 3\n")), 1);
        }

        #[test]
        fn environment_beats_file() {
            assert_eq!(
                port(
                    Case::new()
                        .env("FREEPORTS_BACKEND_PORT", "2")
                        .file("port: 3\n")
                ),
                2
            );
        }

        #[test]
        fn all_three_the_command_line_wins() {
            let case = Case::new()
                .args(&["-p", "1"])
                .env("FREEPORTS_BACKEND_PORT", "2")
                .file("port: 3\n");
            assert_eq!(port(case), 1);
        }

        #[test]
        fn a_weaker_tier_still_supplies_what_the_stronger_ones_omit() {
            let s = Case::new()
                .required()
                .env("FREEPORTS_BACKEND_PORT", "2")
                .file("port: 3\nhost: 127.0.0.1\n")
                .settings();
            assert_eq!((s.port, s.host.to_string().as_str()), (2, "127.0.0.1"));
        }

        #[test]
        fn verbosity_flags_count_from_the_default_not_from_weaker_tiers() {
            let s = Case::new()
                .required()
                .args(&["-v"])
                .file("verbosity: trace\n")
                .settings();
            assert_eq!(s.verbosity, Verbosity::Debug);
        }
    }

    mod lists {
        use super::*;

        fn origins(case: Case) -> CorsOrigins {
            case.required().settings().cors_origins
        }

        fn list(items: &[&str]) -> CorsOrigins {
            CorsOrigins::List(items.iter().map(|s| s.to_string()).collect())
        }

        #[test]
        fn the_strongest_tier_supplies_the_whole_list() {
            let case = Case::new()
                .env("FREEPORTS_BACKEND_CORS_ORIGIN", "https://env.org")
                .file("cors_origins:\n  - https://f1.org\n  - https://f2.org\n");
            assert_eq!(origins(case), list(&["https://env.org"]));
        }

        #[test]
        fn repeated_options_make_the_list() {
            let case = Case::new().args(&[
                "--cors-origin",
                "https://a.org",
                "--cors-origin",
                "https://b.org",
            ]);
            assert_eq!(origins(case), list(&["https://a.org", "https://b.org"]));
        }

        #[test]
        fn the_environment_value_is_never_split() {
            let err = Case::new()
                .required()
                .env(
                    "FREEPORTS_BACKEND_CORS_ORIGIN",
                    "https://a.org,https://b.org",
                )
                .resolve()
                .unwrap_err();
            assert!(matches!(
                err,
                ConfigError::Invalid {
                    key: Key::CorsOrigins,
                    ..
                }
            ));
        }

        #[test]
        fn an_empty_file_list_allows_nobody() {
            assert_eq!(origins(Case::new().file("cors_origins: []\n")), list(&[]));
        }
    }

    mod invalid {
        use super::*;

        #[test]
        fn from_the_command_line() {
            let err = Case::new()
                .required()
                .args(&["-p", "x"])
                .resolve()
                .unwrap_err();
            assert_eq!(
                err,
                ConfigError::Invalid {
                    key: Key::Port,
                    tier: Tier::Cli("--port"),
                    value: "x".into(),
                    reason: "expected an integer between 0 and 65535 (0: any free port)".into(),
                }
            );
            assert_eq!(
                err.to_string(),
                "invalid port \"x\" from command-line option `--port`: expected an integer \
                 between 0 and 65535 (0: any free port)"
            );
        }

        #[test]
        fn from_the_environment() {
            let err = Case::new()
                .required()
                .env("FREEPORTS_BACKEND_THREADS", "0")
                .resolve()
                .unwrap_err();
            assert!(
                err.to_string()
                    .contains("environment variable `FREEPORTS_BACKEND_THREADS`"),
                "{err}"
            );
        }

        #[test]
        fn from_the_file_names_file_and_key() {
            let case = Case::new()
                .required()
                .file("sources:\n  additional: ftp://x\n");
            let err = case.resolve().unwrap_err();
            let ConfigError::Invalid { key, tier, .. } = &err else {
                panic!("{err}")
            };
            assert_eq!(*key, Key::Additional);
            assert_eq!(*tier, case.file_tier("sources.additional"));
        }

        #[test]
        fn an_invalid_weaker_value_is_not_reached_when_a_stronger_tier_gives_one() {
            let s = Case::new()
                .required()
                .env("FREEPORTS_BACKEND_PORT", "8")
                .file("port: not-a-port\n")
                .settings();
            assert_eq!(s.port, 8);
        }

        #[test]
        fn a_list_value_is_quoted_whole() {
            let err = Case::new()
                .required()
                .args(&["--cors-origin", "*", "--cors-origin", "https://a.org"])
                .resolve()
                .unwrap_err();
            assert!(err.to_string().contains("\"*, https://a.org\""), "{err}");
        }
    }

    mod config_file {
        use super::*;

        #[test]
        fn the_default_file_is_read_when_present() {
            let case = Case::new().required().file("port: 9\n");
            let s = case.settings();
            assert_eq!(s.port, 9);
            assert_eq!(
                s.config_file,
                Some(case.dir.path().join(DEFAULT_CONFIG_FILE))
            );
        }

        #[test]
        fn no_default_file_is_not_an_error() {
            assert_eq!(Case::new().required().settings().config_file, None);
        }

        #[test]
        fn config_names_another_file_relative_to_the_working_directory() {
            let case = Case::new()
                .required()
                .file("port: 9\n")
                .args(&["--config", "other.yaml"]);
            fs::write(case.dir.path().join("other.yaml"), "port: 7\n").unwrap();
            assert_eq!(case.settings().port, 7);
        }

        #[test]
        fn the_environment_names_a_file_too() {
            let case = Case::new()
                .required()
                .env("FREEPORTS_BACKEND_CONFIG_FILE", "env.yaml");
            fs::write(case.dir.path().join("env.yaml"), "port: 6\n").unwrap();
            assert_eq!(case.settings().port, 6);
        }

        #[test]
        fn the_command_line_file_beats_the_environment_one() {
            let case = Case::new()
                .required()
                .args(&["--config", "cli.yaml"])
                .env("FREEPORTS_BACKEND_CONFIG_FILE", "env.yaml");
            fs::write(case.dir.path().join("cli.yaml"), "port: 5\n").unwrap();
            fs::write(case.dir.path().join("env.yaml"), "port: 6\n").unwrap();
            assert_eq!(case.settings().port, 5);
        }

        #[test]
        fn a_named_file_that_does_not_exist_is_an_error() {
            let err = Case::new()
                .required()
                .args(&["--config", "missing.yaml"])
                .resolve()
                .unwrap_err();
            assert!(matches!(err, ConfigError::File { .. }), "{err}");
            assert!(err.to_string().contains("missing.yaml"), "{err}");
        }

        #[test]
        fn a_broken_file_is_an_error_even_if_everything_is_on_the_command_line() {
            let err = Case::new()
                .required()
                .file("prot: 1\n")
                .resolve()
                .unwrap_err();
            assert!(matches!(err, ConfigError::File { .. }), "{err}");
        }
    }

    mod environment {
        use super::*;

        #[test]
        fn an_empty_variable_leaves_the_setting_to_weaker_tiers() {
            let s = Case::new()
                .required()
                .env("FREEPORTS_BACKEND_PORT", "")
                .file("port: 4\n")
                .settings();
            assert_eq!(s.port, 4);
        }
    }
}
