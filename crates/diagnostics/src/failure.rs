#![doc = r" Internal diagnostics failure carrying a reason and its cause."]
use std::error::Error;
use std::fmt;

use crate::Reason;

#[doc = r" A diagnostics failure: the safe, persistable reason plus the underlying cause."]
#[doc = r""]
#[doc = r" Causes can contain paths and operating-system text, so artifacts and status"]
#[doc = r" output persist only the [`Reason`]. Internal layers keep the cause until a"]
#[doc = r" sink converts the failure into its reason."]
#[derive(Debug)]
pub(crate) struct Failure {
    reason: Reason,
    cause: Option<Box<dyn Error + Send + Sync>>,
}

impl Failure {
    pub(crate) fn caused<E>(reason: Reason, cause: E) -> Self
    where
        E: Error + Send + Sync + 'static,
    {
        Self {
            reason,
            cause: Some(Box::new(cause)),
        }
    }

    pub(crate) fn because<E>(reason: Reason) -> impl FnOnce(E) -> Self
    where
        E: Error + Send + Sync + 'static,
    {
        move |cause| Self::caused(reason, cause)
    }

    pub(crate) const fn reason(&self) -> Reason {
        self.reason
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.reason.as_str())
    }
}

impl Error for Failure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.cause {
            Some(cause) => Some(cause.as_ref()),
            None => None,
        }
    }
}

impl From<Reason> for Failure {
    fn from(reason: Reason) -> Self {
        Self {
            reason,
            cause: None,
        }
    }
}

impl From<Failure> for Reason {
    fn from(failure: Failure) -> Self {
        failure.reason
    }
}
