//! RON load/save with the single formatting used for every data file.
//!
//! Floats are `f32` (Unity's own precision) and RON prints them in Rust's
//! shortest round-trip form, so load -> save is byte-identical.

use crate::DataError;
use serde::{de::DeserializeOwned, Serialize};
use std::path::Path;

/// Pretty-prints `value` as RON: 2-space indent, `\n` newlines, trailing newline.
pub fn to_ron<T: Serialize>(value: &T) -> Result<String, DataError> {
    let cfg = ron::ser::PrettyConfig::new()
        .indentor("  ")
        .new_line("\n")
        .separate_tuple_members(false)
        .enumerate_arrays(false);
    let mut s = ron::ser::to_string_pretty(value, cfg)?;
    s.push('\n');
    Ok(s)
}

/// [`to_ron`] with arrays on one line: for `ui.ron`, whose tens of thousands of small number arrays
/// would otherwise take a line each.
pub fn to_ron_compact<T: Serialize>(value: &T) -> Result<String, DataError> {
    let cfg = ron::ser::PrettyConfig::new()
        .indentor("  ")
        .new_line("\n")
        .separate_tuple_members(false)
        .enumerate_arrays(false)
        .compact_arrays(true);
    let mut s = ron::ser::to_string_pretty(value, cfg)?;
    s.push('\n');
    Ok(s)
}

/// Parses RON text; `path` is only used in the error.
pub fn from_ron<T: DeserializeOwned>(text: &str, path: &Path) -> Result<T, DataError> {
    ron::from_str(text).map_err(|source| DataError::Parse {
        path: path.to_owned(),
        source,
    })
}

/// Reads and parses a RON file.
pub fn load<T: DeserializeOwned>(path: &Path) -> Result<T, DataError> {
    let text = std::fs::read_to_string(path).map_err(|source| DataError::Io {
        path: path.to_owned(),
        source,
    })?;
    from_ron(&text, path)
}

/// Writes `value` as RON, creating parent directories.
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), DataError> {
    let io = |source| DataError::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    std::fs::write(path, to_ron(value)?).map_err(io)
}
