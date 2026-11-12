use std::path::PathBuf;

/// Everything that can go wrong loading, saving or validating data.
#[derive(Debug, thiserror::Error)]
pub enum DataError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: ron::error::SpannedError,
    },
    #[error("serialize: {0}")]
    Serialize(#[from] ron::Error),
    /// A value broke a rule; the message names the table, row and field.
    #[error("invalid data: {0}")]
    Invalid(String),
}

/// Shorthand for `Err(DataError::Invalid(..))` when `cond` is false.
pub fn ensure(cond: bool, msg: impl FnOnce() -> String) -> Result<(), DataError> {
    if cond {
        Ok(())
    } else {
        Err(DataError::Invalid(msg()))
    }
}

/// Rejects NaN/inf (they would also break byte-stable RON output).
pub fn ensure_finite(v: f32, what: impl FnOnce() -> String) -> Result<(), DataError> {
    ensure(v.is_finite(), || format!("{} is not finite ({v})", what()))
}
