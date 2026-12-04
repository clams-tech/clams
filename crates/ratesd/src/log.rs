#![doc = r" Error reporting to the daemon log."]
use std::{
    error::Error,
    io::{self, Write},
    sync::atomic::{AtomicBool, Ordering},
};

#[doc = "Writes operational errors to standard error without terminating the daemon on write failures."]
#[derive(Debug, Default)]
pub(crate) struct ErrorLog {
    broken: AtomicBool,
}

impl ErrorLog {
    #[doc = "Construct an active error log."]
    pub(crate) const fn new() -> Self {
        Self {
            broken: AtomicBool::new(false),
        }
    }

    #[doc = "Print an operational failure and its causes to standard error."]
    pub(crate) fn report(&self, context: &str, error: &(dyn Error + 'static)) {
        if self.broken.load(Ordering::Relaxed) {
            return;
        }
        let mut stderr = io::stderr().lock();
        self.report_to(&mut stderr, context, error);
    }

    #[doc = "Print an operational failure and its causes to `writer`, disabling future writes on"]
    #[doc = "persistent I/O failure instead of aborting the daemon."]
    pub(crate) fn report_to(
        &self,
        writer: &mut (impl Write + ?Sized),
        context: &str,
        error: &(dyn Error + 'static),
    ) {
        if self.broken.load(Ordering::Relaxed) {
            return;
        }
        if let Err(write_error) = write_report(writer, context, error) {
            if write_error.kind() == io::ErrorKind::Interrupted {
                if let Err(retry_error) = write_report(writer, context, error)
                    && retry_error.kind() != io::ErrorKind::Interrupted
                {
                    self.broken.store(true, Ordering::Relaxed);
                }
            } else {
                self.broken.store(true, Ordering::Relaxed);
            }
        }
    }
}

#[doc = "Print an operational failure and its causes to `writer`. Request data is never logged, and"]
#[doc = "no error type in this crate carries a URL or credential."]
pub(crate) fn write_report(
    writer: &mut (impl Write + ?Sized),
    context: &str,
    error: &(dyn Error + 'static),
) -> io::Result<()> {
    let mut chain = vec![error.to_string()];
    let mut cause = error.source();
    while let Some(source) = cause {
        chain.push(source.to_string());
        cause = source.source();
    }
    writeln!(writer, "{context}: {}", chain.join(": "))
}
