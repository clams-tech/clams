#![doc = r" Embeds the fonts a document draws with: one two-byte code per distinct character shared by both faces, each face subset to the glyphs it draws, and the font, width, glyph-map and `ToUnicode` objects."]

use std::collections::{BTreeMap, BTreeSet};

use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Finish, Name, Pdf, Rect, Ref, Str};
use subsetter::GlyphRemapper;

use super::PdfError;
use super::font::{Faces, Font, Style};
use super::layout::{Op, Page};

#[doc = r" The objects one embedded face is written as."]
#[derive(Clone, Copy)]
pub(super) struct FontRefs {
    #[doc = r" The `Type0` font page resources name."]
    pub(super) font: Ref,
    #[doc = r" Its `CIDFontType2` descendant."]
    pub(super) cid: Ref,
    #[doc = r" The font descriptor."]
    pub(super) descriptor: Ref,
    #[doc = r" The subset TrueType file."]
    pub(super) file: Ref,
    #[doc = r" The stream mapping each code to the subset's glyph."]
    pub(super) glyph_map: Ref,
}

#[doc = r" The code of every character the document draws, numbered from 1 in character order."]
pub(super) struct Codes(BTreeMap<char, u16>);

fn texts(pages: &[Page]) -> impl Iterator<Item = (Style, &str)> {
    pages
        .iter()
        .flat_map(|page| &page.ops)
        .filter_map(|op| match op {
            Op::Text { style, text, .. } => Some((*style, text.as_str())),
            Op::Rule { .. } => None,
        })
}

impl Codes {
    #[doc = r" Numbers the distinct characters of `pages`. Every drawn character has a glyph, so there"]
    #[doc = r" are fewer of them than the faces have glyphs, well inside two-byte codes."]
    pub(super) fn new(pages: &[Page]) -> Self {
        let characters: BTreeSet<char> = texts(pages).flat_map(|(_, text)| text.chars()).collect();
        Self(characters.into_iter().zip(1..=u16::MAX).collect())
    }

    #[doc = r" The big-endian two-byte codes of `text`, the bytes a text-showing operator draws."]
    pub(super) fn encode(&self, text: &str) -> Vec<u8> {
        text.chars()
            .filter_map(|character| self.0.get(&character))
            .flat_map(|code| code.to_be_bytes())
            .collect()
    }

    #[doc = r" The `ToUnicode` map shared by both fonts, mapping each code back to its character."]
    pub(super) fn to_unicode(&self) -> Vec<u8> {
        let mut cmap = UnicodeCmap::new(
            Name(b"Clams-UCS"),
            SystemInfo {
                registry: Str(b"Adobe"),
                ordering: Str(b"UCS"),
                supplement: 0,
            },
        );
        for (character, code) in &self.0 {
            cmap.pair(*code, *character);
        }
        cmap.finish().into_vec()
    }
}

#[doc = r" One face subset to the characters drawn in its style."]
struct Subset {
    file: Vec<u8>,
    #[doc = r" Each drawn code with its glyph in the subset and its advance width."]
    glyphs: BTreeMap<u16, (u16, f32)>,
}

fn subset(pages: &[Page], codes: &Codes, font: Font<'_>) -> Result<Subset, PdfError> {
    let style = font.style();
    let drawn: BTreeSet<char> = texts(pages)
        .filter(|(drawn, _)| *drawn == style)
        .flat_map(|(_, text)| text.chars())
        .collect();
    let mut remapper = GlyphRemapper::new();
    let mut glyphs = BTreeMap::new();
    for character in drawn {
        if let (Some(code), Some(glyph)) = (codes.0.get(&character), font.glyph(character)) {
            glyphs.insert(*code, (remapper.remap(glyph.0), font.advance(glyph)));
        }
    }
    let file =
        subsetter::subset(style.file(), 0, &remapper).map_err(|error| PdfError::EmbeddedFont {
            font: style.postscript_name(),
            reason: error.to_string(),
        })?;
    Ok(Subset { file, glyphs })
}

#[doc = r" Each code's subset glyph as big-endian pairs from code 0; codes the face does not draw map to glyph 0."]
fn glyph_map(subset: &Subset) -> Vec<u8> {
    let last = subset.glyphs.keys().next_back().copied().unwrap_or(0);
    (0..=last)
        .flat_map(|code| {
            subset
                .glyphs
                .get(&code)
                .map_or(0, |(glyph, _)| *glyph)
                .to_be_bytes()
        })
        .collect()
}

#[doc = r" Writes `style`'s face subset to the characters `pages` draw in it, as the objects of `refs`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" [`PdfError::EmbeddedFont`] when the face cannot be subset."]
pub(super) fn font(
    pdf: &mut Pdf,
    refs: FontRefs,
    to_unicode: Ref,
    pages: &[Page],
    codes: &Codes,
    faces: &Faces,
    style: Style,
) -> Result<(), PdfError> {
    let subset = subset(pages, codes, faces.font(style))?;
    let name = format!("{}+{}", subset_tag(style), style.postscript_name());
    let name = Name(name.as_bytes());
    pdf.type0_font(refs.font)
        .base_font(name)
        .encoding_predefined(Name(b"Identity-H"))
        .descendant_font(refs.cid)
        .to_unicode(to_unicode);
    let mut cid = pdf.cid_font(refs.cid);
    cid.subtype(CidFontType::Type2)
        .base_font(name)
        .system_info(SystemInfo {
            registry: Str(b"Adobe"),
            ordering: Str(b"Identity"),
            supplement: 0,
        })
        .font_descriptor(refs.descriptor)
        .default_width(0.0)
        .cid_to_gid_map_stream(refs.glyph_map);
    let mut widths = cid.widths();
    for (code, (_, advance)) in &subset.glyphs {
        widths.consecutive(*code, [*advance]);
    }
    widths.finish();
    cid.finish();
    descriptor(pdf, refs, name, faces, style);
    pdf.stream(refs.file, &subset.file);
    pdf.stream(refs.glyph_map, &glyph_map(&subset));
    Ok(())
}

#[doc = r" The six-letter subset tag PDF requires before a subset font's name; fixed per style because"]
#[doc = r" each document holds one subset of each face."]
const fn subset_tag(style: Style) -> &'static str {
    match style {
        Style::Regular => "CLAMSR",
        Style::Bold => "CLAMSB",
    }
}

#[doc = r" The vertical stem width viewers use for hinting, in glyph space."]
const fn stem(style: Style) -> f32 {
    match style {
        Style::Regular => 80.0,
        Style::Bold => 140.0,
    }
}

fn descriptor(pdf: &mut Pdf, refs: FontRefs, name: Name<'_>, faces: &Faces, style: Style) {
    let face = faces.face(style);
    let scale = 1000.0 / f32::from(face.units_per_em());
    let units = |value: i16| f32::from(value) * scale;
    let bbox = face.global_bounding_box();
    pdf.font_descriptor(refs.descriptor)
        .name(name)
        .flags(FontFlags::NON_SYMBOLIC)
        .bbox(Rect::new(
            units(bbox.x_min),
            units(bbox.y_min),
            units(bbox.x_max),
            units(bbox.y_max),
        ))
        .italic_angle(0.0)
        .ascent(units(face.ascender()))
        .descent(units(face.descender()))
        .cap_height(units(face.capital_height().unwrap_or(face.ascender())))
        .stem_v(stem(style))
        .font_file2(refs.file);
}
