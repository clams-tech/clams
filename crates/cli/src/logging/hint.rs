#![doc = r" The hint, after an unexpected failure, that tells the user how to attach their logs."]
#![doc = r""]
#![doc = r" A failure is unexpected when the user cannot fix it by changing their input: a sync or"]
#![doc = r" rate failure the engine classifies as unexpected, or a filesystem, network or storage-adapter"]
#![doc = r" error. Usage, validation and lookup errors, including a missing or existing path the user"]
#![doc = r" named, get no hint; their message already says what to do."]

use std::error::Error;

use clams_engine::connections::ConnectionSyncError;

#[doc = r" The line printed after an unexpected failure."]
pub(crate) const REPORT_HINT: &str = "If this keeps happening, run 'clams-cli logs export --since 1h --output clams-log.txt' and attach the file when reporting it.";

#[doc = r" I/O error kinds that name a path or input the user chose and can change."]
const USER_FIXABLE_IO: &[std::io::ErrorKind] = &[
    std::io::ErrorKind::NotFound,
    std::io::ErrorKind::AlreadyExists,
    std::io::ErrorKind::InvalidInput,
    std::io::ErrorKind::InvalidFilename,
    std::io::ErrorKind::NotADirectory,
    std::io::ErrorKind::IsADirectory,
];

#[doc = r" Whether `error` comes from I/O, a storage adapter or an unexpected sync failure rather than"]
#[doc = r" from user input."]
pub(crate) fn after_error(error: &(dyn Error + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(cause) = current {
        let unexpected_io = cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| !USER_FIXABLE_IO.contains(&io.kind()));
        let unexpected_sync = cause
            .downcast_ref::<ConnectionSyncError>()
            .is_some_and(|error| error.is_unexpected());
        if unexpected_io
            || unexpected_sync
            || matches!(
                cause.downcast_ref::<clams_engine::EngineError>(),
                Some(
                    clams_engine::EngineError::Io { .. }
                        | clams_engine::EngineError::Adapter(_)
                        | clams_engine::EngineError::RootIdentityMismatch
                )
            )
        {
            return true;
        }
        current = cause.source();
    }
    false
}
