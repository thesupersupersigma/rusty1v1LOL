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
