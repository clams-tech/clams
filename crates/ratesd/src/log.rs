#![doc = r" Error reporting to the daemon log."]
use std::{
    error::Error,
    io::{self, Write},
};

#[doc = "Print an operational failure and its causes to stderr. Request data is never logged, and"]
#[doc = "no error type in this crate carries a URL or credential. A failing stderr has no further channel to"]
#[doc = "report on, so the write failure is returned and callers stop the daemon rather than run unobserved."]
pub(crate) fn report(context: &str, error: &(dyn Error + 'static)) -> io::Result<()> {
    let mut chain = vec![error.to_string()];
    let mut cause = error.source();
    while let Some(source) = cause {
        chain.push(source.to_string());
        cause = source.source();
    }
    writeln!(io::stderr().lock(), "{context}: {}", chain.join(": "))
}
