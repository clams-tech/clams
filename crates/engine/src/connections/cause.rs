#![doc = "The underlying failure behind a sanitized connection error, rendered without secrets."]

use std::error::Error;
use std::fmt;

#[doc = r" The underlying failure behind a sanitized connection error."]
#[doc = r""]
#[doc = r" Parser and decoder errors can echo configuration text such as descriptors,"]
#[doc = r" keys, or endpoints, so `Display` says only that details are withheld, never the"]
#[doc = r" failure's text or type, and the chain stops here. The wrapped failure stays"]
#[doc = r" available to programmatic callers through [`ConnectionCause::cause`]."]
pub struct ConnectionCause {
    cause: Box<dyn Error + Send + Sync + 'static>,
}

impl ConnectionCause {
    #[doc = r" Wraps the concrete failure that made the connection operation fail."]
    pub fn new<E: Error + Send + Sync + 'static>(cause: E) -> Self {
        Self {
            cause: Box::new(cause),
        }
    }

    #[doc = r" Borrows the wrapped failure; its text may contain configuration data."]
    #[must_use]
    pub fn cause(&self) -> &(dyn Error + Send + Sync + 'static) {
        self.cause.as_ref()
    }
}

impl fmt::Debug for ConnectionCause {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ConnectionCause")
    }
}

impl fmt::Display for ConnectionCause {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("details withheld because they can echo configuration or source data")
    }
}

impl Error for ConnectionCause {}
