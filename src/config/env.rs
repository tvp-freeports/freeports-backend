//! The environment tier, between the file and the command line.
//!
//! A variable is never split: a list-valued setting gets its whole raw value as one element, the
//! way `FREEPORTS_TARGET_LIST` works for the `freeports` command.

use std::collections::HashMap;
use std::ffi::OsString;

use super::tier::{Key, Tier};
use super::{Layer, Raw, RawValue};

/// How the environment is read: a function from variable name to value, so tests can pass a map.
pub type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// The value of one variable, or `None` when it says nothing.
///
/// An empty value says nothing, like an absent one: container tooling commonly writes `VAR=` to
/// mean "not set", and an empty value is never a valid setting anyway. A value that is not UTF-8 is
/// ignored with a warning — almost always an accident of the shell, not an intention.
pub fn var(env: EnvLookup, name: &str, warnings: &mut Vec<String>) -> Option<String> {
    let value = env(name)?;
    match value.into_string() {
        Ok(text) if text.trim().is_empty() => None,
        Ok(text) => Some(text),
        Err(_) => {
            warnings.push(format!(
                "environment variable `{name}` is not valid UTF-8 and was ignored"
            ));
            None
        }
    }
}

pub fn layer(env: EnvLookup, warnings: &mut Vec<String>) -> Layer {
    let mut values = HashMap::new();
    for key in Key::ALL {
        if let Some(text) = var(env, key.env(), warnings) {
            let value = if key.is_list() {
                RawValue::Many(vec![text])
            } else {
                RawValue::One(text)
            };
            values.insert(
                key,
                Raw {
                    value,
                    tier: Tier::Env(key.env()),
                },
            );
        }
    }
    Layer(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), OsString::from(v)))
            .collect();
        move |name| map.get(name).cloned()
    }

    mod reading {
        use super::*;

        #[test]
        fn an_empty_environment_is_an_empty_layer() {
            let mut w = vec![];
            assert!(layer(&lookup(&[]), &mut w).0.is_empty());
            assert!(w.is_empty());
        }

        #[test]
        fn every_variable_reaches_its_key() {
            let pairs: Vec<(&str, &str)> = Key::ALL.iter().map(|k| (k.env(), "x")).collect();
            let l = layer(&lookup(&pairs), &mut vec![]);
            for key in Key::ALL {
                assert_eq!(l.0[&key].tier, Tier::Env(key.env()));
            }
        }

        #[test]
        fn an_empty_value_says_nothing() {
            let l = layer(&lookup(&[("FREEPORTS_BACKEND_PORT", "  ")]), &mut vec![]);
            assert!(l.0.is_empty());
        }

        #[test]
        fn other_variables_are_ignored() {
            let l = layer(
                &lookup(&[("FREEPORTS_PORT", "1"), ("PORT", "2")]),
                &mut vec![],
            );
            assert!(l.0.is_empty());
        }
    }

    mod lists {
        use super::*;

        #[test]
        fn a_list_variable_is_one_element_never_split() {
            let l = layer(
                &lookup(&[(
                    "FREEPORTS_BACKEND_CORS_ORIGIN",
                    "https://a.org,https://b.org",
                )]),
                &mut vec![],
            );
            assert_eq!(
                l.0[&Key::CorsOrigins].value,
                RawValue::Many(vec!["https://a.org,https://b.org".into()])
            );
        }
    }

    #[cfg(unix)]
    mod not_utf8 {
        use super::*;
        use std::os::unix::ffi::OsStringExt;

        #[test]
        fn is_ignored_with_a_warning_naming_the_variable() {
            let env = |name: &str| {
                (name == "FREEPORTS_BACKEND_PORT").then(|| OsString::from_vec(vec![0xff, 0xfe]))
            };
            let mut w = vec![];
            assert!(layer(&env, &mut w).0.is_empty());
            assert_eq!(w.len(), 1);
            assert!(w[0].contains("FREEPORTS_BACKEND_PORT"), "{}", w[0]);
        }
    }
}
