#![doc = r"Arguments of the backup and restore commands."]

use super::{Args, PathBuf};

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams backup book.sqlite3\n  clams backup portable.sqlite3 --include-credentials",
    after_long_help = "Examples:\n  clams backup book.sqlite3\n  clams backup portable.sqlite3 --include-credentials\n  clams backup book.sqlite3 --json\n\nThe default backup excludes saved sync credentials. --include-credentials includes authentication and trust material and fails if a configured authenticated connection is missing required material. Restore recreates the book with saved credentials ready for sync; providers must still be reachable and accept those credentials. Liquid viewing descriptors are included with --include-credentials and excluded by default. Acquired Liquid asset and amount facts are included in every backup, so journals can be rebuilt offline.\n\nHuman output names the backup file. JSON uses schema clams.backup.v1 with destination, root_id, data_revision and credentials_included. Results go to stdout; errors go to stderr. Exit 0 means the backup was written, 1 means an existing destination, missing credential material or storage failure, and 2 means invalid arguments."
)]
pub(crate) struct BackupArgs {
    #[doc = r" New backup file to write. It must not already exist and must not lie inside the root."]
    #[arg(value_name = "FILE")]
    pub output: PathBuf,
    #[doc = r" Include saved sync credentials and certificates. The backup then contains secrets and can resume authenticated sync after restore."]
    #[arg(long)]
    pub include_credentials: bool,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams restore book.sqlite3 ./restored-book\n  clams restore portable.sqlite3 ./portable-book --json",
    after_long_help = r#"Examples:
  clams restore book.sqlite3 ./restored-book
  clams restore book.sqlite3 ./restored-book --json
  clams backup --root ./book portable.sqlite3 --include-credentials
  clams restore portable.sqlite3 ./portable-book

Creates a new book containing the backup's configuration, archived facts, annotations, cached rates and published journals. Fresh journals can be reported immediately. Restore does not sync connections, fetch exchange rates or process journals. If journals are missing or stale, run clams journals process --root ./restored-book using your restored destination.

Default backups exclude saved sync credentials and Liquid viewing descriptors; save any required credentials again with connection update before authenticated sync. A backup created with backup --include-credentials restores its saved authentication and trust material automatically. There is no separate credentials flag on restore. Providers must still be reachable and accept those credentials; the book retains its saved connection endpoints.

BACKUP_FILE must be a supported Clams v1 backup file. DEST_DIR must be a new path; existing data is never replaced, and unsupported formats are not migrated. --root is rejected: select the restored book with DEST_DIR. CLAMS_ROOT does not select a restore destination.

Human output identifies the restored book. --json uses schema clams.restore.v1 with root, root_id and data_revision; it does not process the book. Invalid arguments exit 2; unsupported or missing backups, existing destinations and I/O failures exit 1 with errors on stderr.
"#
)]
pub(crate) struct RestoreArgs {
    #[doc = r" Backup file written by `backup`."]
    #[arg(value_name = "BACKUP_FILE")]
    pub input: PathBuf,
    #[doc = r" New data root to create from the backup. It must not already exist."]
    #[arg(value_name = "DEST_DIR")]
    pub destination: PathBuf,
}
