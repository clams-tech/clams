#![doc = "Error-cause chaining: the `CauseSource` box and the `Caused` trait that wraps a classified failure with its lower-level source."]

use std::error::Error;

#[doc = r" Thread-safe lower-level error that caused a classified failure."]
pub type CauseSource = Box<dyn Error + Send + Sync + 'static>;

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
    move |source| error.with_cause(Box::new(source))
}
