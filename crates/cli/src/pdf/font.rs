#![doc = r" The embedded Noto Sans Regular and Bold faces: which characters they can show and the advance widths text is measured with."]

use ttf_parser::{Face, GlyphId};

use super::PdfError;

const REGULAR: &[u8] = include_bytes!("fonts/NotoSans-Regular.ttf");
const BOLD: &[u8] = include_bytes!("fonts/NotoSans-Bold.ttf");

#[doc = r" Which of the two embedded faces a run of text is drawn in."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Style {
    #[doc = r" Noto Sans Regular."]
    Regular,
    #[doc = r" Noto Sans Bold."]
    Bold,
}

impl Style {
    #[doc = r" Both styles, in the order their font objects are written."]
    pub(super) const ALL: [Self; 2] = [Self::Regular, Self::Bold];

    #[doc = r" The face's PostScript name."]
    pub(super) const fn postscript_name(self) -> &'static str {
        match self {
            Self::Regular => "NotoSans-Regular",
            Self::Bold => "NotoSans-Bold",
        }
    }

    #[doc = r" The face's TrueType file, embedded whole and subset per document."]
    pub(super) const fn file(self) -> &'static [u8] {
        match self {
            Self::Regular => REGULAR,
            Self::Bold => BOLD,
        }
    }
}

#[doc = r" Both embedded faces, parsed once per rendered document."]
pub(super) struct Faces {
    regular: Face<'static>,
    bold: Face<'static>,
}

impl Faces {
    #[doc = r" Parses the embedded faces."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" [`PdfError::EmbeddedFont`] when an embedded file is not a readable TrueType font."]
    pub(super) fn parse() -> Result<Self, PdfError> {
        let parse = |style: Style| {
            Face::parse(style.file(), 0).map_err(|error| PdfError::EmbeddedFont {
                font: style.postscript_name(),
                reason: error.to_string(),
            })
        };
        Ok(Self {
            regular: parse(Style::Regular)?,
            bold: parse(Style::Bold)?,
        })
    }

    #[doc = r" The face drawn for `style`."]
    pub(super) const fn face(&self, style: Style) -> &Face<'static> {
        match style {
            Style::Regular => &self.regular,
            Style::Bold => &self.bold,
        }
    }

    #[doc = r" The font text of `style` is measured and drawn with."]
    pub(super) const fn font(&self, style: Style) -> Font<'_> {
        Font {
            face: self.face(style),
            style,
        }
    }
}

#[doc = r" One embedded face in one style, cheap to copy."]
#[derive(Clone, Copy)]
pub(super) struct Font<'faces> {
    face: &'faces Face<'static>,
    style: Style,
}

impl Font<'_> {
    #[doc = r" The style this font draws."]
    pub(super) const fn style(self) -> Style {
        self.style
    }

    #[doc = r" The glyph `character` is drawn with, or `None` when the face has none or it is a control character."]
    pub(super) fn glyph(self, character: char) -> Option<GlyphId> {
        if character.is_control() {
            return None;
        }
        self.face.glyph_index(character)
    }

    #[doc = r" `text` unchanged when the face can show every character of it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" [`PdfError::Unencodable`] naming the first character the face has no glyph for."]
    pub(super) fn check(self, text: &str) -> Result<&str, PdfError> {
        match text
            .chars()
            .find(|character| self.glyph(*character).is_none())
        {
            Some(character) => Err(PdfError::Unencodable(character)),
            None => Ok(text),
        }
    }

    #[doc = r" The advance width of `glyph` in thousandths of the font size."]
    pub(super) fn advance(self, glyph: GlyphId) -> f32 {
        let units = f32::from(self.face.units_per_em());
        let advance = self.face.glyph_hor_advance(glyph).unwrap_or(0);
        f32::from(advance) * 1000.0 / units
    }

    #[doc = r" The advance width of `text` at `size` points; characters without a glyph measure nothing."]
    pub(super) fn width(self, text: &str, size: f32) -> f32 {
        text.chars()
            .filter_map(|character| self.glyph(character))
            .map(|glyph| self.advance(glyph))
            .sum::<f32>()
            * size
            / 1000.0
    }
}
