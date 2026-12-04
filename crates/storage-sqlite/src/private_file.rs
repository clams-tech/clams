#![doc = "Private database-file creation and owner-only permissions for credential-bearing SQLite files."]

#[cfg(windows)]
use std::borrow::Cow;
use std::{fs::File, fs::OpenOptions, io, path::Path};
#[cfg(windows)]
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    sync::OnceLock,
};

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

pub(crate) fn create(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    options.mode(0o600);
    let file = options.open(path)?;
    #[cfg(windows)]
    if let Err(error) = restrict_path(path) {
        drop(file);
        drop(std::fs::remove_file(path));
        return Err(error);
    }
    Ok(file)
}

#[doc = "Restricts `path` and any `-wal` / `-shm` sidecars to owner-only permissions."]
#[doc = "# Errors"]
#[doc = "Returns an I/O error if setting permissions on the database or an existing sidecar fails."]
#[cfg(unix)]
pub fn restrict_database(path: &Path) -> io::Result<()> {
    for suffix in ["", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        match std::fs::set_permissions(Path::new(&name), std::fs::Permissions::from_mode(0o600)) {
            Ok(()) => {}
            Err(error) if !suffix.is_empty() && error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[doc = "Restricts `path` and any `-wal` / `-shm` sidecars to an owner-only DACL."]
#[doc = "# Errors"]
#[doc = "Returns an I/O error if querying or setting the DACL fails."]
#[cfg(windows)]
pub fn restrict_database(path: &Path) -> io::Result<()> {
    for suffix in ["", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        let target = Path::new(&name);
        match std::fs::metadata(target) {
            Ok(_) => restrict_path(target)?,
            Err(error) if !suffix.is_empty() && error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[doc = "Checks metadata for `path` on platforms without POSIX modes or Windows ACLs."]
#[doc = "# Errors"]
#[doc = "Returns an I/O error if inspecting `path` metadata fails."]
#[cfg(not(any(unix, windows)))]
pub fn restrict_database(path: &Path) -> io::Result<()> {
    std::fs::metadata(path).map(drop)
}

#[cfg(windows)]
static CURRENT_USER_SID: OnceLock<String> = OnceLock::new();

#[cfg(windows)]
fn system_tool(name: &str) -> PathBuf {
    if let Some(root) = std::env::var_os("SystemRoot")
        && !root.is_empty()
    {
        return PathBuf::from(root).join("System32").join(name);
    }
    PathBuf::from(name)
}

#[cfg(windows)]
fn current_user_sid() -> io::Result<&'static str> {
    if let Some(cached) = CURRENT_USER_SID.get() {
        return Ok(cached.as_str());
    }
    let output = Command::new(system_tool("whoami.exe"))
        .args(["/user", "/fo", "csv", "/nh"])
        .stdin(Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "whoami.exe failed with {}",
            output.status
        )));
    }
    let stdout = String::from_utf8(output.stdout).map_err(io::Error::other)?;
    let sid = parse_whoami_sid(&stdout)
        .ok_or_else(|| io::Error::other("could not parse current user SID from whoami.exe"))?;
    drop(CURRENT_USER_SID.set(sid.to_owned()));
    CURRENT_USER_SID
        .get()
        .map(String::as_str)
        .ok_or_else(|| io::Error::other("current user SID cache unavailable"))
}

#[cfg(windows)]
fn parse_whoami_sid(csv_line: &str) -> Option<&str> {
    let line = csv_line
        .lines()
        .find(|entry| !entry.trim().is_empty())?
        .trim();
    let (_, quoted_sid) = line.rsplit_once("\",\"")?;
    let sid = quoted_sid.trim_end_matches('"');
    let valid = sid.starts_with("S-1-")
        && sid
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-' || byte == b'S');
    valid.then_some(sid)
}

#[cfg(windows)]
fn icacls_target(path: &Path) -> Cow<'_, Path> {
    let Some(text) = path.to_str() else {
        return Cow::Borrowed(path);
    };
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return Cow::Owned(PathBuf::from(format!(r"\\{unc}")));
    }
    if let Some(stripped) = text.strip_prefix(r"\\?\") {
        return Cow::Owned(PathBuf::from(stripped));
    }
    Cow::Borrowed(path)
}

#[cfg(windows)]
fn restrict_path(path: &Path) -> io::Result<()> {
    let sid = current_user_sid()?;
    let target = icacls_target(path);
    let grant_user = format!("*{sid}:(F)");
    let output = Command::new(system_tool("icacls.exe"))
        .arg(target.as_ref())
        .args([
            "/inheritance:r",
            "/remove:g",
            "*S-1-5-32-545",
            "*S-1-5-32-544",
            "*S-1-1-0",
            "*S-1-5-11",
            "/grant:r",
            &grant_user,
        ])
        .stdin(Stdio::null())
        .output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        return Err(io::Error::other(format!(
            "icacls failed to restrict {}: {detail}",
            path.display()
        )));
    }
    Ok(())
}
