#![doc = r" Writes user-supplied text inside double quotes without letting it close them."]

use std::fmt;

#[doc = r" Writes text for display inside double quotes, escaping backslashes and double quotes so a"]
#[doc = r" label cannot close the quotes and imitate the identity that follows."]
pub struct QuotedText<'text>(pub &'text str);

impl fmt::Display for QuotedText<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for character in self.0.chars() {
            if matches!(character, '"' | '\\') {
                formatter.write_str("\\")?;
            }
            fmt::Write::write_char(formatter, character)?;
        }
        Ok(())
    }
}
