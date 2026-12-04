#![doc = "Error-cause chaining: the `CauseSource` wrapper and the `Caused` trait that wraps a classified failure with its lower-level source."]

use std::error::Error;
use std::fmt;

#[doc = r" Opaque thread-safe lower-level error that caused a classified failure."]
#[derive(Debug)]
pub struct CauseSource(Box<dyn Error + Send + Sync + 'static>);

impl CauseSource {
    pub(crate) fn new(source: impl Error + Send + Sync + 'static) -> Self {
        Self(Box::new(source))
    }
}

impl AsRef<dyn Error + 'static> for CauseSource {
    fn as_ref(&self) -> &(dyn Error + 'static) {
        self.0.as_ref()
    }
}

impl fmt::Display for CauseSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

impl Error for CauseSource {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.0.source()
    }
}

#[doc = r" Errors which can wrap a classified failure together with its lower-level cause."]
pub trait Caused: Sized {
    #[doc = r" Builds the cause wrapper around a classified failure and its lower-level error."]
    fn caused(error: Box<Self>, source: CauseSource) -> Self;

    #[doc = r" Wraps this failure with the lower-level error which produced it."]
    #[must_use]
    fn with_cause(self, source: CauseSource) -> Self {
        Self::caused(Box::new(self), source)
    }

    #[doc = r" The failure wrapped by a cause wrapper, or `None` for an unwrapped failure."]
    fn wrapped(&self) -> Option<&Self>;

    #[doc = r" The classified failure, without any cause wrappers."]
    fn kind(&self) -> &Self {
        self.wrapped().map_or(self, Self::kind)
    }
}

pub(crate) fn because<E, C>(error: E) -> impl FnOnce(C) -> E
where
    E: Caused,
    C: Error + Send + Sync + 'static,
{
    move |source| error.with_cause(CauseSource::new(source))
}
