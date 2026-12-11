//! Logging rules, checked on the source so that they cover code no test runs.

use std::fs;
use std::path::{Path, PathBuf};

fn rust_files(directory: &Path) -> Vec<PathBuf> {
    let paths = fs::read_dir(directory).unwrap().map(|entry| entry.unwrap().path());
    paths.flat_map(|path| if path.is_dir() { rust_files(&path) } else { vec![path] }).collect()
}

fn sources() -> Vec<(String, String)> {
    let files = rust_files(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")));
    files.iter().map(|path| (path.display().to_string(), fs::read_to_string(path).unwrap())).collect()
}

#[test]
fn every_error_and_warning_names_its_action() {
    for (path, source) in sources() {
        for macro_name in ["tracing::error!(", "tracing::warn!("] {
            for call in source.split(macro_name).skip(1) {
                assert!(call.trim_start().starts_with("action = "), "{path}: {}", call.lines().next().unwrap());
            }
        }
    }
}

#[test]
fn background_tasks_keep_their_request() {
    for (path, source) in sources() {
        assert!(path.ends_with("observe.rs") || !source.contains("tokio::spawn("), "{path}: use observe::spawn");
    }
}

/// Axum's extractors answer a bad request with their own, technical, message.
#[test]
fn handlers_use_extractors_that_reveal_nothing() {
    for (path, source) in sources() {
        assert!(!source.contains("): Json<"), "{path}: use JsonBody");
        assert!(!source.contains("): Path<"), "{path}: use Ids");
    }
}
