#![doc = "Why supplied connection settings were rejected, with the parser failure kept as the source."]

use super::ConnectionCause;
use clams_storage_sqlite::api::catalogue::ConfigurationReason;
use std::error::Error;
use std::fmt;

#[doc = r" Why supplied connection settings were rejected, with the parser failure behind it."]
#[doc = r""]
#[doc = r" `Display` renders only the closed, secret-free reason, never a supplied value. The"]
#[doc = r" parser or validator failure stays the error source; it renders only its type name"]
#[doc = r" because its own text can echo descriptors, keys, or endpoints."]
#[non_exhaustive]
pub struct ConfigurationRejection {
    reason: Option<ConfigurationReason>,
    cause: Option<ConnectionCause>,
}

impl ConfigurationRejection {
    #[doc = r" A rejection for a named reason with no lower-level failure."]
    #[must_use]
    pub const fn new(reason: ConfigurationReason) -> Self {
        Self {
            reason: Some(reason),
            cause: None,
        }
    }

    #[doc = r" A rejection for a named reason found by a parser or validator failure."]
    pub fn because<E: Error + Send + Sync + 'static>(
        reason: ConfigurationReason,
        cause: E,
    ) -> Self {
        Self {
            reason: Some(reason),
            cause: Some(ConnectionCause::new(cause)),
        }
    }

    #[doc = r" A rejection found by a parser or validator failure that names no user-facing reason."]
    pub fn unclassified<E: Error + Send + Sync + 'static>(cause: E) -> Self {
        Self {
            reason: None,
            cause: Some(ConnectionCause::new(cause)),
        }
    }

    #[doc = r" Builds a `map_err` constructor naming `reason` and keeping the parser failure."]
    pub fn caused<E: Error + Send + Sync + 'static>(
        reason: impl Into<ConfigurationReason>,
    ) -> impl FnOnce(E) -> Self {
        let reason = reason.into();
        move |cause| Self::because(reason, cause)
    }

    #[doc = r" The closed reason, when the rejection names one."]
    #[must_use]
    pub const fn reason(&self) -> Option<ConfigurationReason> {
        self.reason
    }
}

impl From<ConfigurationReason> for ConfigurationRejection {
    fn from(reason: ConfigurationReason) -> Self {
        Self::new(reason)
    }
}

impl From<clams_storage_sqlite::api::catalogue::ConfigurationRule> for ConfigurationRejection {
    fn from(rule: clams_storage_sqlite::api::catalogue::ConfigurationRule) -> Self {
        Self::new(rule.into())
    }
}

#[doc = r" Fails with a rejection for `reason`, converted into the family's error."]
pub(crate) fn reject<T, E: From<ConfigurationRejection>>(
    reason: impl Into<ConfigurationReason>,
) -> Result<T, E> {
    Err(E::from(ConfigurationRejection::new(reason.into())))
}

impl fmt::Display for ConfigurationRejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.reason {
            Some(reason) => fmt::Display::fmt(&reason, formatter),
            None => formatter.write_str("rejected by its parser or validator"),
        }
    }
}

impl fmt::Debug for ConfigurationRejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.reason {
            Some(reason) => write!(formatter, "ConfigurationRejection({})", reason.code()),
            None => formatter.write_str("ConfigurationRejection(unclassified)"),
        }
    }
}

impl Error for ConfigurationRejection {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        let cause: &(dyn Error + 'static) = self.cause.as_ref()?;
        Some(cause)
    }
}
