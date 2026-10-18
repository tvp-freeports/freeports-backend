//! Fixtures for unit tests: the datasets of `tests/fixtures/`, loaded synchronously.

use std::path::{Path, PathBuf};

use crate::config::{SourceLocation, Sources};
use crate::dataset::{self, Dataset};
use crate::model::Model;

pub fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// `fixture`'s output and input-db, with `additional` (a directory under `tests/fixtures/`, or
/// `None` for no additional source).
pub fn dataset_with(fixture_name: &str, additional: Option<&Path>) -> Dataset {
    let f = fixture(fixture_name);
    let sources = Sources {
        output: SourceLocation::LocalDir(f.join("output")),
        input_db: SourceLocation::LocalDir(f.join("input-db")),
        additional: additional.map(|p| SourceLocation::LocalDir(p.to_owned())),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(dataset::load(&sources))
        .unwrap_or_else(|e| panic!("{fixture_name}: {e}"))
}

pub fn dataset(fixture_name: &str) -> Dataset {
    dataset_with(
        fixture_name,
        Some(&fixture(fixture_name).join("additional")),
    )
}

pub fn model(fixture_name: &str) -> Model {
    Model::build(&dataset(fixture_name))
}

/// `tiny` with a copy of its additional directory lacking `except`.
pub fn tiny_without(except: &[&str]) -> Model {
    let dir = tempfile::tempdir().unwrap();
    for entry in std::fs::read_dir(fixture("tiny").join("additional")).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if !except.contains(&name.as_str()) {
            std::fs::copy(entry.path(), dir.path().join(&name)).unwrap();
        }
    }
    Model::build(&dataset_with("tiny", Some(dir.path())))
}

/// `tiny` with no additional source at all.
pub fn tiny_bare() -> Model {
    Model::build(&dataset_with("tiny", None))
}
