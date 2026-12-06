#![doc = r" Terminal presentation: files, session state and output writers."]

mod confirm;
mod cursor;
mod document;
mod files;
mod record;
mod session;
mod terminal;
mod write;


pub(crate) use confirm::{confirm_removal, prompt_yes};
pub(crate) use cursor::{
    decode as decode_cursor, decode_optional as decode_optional_cursor, encode as encode_cursor,
    encode_optional as encode_optional_cursor, push_continuation,
};
pub(crate) use document::render as render_document;
pub(crate) use files::{OutputTarget, read_up_to};
pub(crate) use record::plain_record;
pub(crate) use session::{columns, explicit_root, install, json_mode, plain, status_on_stderr};
pub(crate) use terminal::{prompt_secret_tty, restore_terminal};
pub(crate) use write::{
    concise_help_exit, format_json, notice, stream_stdout, write_clap_json_error, write_error,
    write_stderr_text, write_stdout_text,
};
