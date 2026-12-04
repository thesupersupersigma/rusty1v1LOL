//! CSV helpers shared by the generators. Every error names file, row and column.

use crate::Res;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// A whole CSV file, rows kept in file order.
pub struct Table {
    pub path: PathBuf,
    pub headers: Vec<String>,
    pub rows: Vec<Row>,
}

/// One CSV row, addressable by column name.
pub struct Row {
    pub line: usize,
    cols: HashMap<String, String>,
    path: PathBuf,
}

pub fn read_csv(path: &Path) -> Res<Table> {
    let mut rdr = csv::ReaderBuilder::new()
        .flexible(false)
        .from_path(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let headers: Vec<String> = rdr
        .headers()?
        .iter()
        .map(|h| h.trim_start_matches('\u{feff}').to_owned())
        .collect();
    let mut rows = Vec::new();
    for (i, rec) in rdr.records().enumerate() {
        let rec = rec.map_err(|e| format!("{}: {e}", path.display()))?;
        let cols = headers
            .iter()
            .cloned()
            .zip(rec.iter().map(str::to_owned))
            .collect();
        rows.push(Row {
            line: i + 2,
            cols,
            path: path.to_owned(),
        });
    }
    Ok(Table {
        path: path.to_owned(),
        headers,
        rows,
    })
}

impl Row {
    /// Raw string of column `col`; error if the column does not exist.
    pub fn str(&self, col: &str) -> Res<&str> {
        self.cols.get(col).map(String::as_str).ok_or_else(|| {
            format!("{}:{}: no column {col:?}", self.path.display(), self.line).into()
        })
    }

    /// Parses column `col` with `FromStr`.
    pub fn parse<T: FromStr>(&self, col: &str) -> Res<T>
    where
        T::Err: std::fmt::Display,
    {
        let s = self.str(col)?.trim();
        s.parse::<T>().map_err(|e| {
            format!(
                "{}:{}: column {col:?} = {s:?}: {e}",
                self.path.display(),
                self.line
            )
            .into()
        })
    }

    pub fn f32(&self, col: &str) -> Res<f32> {
        self.parse(col)
    }

    pub fn i32(&self, col: &str) -> Res<i32> {
        self.parse(col)
    }

    /// `1`/`0`, `true`/`false`, `True`/`False`.
    pub fn bool(&self, col: &str) -> Res<bool> {
        match self.str(col)?.trim() {
            "1" | "true" | "True" | "TRUE" => Ok(true),
            "0" | "false" | "False" | "FALSE" => Ok(false),
            s => Err(format!(
                "{}:{}: column {col:?} = {s:?} is not a bool",
                self.path.display(),
                self.line
            )
            .into()),
        }
    }

    /// `None` for an empty cell, else parsed.
    pub fn opt<T: FromStr>(&self, col: &str) -> Res<Option<T>>
    where
        T::Err: std::fmt::Display,
    {
        if self.str(col)?.trim().is_empty() {
            Ok(None)
        } else {
            self.parse(col).map(Some)
        }
    }
}

/// Serializes with the shared data-crate formatting.
pub fn ron<T: serde::Serialize>(value: &T) -> Res<String> {
    Ok(rusty1v1_data::io::to_ron(value)?)
}

/// The Unity project export the data comes from.
pub fn export(re: &Path) -> PathBuf {
    re.join("../ripped/unity/AssetRipper_export_20261111_234728/ExportedProject")
}

/// The value of the `<key>:` lines of a Unity YAML file: at least one, and all equal.
pub fn yaml_value(path: &Path, key: &str) -> Res<String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let head = format!("{key}:");
    let mut values = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix(head.as_str()))
        .map(str::trim);
    let first = values
        .next()
        .ok_or_else(|| format!("{}: no {head}", path.display()))?;
    if values.any(|v| v != first) {
        return Err(format!("{}: {head} values differ", path.display()).into());
    }
    Ok(first.to_owned())
}

/// A constant that only exists in the original code: `v`, after checking that the decompiled
/// `file` (under `ignored/decompiled/1v1/`) still contains `needle`.
pub fn cited(re: &Path, file: &str, needle: &str, v: f32) -> Res<f32> {
    let path = re.join("../decompiled/1v1").join(file);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if text.contains(needle) {
        Ok(v)
    } else {
        Err(format!("{}: no longer contains {needle:?}", path.display()).into())
    }
}
