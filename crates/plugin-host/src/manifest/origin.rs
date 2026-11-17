#![doc = r" An HTTPS origin a connector plugin's manifest approves: `https://host[:port]` and nothing more."]

use std::fmt;
use std::str::FromStr;

use url::Url;

use super::ManifestError;

#[doc = r" An approved HTTPS origin, `https://host[:port]`."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin(Url);

impl fmt::Display for Origin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0.origin().ascii_serialization())
    }
}

impl Origin {
    pub(crate) fn admits(&self, url: &Url) -> bool {
        url.origin() == self.0.origin()
    }
}

#[doc = r" Whether `url` names a host and nothing more: no user, path, query or fragment."]
pub(super) fn bare(url: &Url) -> bool {
    url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
}

impl FromStr for Origin {
    type Err = ManifestError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let rejected = || ManifestError::Origin(value.to_owned());
        let url = Url::parse(value).or(Err(rejected()))?;
        if url.scheme() == "https" && bare(&url) {
            Ok(Self(url))
        } else {
            Err(rejected())
        }
    }
}
