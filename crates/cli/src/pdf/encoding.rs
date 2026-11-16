#![doc = r" Encodes text in `WinAnsi`, the single-byte encoding of the standard PDF fonts, refusing any other character."]

use super::PdfError;

#[doc = r" The characters of bytes 0x80 to 0x9F; `None` marks a byte `WinAnsi` leaves undefined."]
const HIGH: [Option<char>; 32] = [
    Some('\u{20AC}'),
    None,
    Some('\u{201A}'),
    Some('\u{0192}'),
    Some('\u{201E}'),
    Some('\u{2026}'),
    Some('\u{2020}'),
    Some('\u{2021}'),
    Some('\u{02C6}'),
    Some('\u{2030}'),
    Some('\u{0160}'),
    Some('\u{2039}'),
    Some('\u{0152}'),
    None,
    Some('\u{017D}'),
    None,
    None,
    Some('\u{2018}'),
    Some('\u{2019}'),
    Some('\u{201C}'),
    Some('\u{201D}'),
    Some('\u{2022}'),
    Some('\u{2013}'),
    Some('\u{2014}'),
    Some('\u{02DC}'),
    Some('\u{2122}'),
    Some('\u{0161}'),
    Some('\u{203A}'),
    Some('\u{0153}'),
    None,
    Some('\u{017E}'),
    Some('\u{0178}'),
];

fn byte(character: char) -> Option<u8> {
    let code = u32::from(character);
    let [low, _, _, _] = code.to_le_bytes();
    if (0x20..0x7F).contains(&code) || (0xA0..=0xFF).contains(&code) {
        return Some(low);
    }
    (0x80..=0x9F)
        .zip(HIGH)
        .find_map(|(byte, high)| (high == Some(character)).then_some(byte))
}

#[doc = r" The `WinAnsi` bytes of `text`, or the first character `WinAnsi` cannot hold."]
pub(super) fn encode(text: &str) -> Result<Vec<u8>, PdfError> {
    text.chars()
        .map(|character| byte(character).ok_or(PdfError::Unencodable(character)))
        .collect()
}
