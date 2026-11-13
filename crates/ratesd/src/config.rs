#![doc = r" Rates daemon configuration read from RATESD_ environment variables."]
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fmt,
    net::SocketAddr,
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    path::PathBuf,
    str::FromStr,
    time::Duration,
};

use hyper::header::HeaderName;

const PREFIX: &str = "RATESD_";

#[doc = "A secret string whose `Debug` output is redacted and which has no `Display`."]
#[derive(Clone)]
pub(crate) struct Secret(String);

impl Secret {
    #[doc = "Wrap a secret."]
    pub(crate) const fn new(value: String) -> Self {
        Self(value)
    }

    #[doc = "The secret text, for the single place that sends it upstream."]
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

#[doc = "A configuration problem. Messages name the variable, never its value."]
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ConfigError {
    #[doc = "A variable could not be parsed or was zero."]
    #[error("{name} is not a valid value: {reason}")]
    Invalid { name: &'static str, reason: String },
    #[doc = "A `RATESD_` variable is not valid Unicode."]
    #[error("an environment variable is not valid Unicode")]
    NotUnicode,
    #[doc = "A `RATESD_` variable is not one the server knows."]
    #[error("unknown configuration variable {0}")]
    Unknown(String),
}

#[doc = "Abuse bounds for the public listener."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub burst: NonZeroU32,
    pub per_minute: NonZeroU32,
    pub tracked_clients: NonZeroUsize,
    pub connections: NonZeroUsize,
    pub connection_lifetime: Duration,
}

#[doc = "Validated server configuration."]
#[derive(Clone, Debug)]
pub(crate) struct Config {
    pub listen: SocketAddr,
    pub data_dir: PathBuf,
    pub fred_api_key: Option<Secret>,
    pub client_ip_header: Option<HeaderName>,
    pub limits: Limits,
    pub refresh_interval: Duration,
}

type Vars = BTreeMap<String, String>;

const KNOWN: [&str; 10] = [
    "LISTEN",
    "DATA_DIR",
    "FRED_API_KEY",
    "CLIENT_IP_HEADER",
    "RATE_BURST",
    "RATE_PER_MINUTE",
    "TRACKED_CLIENTS",
    "MAX_CONNECTIONS",
    "CONNECTION_SECONDS",
    "REFRESH_SECONDS",
];

impl Config {
    #[doc = "Read `RATESD_*` variables from the process environment."]
    pub(crate) fn from_env() -> Result<Self, ConfigError> {
        Self::from_vars(std::env::vars_os())
    }

    #[doc = "Build a configuration from variable pairs; only names starting with `RATESD_` count."]
    pub(crate) fn from_vars(
        vars: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Result<Self, ConfigError> {
        let mut selected = Vars::new();
        for (name, value) in vars {
            let Some(name) = name.to_str() else {
                if name.as_encoded_bytes().starts_with(PREFIX.as_bytes()) {
                    return Err(ConfigError::NotUnicode);
                }
                continue;
            };
            let Some(name) = name.strip_prefix(PREFIX) else {
                continue;
            };
            if !KNOWN.contains(&name) {
                return Err(ConfigError::Unknown(format!("{PREFIX}{name}")));
            }
            let value = value.to_str().ok_or(ConfigError::NotUnicode)?;
            selected.insert(name.to_owned(), value.to_owned());
        }
        Self::from_selected(&selected)
    }

    fn from_selected(vars: &Vars) -> Result<Self, ConfigError> {
        Ok(Self {
            listen: parsed(vars, "LISTEN", "0.0.0.0:8080")?,
            data_dir: parsed(vars, "DATA_DIR", "data")?,
            fred_api_key: vars
                .get("FRED_API_KEY")
                .filter(|key| !key.is_empty())
                .map(|key| Secret::new(key.clone())),
            client_ip_header: vars
                .get("CLIENT_IP_HEADER")
                .map(|_| parsed(vars, "CLIENT_IP_HEADER", ""))
                .transpose()?,
            limits: Limits {
                burst: parsed(vars, "RATE_BURST", "100")?,
                per_minute: parsed(vars, "RATE_PER_MINUTE", "60")?,
                tracked_clients: parsed(vars, "TRACKED_CLIENTS", "10000")?,
                connections: parsed(vars, "MAX_CONNECTIONS", "256")?,
                connection_lifetime: seconds(vars, "CONNECTION_SECONDS", "60")?,
            },
            refresh_interval: seconds(vars, "REFRESH_SECONDS", "600")?,
        })
    }
}

fn seconds(vars: &Vars, name: &'static str, default: &str) -> Result<Duration, ConfigError> {
    let value: NonZeroU64 = parsed(vars, name, default)?;
    Ok(Duration::from_secs(value.get()))
}

fn parsed<T>(vars: &Vars, name: &'static str, default: &str) -> Result<T, ConfigError>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    let text = vars.get(name).map_or(default, String::as_str);
    text.parse().map_err(|error: T::Err| ConfigError::Invalid {
        name,
        reason: error.to_string(),
    })
}
