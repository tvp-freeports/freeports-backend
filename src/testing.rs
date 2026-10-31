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
    load(
        &f.join("output"),
        &f.join("input-db"),
        additional,
        fixture_name,
    )
}

/// `tiny` without its run record: a copy of its output lacking `run.json`, with `additional`.
pub fn tiny_unrecorded(additional: Option<&Path>) -> Dataset {
    let output = tempfile::tempdir().unwrap();
    copy_except(
        &fixture("tiny").join("output"),
        output.path(),
        &["run.json"],
    );
    load(
        output.path(),
        &fixture("tiny").join("input-db"),
        additional,
        "tiny unrecorded",
    )
}

/// Every file of `from` but `except` (directories whole), into `to`.
pub fn copy_except(from: &Path, to: &Path, except: &[&str]) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if except.contains(&name.as_str()) {
            continue;
        }
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir(to.join(&name)).unwrap();
            copy_except(&entry.path(), &to.join(&name), &[]);
        } else {
            std::fs::copy(entry.path(), to.join(&name)).unwrap();
        }
    }
}

fn load(output: &Path, input_db: &Path, additional: Option<&Path>, what: &str) -> Dataset {
    let sources = Sources {
        output: SourceLocation::LocalDir(output.to_owned()),
        input_db: SourceLocation::LocalDir(input_db.to_owned()),
        additional: additional.map(|p| SourceLocation::LocalDir(p.to_owned())),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(dataset::load(&sources))
        .unwrap_or_else(|e| panic!("{what}: {e}"))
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
    copy_except(&fixture("tiny").join("additional"), dir.path(), except);
    Model::build(&dataset_with("tiny", Some(dir.path())))
}

/// `tiny` with nothing but what is required: no run record, no additional source.
pub fn tiny_bare() -> Model {
    Model::build(&tiny_unrecorded(None))
}
