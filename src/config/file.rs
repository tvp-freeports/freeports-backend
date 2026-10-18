//! The configuration-file tier: a YAML file, the weakest of the three.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;

use super::tier::{Key, Tier};
use super::{ConfigError, Layer, Raw, RawValue};

/// The file's shape. Unknown keys are refused at every level: a misspelt key would otherwise be a
/// setting silently not applied.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileConfig {
    host: Option<Scalar>,
    port: Option<Scalar>,
    threads: Option<Scalar>,
    sources: Option<FileSources>,
    formats_repo_url: Option<Scalar>,
    cors_origins: Option<Vec<Scalar>>,
    cache_dir: Option<Scalar>,
    verbosity: Option<Scalar>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileSources {
    output: Option<Scalar>,
    input_db: Option<Scalar>,
    additional: Option<Scalar>,
}

/// A YAML scalar of any type, kept as its text: `port: 8080` and `port: "8080"` must mean the same,
/// and the value is then validated by the same parser as on the other tiers.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Scalar {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

impl Scalar {
    fn into_text(self) -> String {
        match self {
            Self::Bool(b) => b.to_string(),
            Self::Int(i) => i.to_string(),
            Self::Float(x) => x.to_string(),
            Self::Str(s) => s,
        }
    }
}

pub fn read(path: &Path) -> Result<Layer, ConfigError> {
    let text = fs::read_to_string(path).map_err(|e| ConfigError::File {
        path: path.to_owned(),
        reason: e.to_string(),
    })?;
    parse(&text, path)
}

