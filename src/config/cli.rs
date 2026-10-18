//! The command-line tier, the strongest of the three.
//!
//! Values are taken as text and validated later by the parsers every tier shares, so that an
//! invalid value is reported the same way wherever it was written. An absent option leaves the
//! setting unset: defaults belong to the resolution, never to the command line.

use std::collections::HashMap;
use std::path::PathBuf;

use clap::{ArgAction, Parser};

use super::tier::{Key, Tier};
use super::values::Verbosity;
use super::{Layer, Raw, RawValue};

/// Read-only HTTP API serving one freeports run.
///
/// Every setting can also be given in the configuration file (weakest) or in an environment
/// variable; the command line is the strongest. See docs/configuration.md.
#[derive(Debug, Default, Parser)]
#[command(name = "freeports-backend", version)]
pub struct Cli {
    /// Configuration file [env: FREEPORTS_BACKEND_CONFIG_FILE] [default: ./freeports-backend.yaml when present]
    #[arg(long, value_name = "PATH")]
    pub config: Option<PathBuf>,

    /// Bind address [env: FREEPORTS_BACKEND_HOST] [yaml: host] [default: 0.0.0.0]
    #[arg(long, value_name = "ADDRESS")]
    pub host: Option<String>,

    /// Port, 0 for any free port [env: FREEPORTS_BACKEND_PORT] [yaml: port] [default: 3000]
    #[arg(long, short = 'p', value_name = "PORT")]
    pub port: Option<String>,

    /// Worker threads, a positive integer or `auto` [env: FREEPORTS_BACKEND_THREADS] [yaml: threads] [default: auto]
    #[arg(long, short = 'j', value_name = "N")]
    pub threads: Option<String>,

    /// Output of the freeports run: directory or http(s) base URL [env: FREEPORTS_BACKEND_OUTPUT] [yaml: sources.output] (required)
    #[arg(long, value_name = "SOURCE")]
    pub output: Option<String>,

    /// Input database the run used: directory or http(s) base URL [env: FREEPORTS_BACKEND_INPUT_DB] [yaml: sources.input_db] (required)
    #[arg(long = "input-db", value_name = "SOURCE")]
    pub input_db: Option<String>,

    /// Hand-made additional data: directory or http(s) base URL [env: FREEPORTS_BACKEND_ADDITIONAL] [yaml: sources.additional]
    #[arg(long, value_name = "SOURCE")]
    pub additional: Option<String>,

    /// Public URL of the format repository, for links [env: FREEPORTS_BACKEND_FORMATS_REPO_URL] [yaml: formats_repo_url] [default: the URL recorded in run.json]
    #[arg(long = "formats-repo-url", value_name = "URL")]
    pub formats_repo_url: Option<String>,

    /// Allowed CORS origin, repeatable; `*` for any [env: FREEPORTS_BACKEND_CORS_ORIGIN, one origin] [yaml: cors_origins, a list] [default: *]
    #[arg(long = "cors-origin", value_name = "ORIGIN")]
    pub cors_origins: Vec<String>,

    /// Directory for files downloaded from http(s) sources [env: FREEPORTS_BACKEND_CACHE_DIR] [yaml: cache_dir] [default: a temporary directory]
    #[arg(long = "cache-dir", value_name = "DIR")]
    pub cache_dir: Option<String>,

    /// More output, repeatable (silent, error, warn, info, debug, trace) [env: FREEPORTS_BACKEND_VERBOSITY] [yaml: verbosity] [default: info]
    #[arg(short = 'v', action = ArgAction::Count)]
    pub verbose: u8,

    /// Less output, repeatable
    #[arg(short = 'q', action = ArgAction::Count)]
    pub quiet: u8,
}

impl Cli {
    pub(crate) fn layer(&self) -> Layer {
        let scalars = [
            (Key::Host, &self.host),
            (Key::Port, &self.port),
            (Key::Threads, &self.threads),
            (Key::Output, &self.output),
            (Key::InputDb, &self.input_db),
            (Key::Additional, &self.additional),
            (Key::FormatsRepoUrl, &self.formats_repo_url),
            (Key::CacheDir, &self.cache_dir),
        ];
        let mut values = HashMap::new();
        for (key, value) in scalars {
            if let Some(value) = value {
                values.insert(key, raw(key, RawValue::One(value.clone())));
            }
        }
        if !self.cors_origins.is_empty() {
            values.insert(
                Key::CorsOrigins,
                raw(Key::CorsOrigins, RawValue::Many(self.cors_origins.clone())),
            );
        }
        if self.verbose > 0 || self.quiet > 0 {
            let level = Verbosity::from_counts(self.verbose, self.quiet);
            values.insert(
                Key::Verbosity,
                raw(Key::Verbosity, RawValue::One(level.name().to_owned())),
            );
        }
        Layer(values)
    }
}

fn raw(key: Key, value: RawValue) -> Raw {
    Raw {
        value,
        tier: Tier::Cli(key.cli()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(std::iter::once("freeports-backend").chain(args.iter().copied()))
            .unwrap()
    }

    mod parsing {
        use super::*;

        #[test]
        fn nothing_given_is_an_empty_layer() {
            assert!(cli(&[]).layer().0.is_empty());
        }

        #[test]
        fn every_option_reaches_its_key() {
            let l = cli(&[
                "--host",
                "::",
                "-p",
                "1",
                "-j",
                "2",
                "--output",
                "o",
                "--input-db",
                "i",
                "--additional",
                "a",
                "--formats-repo-url",
                "https://g.org",
                "--cache-dir",
                "c",
                "--cors-origin",
                "*",
                "-v",
            ])
            .layer();
            for key in Key::ALL {
                assert!(l.0.contains_key(&key), "{key:?} missing");
                assert_eq!(l.0[&key].tier, Tier::Cli(key.cli()));
            }
        }

        #[test]
        fn cors_origin_repeats_into_a_list() {
            let l = cli(&[
                "--cors-origin",
                "https://a.org",
                "--cors-origin",
                "https://b.org",
            ])
            .layer();
            assert_eq!(
                l.0[&Key::CorsOrigins].value,
                RawValue::Many(vec!["https://a.org".into(), "https://b.org".into()])
            );
        }

        #[test]
        fn values_are_not_validated_here() {
            let l = cli(&["--port", "not-a-port"]).layer();
            assert_eq!(l.0[&Key::Port].value, RawValue::One("not-a-port".into()));
        }

        #[test]
        fn the_config_path_is_kept_apart_from_the_settings() {
            let c = cli(&["--config", "/etc/x.yaml"]);
            assert_eq!(c.config, Some("/etc/x.yaml".into()));
            assert!(c.layer().0.is_empty());
        }

        #[test]
        fn an_unknown_option_is_refused() {
            assert!(Cli::try_parse_from(["freeports-backend", "--prot", "1"]).is_err());
        }
    }

    mod verbosity {
        use super::*;

        fn level(args: &[&str]) -> Option<RawValue> {
            cli(args)
                .layer()
                .0
                .get(&Key::Verbosity)
                .map(|r| r.value.clone())
        }

        #[test]
        fn unset_unless_a_flag_is_given() {
            assert_eq!(level(&[]), None);
        }

        #[test]
        fn counted_from_the_default() {
            assert_eq!(level(&["-vv"]), Some(RawValue::One("trace".into())));
            assert_eq!(level(&["-q"]), Some(RawValue::One("warn".into())));
            assert_eq!(level(&["-v", "-q"]), Some(RawValue::One("info".into())));
        }
    }
}
