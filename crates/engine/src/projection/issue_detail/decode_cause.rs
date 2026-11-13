#![doc = r" Withheld decoder failure behind a rejected retained issue detail."]

use std::{error::Error, fmt};

#[doc = r" The decoder failure behind retained detail that matches no expected shape."]
#[doc = r""]
#[doc = r" Decoder messages quote retained values and name internal types, so `Display`"]
#[doc = r" says only that details are withheld, and the chain stops here. The wrapped"]
#[doc = r" failure stays available to programmatic callers through [`DecodeCause::cause`]."]
pub struct DecodeCause {
    cause: serde_json::Error,
}

impl DecodeCause {
    pub(super) const fn new(cause: serde_json::Error) -> Self {
        Self { cause }
    }

    #[doc = r" Borrows the decoder failure; its text can quote retained values."]
    #[must_use]
    pub const fn cause(&self) -> &serde_json::Error {
        &self.cause
    }
}

impl fmt::Debug for DecodeCause {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("DecodeCause")
    }
}

impl fmt::Display for DecodeCause {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("decoder details withheld because they can quote retained data")
    }
}

impl Error for DecodeCause {}