pub fn parse(text: &str, path: &Path) -> Result<Layer, ConfigError> {
    let invalid = |reason: String| ConfigError::File {
        path: path.to_owned(),
        reason,
    };
    // An empty file, or one holding only comments, says nothing; serde would call it a type error.
    let value: serde_yaml::Value =
        serde_yaml::from_str(text).map_err(|e| invalid(e.to_string()))?;
    if value.is_null() {
        return Ok(Layer::default());
    }
    let config: FileConfig = serde_yaml::from_str(text).map_err(|e| invalid(e.to_string()))?;

    let sources = config.sources.unwrap_or_default();
    let scalars = [
        (Key::Host, config.host),
        (Key::Port, config.port),
        (Key::Threads, config.threads),
        (Key::Output, sources.output),
        (Key::InputDb, sources.input_db),
        (Key::Additional, sources.additional),
        (Key::FormatsRepoUrl, config.formats_repo_url),
        (Key::CacheDir, config.cache_dir),
        (Key::Verbosity, config.verbosity),
    ];
    let tier = |key: Key| Tier::File {
        path: path.to_owned(),
        key: key.yaml(),
    };
    let mut values = HashMap::new();
    for (key, scalar) in scalars {
        if let Some(scalar) = scalar {
            values.insert(
                key,
                Raw {
                    value: RawValue::One(scalar.into_text()),
                    tier: tier(key),
                },
            );
        }
    }
    if let Some(list) = config.cors_origins {
        values.insert(
            Key::CorsOrigins,
            Raw {
                value: RawValue::Many(list.into_iter().map(Scalar::into_text).collect()),
                tier: tier(Key::CorsOrigins),
            },
        );
    }
    Ok(Layer(values))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(text: &str) -> Result<Layer, ConfigError> {
        parse(text, Path::new("/conf/freeports-backend.yaml"))
    }

    fn one(layer: &Layer, key: Key) -> String {
        match &layer.0[&key].value {
            RawValue::One(v) => v.clone(),
            RawValue::Many(_) => panic!("{key:?} is a list"),
        }
    }

    mod empty {
        use super::*;

        #[test]
        fn an_empty_file_says_nothing() {
            assert!(layer("").unwrap().0.is_empty());
        }

        #[test]
        fn a_file_of_comments_says_nothing() {
            assert!(layer("# nothing here\n").unwrap().0.is_empty());
        }

        #[test]
        fn a_key_without_value_says_nothing() {
            assert!(layer("port:\nsources:\n  output:\n").unwrap().0.is_empty());
        }
    }

    mod scalars {
        use super::*;

        #[test]
        fn every_scalar_key_is_read() {
            let l = layer(
                "host: 127.0.0.1\nport: 8080\nthreads: auto\nformats_repo_url: https://g.org/r\n\
                 cache_dir: /tmp/c\nverbosity: info\n\
                 sources:\n  output: /o\n  input_db: https://h.org/db\n  additional: /a\n",
            )
            .unwrap();
            assert_eq!(one(&l, Key::Host), "127.0.0.1");
            assert_eq!(one(&l, Key::Port), "8080");
            assert_eq!(one(&l, Key::Threads), "auto");
            assert_eq!(one(&l, Key::FormatsRepoUrl), "https://g.org/r");
            assert_eq!(one(&l, Key::CacheDir), "/tmp/c");
            assert_eq!(one(&l, Key::Verbosity), "info");
            assert_eq!(one(&l, Key::Output), "/o");
            assert_eq!(one(&l, Key::InputDb), "https://h.org/db");
            assert_eq!(one(&l, Key::Additional), "/a");
        }

        #[test]
        fn numbers_and_quoted_numbers_are_the_same_text() {
            assert_eq!(one(&layer("port: 8080").unwrap(), Key::Port), "8080");
            assert_eq!(one(&layer("port: '8080'").unwrap(), Key::Port), "8080");
        }

        #[test]
        fn a_wrongly_typed_number_reaches_the_parser_as_text() {
            assert_eq!(one(&layer("threads: 1.5").unwrap(), Key::Threads), "1.5");
            assert_eq!(one(&layer("port: true").unwrap(), Key::Port), "true");
        }

        #[test]
        fn the_tier_names_file_and_key() {
            let l = layer("sources:\n  output: /o\n").unwrap();
            assert_eq!(
                l.0[&Key::Output].tier,
                Tier::File {
                    path: "/conf/freeports-backend.yaml".into(),
                    key: "sources.output"
                }
            );
        }
    }

    mod lists {
        use super::*;

        #[test]
        fn cors_origins_is_a_list() {
            let l = layer("cors_origins:\n  - https://a.org\n  - https://b.org\n").unwrap();
            assert_eq!(
                l.0[&Key::CorsOrigins].value,
                RawValue::Many(vec!["https://a.org".into(), "https://b.org".into()])
            );
        }

        #[test]
        fn an_empty_list_is_said_not_absent() {
            let l = layer("cors_origins: []\n").unwrap();
            assert_eq!(l.0[&Key::CorsOrigins].value, RawValue::Many(vec![]));
        }

        #[test]
        fn a_string_where_a_list_is_expected_is_refused() {
            let err = layer("cors_origins: https://a.org\n").unwrap_err();
            assert!(err.to_string().contains("cors_origins"), "{err}");
        }
    }

    mod refused {
        use super::*;

        #[test]
        fn an_unknown_top_level_key() {
            let err = layer("prot: 8080\n").unwrap_err().to_string();
            assert!(
                err.contains("prot") && err.contains("freeports-backend.yaml"),
                "{err}"
            );
        }

        #[test]
        fn an_unknown_source_key() {
            let err = layer("sources:\n  outptu: /o\n").unwrap_err().to_string();
            assert!(err.contains("outptu"), "{err}");
        }

        #[test]
        fn malformed_yaml() {
            assert!(layer("port: [8080\n").is_err());
        }

        #[test]
        fn a_top_level_that_is_not_a_mapping() {
            assert!(layer("- port\n").is_err());
        }

        #[test]
        fn a_missing_file_names_its_path() {
            let err = read(Path::new("/nonexistent/x.yaml"))
                .unwrap_err()
                .to_string();
            assert!(err.contains("/nonexistent/x.yaml"), "{err}");
        }
    }
}
