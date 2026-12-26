use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("invalid {format} at byte {offset}: {message}")]
    Parse {
        format: &'static str,
        offset: usize,
        message: String,
    },
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("{0} is in use by another program")]
    InUse(PathBuf),
    #[error("{0} changed after the preview was created")]
    Changed(PathBuf),
    #[error("refused: {0}")]
    Refused(String),
    #[error("cancelled")]
    Cancelled,
}

impl Error {
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        let path = path.into();
        // 32 = ERROR_SHARING_VIOLATION, 33 = ERROR_LOCK_VIOLATION
        if cfg!(windows) && matches!(source.raw_os_error(), Some(32 | 33)) {
            return Error::InUse(path);
        }
        Error::Io { path, source }
    }

    /// Stable machine-readable code, used by the UI for localisation.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Io { .. } => "io",
            Error::Db(_) => "db",
            Error::Parse { .. } => "parse",
            Error::Unsupported(_) => "unsupported",
            Error::InUse(_) => "in_use",
            Error::Changed(_) => "changed",
            Error::Refused(_) => "refused",
            Error::Cancelled => "cancelled",
        }
    }
}

pub trait IoExt<T> {
    fn at(self, path: impl Into<PathBuf>) -> Result<T>;
}

impl<T> IoExt<T> for std::io::Result<T> {
    fn at(self, path: impl Into<PathBuf>) -> Result<T> {
        self.map_err(|e| Error::io(path, e))
    }
}
