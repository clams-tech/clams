#![doc = r" On-disk series files, atomic rewrite and strict row loading."]
use std::{
    fmt::Write as _,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use clams_rates::{ModelError, UtcHour, parse_price};
use tokio::io::AsyncWriteExt;

use crate::series::{Series, SeriesError};

const HEADER: &str = "timestamp,price";

#[doc = "Which family a persisted series belongs to."]
#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    #[doc = "A Bitstamp hourly market, labelled by candle end."]
    Bitstamp,
    #[doc = "A FRED daily series, labelled by the end of its observation date."]
    Fred,
}

impl Kind {
    const fn directory(self) -> &'static str {
        match self {
            Self::Bitstamp => "bitstamp",
            Self::Fred => "fred",
        }
    }
}

#[doc = "Why a stored series could not be read or written."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum StoreError {
    #[doc = "A filesystem operation failed."]
    #[error("{operation} {path}")]
    Io {
        operation: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[doc = "The file is not valid UTF-8."]
    #[error("{path} is not valid UTF-8")]
    Utf8 {
        path: PathBuf,
        #[source]
        source: std::str::Utf8Error,
    },
    #[doc = "Rendering a series failed."]
    #[error("rendering a series failed")]
    Render(#[from] std::fmt::Error),
    #[doc = "The file is not a valid series file."]
    #[error("{path} line {line} is malformed")]
    Malformed {
        path: PathBuf,
        line: usize,
        #[source]
        source: RowFault,
    },
    #[doc = "The file's rows violate a series invariant."]
    #[error("{path} is not a valid series")]
    Invalid {
        path: PathBuf,
        #[source]
        source: SeriesError,
    },
}

#[doc = "Why one stored row was rejected."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum RowFault {
    #[doc = "The header or field count was wrong."]
    #[error("expected `timestamp,price`")]
    Shape,
    #[doc = "The timestamp or price was invalid."]
    #[error(transparent)]
    Value(#[from] ModelError),
}

#[doc = "Atomically rewritten series files under one data directory. A single process owns it."]
#[derive(Clone, Debug)]
pub(crate) struct Store {
    root: PathBuf,
}

impl Store {
    #[doc = "A store rooted at `root`; nothing is touched until a read or write."]
    pub(crate) const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn path(&self, kind: Kind, name: &str) -> PathBuf {
        self.root.join(kind.directory()).join(format!("{name}.csv"))
    }

    #[doc = "Load a series. A missing file is an empty series: nothing has been fetched yet."]
    pub(crate) async fn load(&self, kind: Kind, name: &str) -> Result<Series, StoreError> {
        let path = self.path(kind, name);
        let bytes = match tokio::fs::read(&path).await {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Series::default()),
            Err(source) => {
                return Err(StoreError::Io {
                    operation: "reading",
                    path,
                    source,
                });
            }
        };
        let text = std::str::from_utf8(&bytes).map_err(|source| StoreError::Utf8 {
            path: path.clone(),
            source,
        })?;
        parse(text, &path)
    }

    #[doc = "Replace the stored series through a temporary file and an atomic rename."]
    pub(crate) async fn save(
        &self,
        kind: Kind,
        name: &str,
        series: &Series,
    ) -> Result<(), StoreError> {
        let path = self.path(kind, name);
        let temporary = path.with_extension("csv.tmp");
        let text = render(series)?;
        write_atomically(&temporary, &path, text.as_bytes())
            .await
            .map_err(|(operation, source)| StoreError::Io {
                operation,
                path,
                source,
            })
    }
}

async fn write_atomically(
    temporary: &Path,
    path: &Path,
    bytes: &[u8],
) -> Result<(), (&'static str, std::io::Error)> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| ("creating directory for", error))?;
    }
    let mut file = tokio::fs::File::create(temporary)
        .await
        .map_err(|error| ("creating", error))?;
    file.write_all(bytes)
        .await
        .map_err(|error| ("writing", error))?;
    file.sync_all().await.map_err(|error| ("syncing", error))?;
    drop(file);
    tokio::fs::rename(temporary, path)
        .await
        .map_err(|error| ("replacing", error))
}

fn render(series: &Series) -> Result<String, std::fmt::Error> {
    let mut text = String::with_capacity(series.rows().len().saturating_mul(24));
    writeln!(text, "{HEADER}")?;
    for (at, price) in series.rows() {
        writeln!(text, "{at},{price}")?;
    }
    Ok(text)
}

fn parse(text: &str, path: &Path) -> Result<Series, StoreError> {
    let mut lines = text.strip_suffix('\n').unwrap_or(text).split('\n');
    let malformed = |line: usize, source: RowFault| StoreError::Malformed {
        path: path.to_path_buf(),
        line,
        source,
    };
    if lines.next() != Some(HEADER) {
        return Err(malformed(1, RowFault::Shape));
    }
    let rows = (2..)
        .zip(lines)
        .map(|(number, line)| parse_row(line).map_err(|source| malformed(number, source)))
        .collect::<Result<Vec<_>, _>>()?;
    Series::new(rows).map_err(|source| StoreError::Invalid {
        path: path.to_path_buf(),
        source,
    })
}

fn parse_row(line: &str) -> Result<(UtcHour, rust_decimal::Decimal), RowFault> {
    let (Some((timestamp, price)), false) = (line.split_once(','), line.matches(',').count() > 1)
    else {
        return Err(RowFault::Shape);
    };
    Ok((UtcHour::parse_unix_seconds(timestamp)?, parse_price(price)?))
}
