#![doc = r" Output file preparation and bounded file reads."]

use std::{
    fs::File,
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
};

#[doc = r" Reads at most `maximum` bytes from a file, or from stdin when the path is `-`."]
pub(crate) fn read_up_to(path: &Path, maximum: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if path == Path::new("-") {
        io::stdin().lock().take(maximum).read_to_end(&mut bytes)?;
    } else {
        File::open(path)?.take(maximum).read_to_end(&mut bytes)?;
    }
    Ok(bytes)
}

#[doc = r" A report file destination. `-` is captured to a temporary file and copied to stdout."]
pub(crate) struct OutputTarget {
    path: PathBuf,
    captured: Option<CapturedOutput>,
}

impl OutputTarget {
    pub(crate) fn prepare(requested: &Path) -> io::Result<Self> {
        if requested == Path::new("-") {
            let captured = CapturedOutput::new();
            Ok(Self {
                path: captured.path.clone(),
                captured: Some(captured),
            })
        } else {
            Ok(Self {
                path: std::path::absolute(requested)?,
                captured: None,
            })
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    #[doc = r" Publishes a stdout capture and returns `-`, or returns the real path."]
    pub(crate) fn commit(self) -> io::Result<PathBuf> {
        if let Some(captured) = self.captured {
            captured.finish()?;
            super::session::mark_status_on_stderr();
            Ok(PathBuf::from("-"))
        } else {
            Ok(self.path)
        }
    }
}

struct CapturedOutput {
    path: PathBuf,
    finished: bool,
}

impl CapturedOutput {
    fn new() -> Self {
        Self {
            path: std::env::temp_dir().join(format!(
                "clams-cli-{}-{}.out",
                std::process::id(),
                clams_ledger::Uuid::new_v4()
            )),
            finished: false,
        }
    }

    fn finish(mut self) -> io::Result<()> {
        let mut file = File::open(&self.path)?;
        let mut stdout = io::stdout().lock();
        io::copy(&mut file, &mut stdout)?;
        stdout.flush()?;
        drop(file);
        std::fs::remove_file(&self.path)?;
        self.finished = true;
        Ok(())
    }
}

impl Drop for CapturedOutput {
    fn drop(&mut self) {
        if !self.finished {
            let _removed = std::fs::remove_file(&self.path);
        }
    }
}
