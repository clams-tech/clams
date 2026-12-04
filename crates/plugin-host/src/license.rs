#![doc = r" A signed license the host fetched from a plugin's license server: the claim text and its minisign signature, bounded and kept out of Debug output, and handed to the plugin unverified."]

use std::fmt;

#[doc = r" Most bytes of a license's claim text."]
pub const MAX_LICENSE_MESSAGE_BYTES: usize = 1024;
#[doc = r" Most bytes of a license's signature text."]
pub const MAX_LICENSE_SIGNATURE_BYTES: usize = 4096;

#[doc = r" Why bytes are not a license the host can hand to a plugin."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LicenseError {
    #[doc = r" The claim text is empty, too long or not one line of printable ASCII."]
    #[error(
        "a license message must be 1 to {MAX_LICENSE_MESSAGE_BYTES} bytes of printable ASCII on one line"
    )]
    Message,
    #[doc = r" The signature text is empty, too long or not printable ASCII lines."]
    #[error(
        "a license signature must be 1 to {MAX_LICENSE_SIGNATURE_BYTES} bytes of printable ASCII lines"
    )]
    Signature,
}

#[doc = r" A license: the claim text exactly as its server signed it and the minisign signature text over"]
#[doc = r" it. The host never verifies it; the plugin does. Debug output never shows either, since a"]
#[doc = r" license can be a bearer credential at its publisher's server."]
#[derive(Clone, PartialEq, Eq)]
pub struct License {
    message: Vec<u8>,
    signature: Vec<u8>,
}

fn printable(byte: u8) -> bool {
    byte.is_ascii_graphic() || byte == b' '
}

impl License {
    #[doc = r" Bounds `message` and `signature` as a license."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LicenseError::Message`] unless `message` is 1 to [`MAX_LICENSE_MESSAGE_BYTES`]"]
    #[doc = r" bytes of printable ASCII, and [`LicenseError::Signature`] unless `signature` is 1 to"]
    #[doc = r" [`MAX_LICENSE_SIGNATURE_BYTES`] bytes of printable ASCII and line breaks."]
    pub fn try_new(message: Vec<u8>, signature: Vec<u8>) -> Result<Self, LicenseError> {
        if message.is_empty()
            || message.len() > MAX_LICENSE_MESSAGE_BYTES
            || !message.iter().copied().all(printable)
        {
            return Err(LicenseError::Message);
        }
        if signature.is_empty()
            || signature.len() > MAX_LICENSE_SIGNATURE_BYTES
            || !signature
                .iter()
                .all(|byte| printable(*byte) || matches!(byte, b'\n' | b'\r'))
        {
            return Err(LicenseError::Signature);
        }
        Ok(Self { message, signature })
    }

    #[doc = r" The claim text, exactly as the server signed it."]
    #[must_use]
    pub fn message(&self) -> &[u8] {
        &self.message
    }

    #[doc = r" The minisign signature file text over the message."]
    #[must_use]
    pub fn signature(&self) -> &[u8] {
        &self.signature
    }

    #[doc = r" Every part of the license a plugin's text must not echo: the message, the whole signature"]
    #[doc = r" and each of its lines."]
    pub(crate) fn secrets(&self) -> impl Iterator<Item = &[u8]> {
        [self.message.as_slice(), self.signature.as_slice()]
            .into_iter()
            .chain(
                self.signature
                    .split(|byte| matches!(byte, b'\n' | b'\r'))
                    .filter(|line| !line.is_empty()),
            )
    }
}

impl fmt::Debug for License {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("License(<redacted>)")
    }
}
