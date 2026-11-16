#![doc = r" The standard Helvetica and Helvetica-Bold fonts: their PDF names and the advance widths text is measured with."]

use pdf_writer::Name;

#[doc = r" Helvetica advance widths for `WinAnsi` bytes 0x20 to 0xFF, each in units of four thousandths"]
#[doc = r" of the font size, rounded up so measured text is never narrower than drawn text."]
#[doc = r" Bytes `WinAnsi` leaves undefined carry a full em as a bound."]
const REGULAR: &[u8; 224] = b"\
    \x46\x46\x59\x8b\x8b\xdf\xa7\x30\x54\x54\x62\x92\x46\x54\x46\x46\
    \x8b\x8b\x8b\x8b\x8b\x8b\x8b\x8b\x8b\x8b\x46\x46\x92\x92\x92\x8b\
    \xfe\xa7\xa7\xb5\xb5\xa7\x99\xc3\xb5\x46\x7d\xa7\x8b\xd1\xb5\xc3\
    \xa7\xc3\xb5\xa7\x99\xb5\xa7\xec\xa7\xa7\x99\x46\x46\x46\x76\x8b\
    \x54\x8b\x8b\x7d\x8b\x8b\x46\x8b\x8b\x38\x38\x7d\x38\xd1\x8b\x8b\
    \x8b\x8b\x54\x7d\x46\x8b\x7d\xb5\x7d\x7d\x7d\x54\x41\x54\x92\xfa\
    \x8b\xfa\x38\x8b\x54\xfa\x8b\x8b\x54\xfa\xa7\x54\xfa\xfa\x99\xfa\
    \xfa\x38\x38\x54\x54\x58\x8b\xfa\x54\xfa\x7d\x54\xec\xfa\x7d\xa7\
    \x46\x54\x8b\x8b\x8b\x8b\x41\x8b\x54\xb9\x5d\x8b\x92\x54\xb9\x54\
    \x64\x92\x54\x54\x54\x8b\x87\x46\x54\x54\x5c\x8b\xd1\xd1\xd1\x99\
    \xa7\xa7\xa7\xa7\xa7\xa7\xfa\xb5\xa7\xa7\xa7\xa7\x46\x46\x46\x46\
    \xb5\xb5\xc3\xc3\xc3\xc3\xc3\x92\xc3\xb5\xb5\xb5\xb5\xa7\xa7\x99\
    \x8b\x8b\x8b\x8b\x8b\x8b\xdf\x7d\x8b\x8b\x8b\x8b\x46\x46\x46\x46\
    \x8b\x8b\x8b\x8b\x8b\x8b\x8b\x92\x99\x8b\x8b\x8b\x8b\x7d\x8b\x7d";

#[doc = r" Helvetica-Bold advance widths for bytes 0x20 to 0x7E, in the same units."]
const BOLD: &[u8; 95] = b"\
    \x46\x54\x77\x8b\x8b\xdf\xb5\x3c\x54\x54\x62\x92\x46\x54\x46\x46\
    \x8b\x8b\x8b\x8b\x8b\x8b\x8b\x8b\x8b\x8b\x54\x54\x92\x92\x92\x99\
    \xf4\xb5\xb5\xb5\xb5\xa7\x99\xc3\xb5\x46\x8b\xb5\x99\xd1\xb5\xc3\
    \xa7\xc3\xb5\xa7\x99\xb5\xa7\xec\xa7\xa7\x99\x54\x46\x54\x92\x8b\
    \x54\x8b\x99\x8b\x99\x8b\x54\x99\x99\x46\x46\x8b\x46\xdf\x99\x99\
    \x99\x99\x62\x8b\x54\x99\x8b\xc3\x8b\x8b\x7d\x62\x46\x62\x92";

#[doc = r" Thousandths of the font size per table unit."]
const UNIT: f32 = 4.0;
#[doc = r" Bold glyphs above 0x7E are measured as this multiple of the regular width, an upper bound."]
const BOLD_HIGH_FACTOR: f32 = 1.5;

#[doc = r" One of the two standard fonts a report PDF uses."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Font {
    #[doc = r" Helvetica."]
    Regular,
    #[doc = r" Helvetica-Bold."]
    Bold,
}

impl Font {
    #[doc = r" The standard font's PostScript name."]
    pub(super) const fn base_font(self) -> Name<'static> {
        match self {
            Self::Regular => Name(b"Helvetica"),
            Self::Bold => Name(b"Helvetica-Bold"),
        }
    }

    #[doc = r" The name page resources give the font."]
    pub(super) const fn resource(self) -> Name<'static> {
        match self {
            Self::Regular => Name(b"F1"),
            Self::Bold => Name(b"F2"),
        }
    }

    fn glyph(self, byte: u8) -> f32 {
        let index = usize::from(byte).checked_sub(0x20);
        let regular = index
            .and_then(|index| REGULAR.get(index))
            .map_or(1000.0, |width| f32::from(*width) * UNIT);
        match self {
            Self::Regular => regular,
            Self::Bold => index
                .and_then(|index| BOLD.get(index))
                .map_or(regular * BOLD_HIGH_FACTOR, |width| f32::from(*width) * UNIT),
        }
    }

    #[doc = r" The advance width of `WinAnsi` `bytes` at `size` points."]
    pub(super) fn width(self, bytes: &[u8], size: f32) -> f32 {
        bytes.iter().map(|byte| self.glyph(*byte)).sum::<f32>() * size / 1000.0
    }
}
