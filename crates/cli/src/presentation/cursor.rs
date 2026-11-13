#![doc = "The one human hint that tells a reader how to request the next page of a listing."]

#[doc = "Appends the next-page hint for `argument`, the exact `--cursor` value, quoted for a POSIX shell."]
pub(crate) fn push_continuation(message: &mut String, argument: &str) {
    let quoted = argument.replace('\'', "'\\''");
    message.push_str("\n\nMore results remain. Continue with --cursor '");
    message.push_str(&quoted);
    message.push_str("' and the same selection.");
}
