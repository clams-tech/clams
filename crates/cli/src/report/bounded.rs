#![doc = r" Bounded report rendering."]

use crate::storage::CliResult;

pub(super) const MAX_CLI_OUTPUT_BYTES: usize = 64 * 1024 * 1024;

#[doc = r" Renders compact JSON within the CLI output limit, applying global `--fields` when set."]
pub(super) fn bounded_render<T: serde::Serialize + ?Sized>(value: &T) -> CliResult<String> {
    let fields = crate::presentation::json_fields();
    let mut output = BoundedOutput::new(MAX_CLI_OUTPUT_BYTES);
    let encoded = if fields.is_empty() {
        serde_json::to_writer(&mut output, value)
    } else {
        let projected =
            crate::presentation::project_json_fields(serde_json::to_value(value)?, &fields);
        serde_json::to_writer(&mut output, &projected)
    };
    let text = output.finish()?;
    encoded?;
    Ok(text)
}

pub(super) struct BoundedOutput {
    bytes: Vec<u8>,
    maximum: usize,
    exceeded: bool,
}

impl BoundedOutput {
    pub(super) const fn new(maximum: usize) -> Self {
        Self {
            bytes: Vec::new(),
            maximum,
            exceeded: false,
        }
    }

    pub(super) fn finish(self) -> CliResult<String> {
        if self.exceeded {
            return Err(format!(
                "report output exceeds the {MAX_CLI_OUTPUT_BYTES}-byte CLI output limit"
            )
            .into());
        }
        Ok(String::from_utf8(self.bytes)?)
    }
}

impl std::io::Write for BoundedOutput {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let Some(next) = self.bytes.len().checked_add(bytes.len()) else {
            self.exceeded = true;
            return Err(std::io::Error::other("report output limit"));
        };
        if next > self.maximum {
            self.exceeded = true;
            return Err(std::io::Error::other("report output limit"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
