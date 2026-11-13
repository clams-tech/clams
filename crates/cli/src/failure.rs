#![doc = r" CLI failure chain formatting and error context."]

use std::error::Error;
use std::fmt;

mod json_fault;
use json_fault::JsonFault;

#[doc = r" A user-facing error that keeps the error it was raised from as its source."]
#[derive(Debug)]
struct Chained {
    outer: Box<dyn Error>,
    source: Box<dyn Error>,
}

impl fmt::Display for Chained {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.outer, formatter)
    }
}

impl Error for Chained {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.source.as_ref())
    }
}

fn chain(outer: Box<dyn Error>, source: Box<dyn Error>) -> Box<dyn Error> {
    Box::new(Chained { outer, source })
}

#[doc = r" Wrap a source error with a user-facing message, keeping the source for the"]
#[doc = r" `caused by` chain. Use only for errors that cannot echo input values."]
pub(crate) fn context<E>(message: impl Into<String>) -> impl FnOnce(E) -> Box<dyn Error>
where
    E: Into<Box<dyn Error>>,
{
    let message = message.into();
    move |source| chain(message.into(), source.into())
}

#[doc = r" Raise a typed error that keeps the failure which caused it as its source."]
pub(crate) fn caused_by<E, O>(outer: O) -> impl FnOnce(E) -> Box<dyn Error>
where
    E: Into<Box<dyn Error>>,
    O: Error + 'static,
{
    move |source| chain(Box::new(outer), source.into())
}

#[doc = r" Wrap a JSON error with a user-facing message, keeping only its class and"]
#[doc = r" position so quoted input values never reach the output."]
pub(crate) fn json_context(
    message: impl Into<String>,
) -> impl FnOnce(serde_json::Error) -> Box<dyn Error> {
    let message = message.into();
    move |source| chain(message.into(), Box::new(JsonFault::from(&source)))
}
