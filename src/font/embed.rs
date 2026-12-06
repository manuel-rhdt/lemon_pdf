//! Embedding a font program as a CIDFont (ISO 32000-1, 9.7) with the predefined CMap
//! `Identity-H`: the text is shown with two byte codes, which are the CIDs, and for a TrueType
//! font the glyph indices.
//!
//! Reading, subsetting and measuring the font is for the caller. It gives the font program, the
//! metrics of the font that the font descriptor needs, and for every CID that the text uses its
//! advance and its text; [`DocumentContext::embed_cid_font`] writes the objects that a viewer
//! needs to show the text and to find it again: the descriptor with the program, the widths,
//! the `ToUnicode` map (ISO 32000-1, 9.10.3, which PDF/A-2u and PDF/UA want for every CID that is
//! shown), and for a subset in PDF/A-1 the `CIDSet` that it wants (ISO 19005-1, 6.3.5).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io;

use super::descriptor::{
    cid_set, CidSetDict, FontDescriptor, FontFile3Dict, FontFile3Subtype, FontFlags, TrueTypeFontFileDict,
};
use super::type0::{CIDFont, CIDFontType, CompositeFont, MetricsEntry, Widths};
use super::{Font, FontType, FontUnit, ToUnicodeCMapDict};
use crate::conformance::PdfAPart;
use crate::object::{ByteString, IndirectReference, Name, Object};
use crate::DocumentContext;

/// The font program that is embedded.
#[derive(Debug, Clone, PartialEq)]
pub enum FontProgram {
    /// A TrueType font file (an sfnt with `glyf` outlines, `FontFile2`). The CIDs are its glyph indices.
    TrueType(Vec<u8>),
    /// The bare CFF table of a CID-keyed font (`FontFile3` of the subtype `CIDFontType0C`).
    CidKeyedCff(Vec<u8>),
}

/// What the font descriptor says about the font, in thousandths of the em.
#[derive(Debug, Clone, PartialEq)]
pub struct FontMetrics {
    /// The family of the font (`FontFamily`).
    pub family: Option<String>,
    /// `FontBBox`: the left, bottom, right and top edge of the box around all glyphs.
    pub bounding_box: [f64; 4],
    pub ascent: f64,
    /// Usually negative.
    pub descent: f64,
    pub cap_height: f64,
    pub x_height: f64,
    /// The thickness of the vertical stems (`StemV`); a viewer that substitutes the font uses it.
    pub stem_v: f64,
    /// The angle of the italic slant, counterclockwise from the vertical, in degrees.
    pub italic_angle: f64,
    pub flags: FontFlags,
}

impl Default for FontMetrics {
    fn default() -> Self {
        FontMetrics {
            family: None,
            bounding_box: [0.0; 4],
            ascent: 0.0,
            descent: 0.0,
            cap_height: 0.0,
            x_height: 0.0,
            stem_v: 0.0,
            italic_angle: 0.0,
            flags: FontFlags::NONSYMBOLIC,
        }
    }
}

/// A glyph that the text uses.
#[derive(Debug, Clone, PartialEq)]
pub struct EmbeddedGlyph {
    /// The advance, in thousandths of the em.
    pub advance: f64,
    /// The text that the glyph shows (for the `ToUnicode` map): a character, or the characters of a
    /// ligature. A glyph that stands for no text has the replacement character.
    pub text: String,
}

/// A font to embed, for [`DocumentContext::embed_cid_font`].
#[derive(Debug, Clone, PartialEq)]
pub struct CidFontProgram {
    /// The PostScript name of the font, with the tag of the subset (`ABCDEF+Name`) if it is one.
    pub name: String,
    pub program: FontProgram,
    pub metrics: FontMetrics,
    /// The glyphs that the text uses, by CID. The glyph 0 (`.notdef`) is not in it unless the text
    /// shows it.
    pub glyphs: BTreeMap<u16, EmbeddedGlyph>,
    /// Whether the font program has only the glyphs that the document uses: then PDF/A-1 wants the
    /// `CIDSet` that lists them, and the writer makes it.
    pub subset: bool,
}

/// The `W` array for the advances: a run of at least three CIDs in a row with one advance is a
/// range, the others are listed.
fn widths(glyphs: &BTreeMap<u16, EmbeddedGlyph>) -> Widths {
    let mut entries = vec![];
    let mut listed: Option<(u32, Vec<FontUnit>)> = None;
    let flush = |listed: &mut Option<(u32, Vec<FontUnit>)>, entries: &mut Vec<MetricsEntry>| {
        if let Some((start, advances)) = listed.take() {
            entries.push(MetricsEntry::Consecutive { start, advances });
        }
    };
    let items: Vec<(u32, FontUnit)> = glyphs.iter().map(|(cid, glyph)| (u32::from(*cid), FontUnit(glyph.advance))).collect();
    let mut index = 0;
    while index < items.len() {
        // the run of equal advances in consecutive CIDs that starts here
        let (cid, advance) = items[index];
        let mut end = index;
        while end + 1 < items.len() && items[end + 1].0 == items[end].0 + 1 && items[end + 1].1 == advance {
            end += 1;
        }
        if end - index >= 2 {
            flush(&mut listed, &mut entries);
            entries.push(MetricsEntry::Range { from: cid, to: items[end].0, advance });
            index = end + 1;
            continue;
        }
        // a single glyph joins the list if it follows the last one
        match &mut listed {
            Some((start, advances)) if *start + advances.len() as u32 == cid => advances.push(advance),
            _ => {
                flush(&mut listed, &mut entries);
                listed = Some((cid, vec![advance]));
            }
        }
        index += 1;
    }
    flush(&mut listed, &mut entries);
    Widths(entries)
}

/// The advances that a `W` array gives, by CID.
pub fn expand_widths(widths: &Widths) -> BTreeMap<u32, f64> {
    let mut map = BTreeMap::new();
    for entry in &widths.0 {
        match entry {
            MetricsEntry::Range { from, to, advance } => {
                for cid in *from..=*to {
                    map.insert(cid, advance.0);
                }
            }
            MetricsEntry::Consecutive { start, advances } => {
                for (offset, advance) in advances.iter().enumerate() {
                    map.insert(start + offset as u32, advance.0);
                }
            }
        }
    }
    map
}

/// The `ToUnicode` CMap: the text of every glyph, in sections of at most 100 entries.
fn to_unicode_cmap(name: &str, glyphs: &BTreeMap<u16, EmbeddedGlyph>) -> String {
    let mut text = format!(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (FontSpecific) /Ordering ({name}) /Supplement 0 >> def\n\
         /CMapName /FontSpecific-{name} def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n"
    );
    let entries: Vec<_> = glyphs.iter().collect();
    for chunk in entries.chunks(100) {
        let _ = writeln!(text, "{} beginbfchar", chunk.len());
        for (cid, glyph) in chunk {
            let _ = write!(text, "<{cid:04X}>\t<");
            for unit in glyph.text.encode_utf16() {
                let _ = write!(text, "{unit:04X}");
            }
            text.push_str(">\n");
        }
        text.push_str("endbfchar\n");
    }
    text.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    text
}

impl DocumentContext<'_> {
    /// Embeds `font` as a Type 0 font with a CIDFont, and returns the font to add to the resources of a
    /// page (`Resources::add_font`). The text is shown with `ContentWriter::show_cid_glyphs`, with
    /// the CIDs of `font.glyphs`.
    ///
    /// The streams are compressed if the document compresses its streams.
    pub fn embed_cid_font(&mut self, font: &CidFontProgram) -> io::Result<IndirectReference<Font>> {
        let name = Name::from(font.name.clone());
        let truetype = matches!(font.program, FontProgram::TrueType(_));
        let metrics = &font.metrics;
        let unit = FontUnit;

        let mut descriptor = FontDescriptor::new(name.clone());
        match &font.program {
            FontProgram::TrueType(bytes) => {
                let stream = self.encoded_stream(TrueTypeFontFileDict { length1: bytes.len() }, bytes)?;
                descriptor.font_file2 = Some(self.write_object(stream)?);
            }
            FontProgram::CidKeyedCff(bytes) => {
                let stream = self.encoded_stream(FontFile3Dict { subtype: FontFile3Subtype::CIDFontType0C }, bytes)?;
                descriptor.font_file3 = Some(self.write_object(stream)?);
            }
        }
        descriptor.font_family = metrics.family.as_ref().map(|family| ByteString::from(family.as_bytes()));
        descriptor.flags = metrics.flags;
        descriptor.font_b_box = metrics.bounding_box.map(unit);
        descriptor.ascent = unit(metrics.ascent);
        descriptor.descent = unit(metrics.descent);
        descriptor.cap_height = unit(metrics.cap_height);
        descriptor.x_height = unit(metrics.x_height);
        descriptor.stem_v = unit(metrics.stem_v);
        descriptor.italic_angle = metrics.italic_angle;
        if font.subset && self.pdfa() == Some(PdfAPart::Part1) {
            // the CIDs of the subset: the glyphs that are shown, and the glyph 0 that every font program has
            let bytes = cid_set(std::iter::once(0).chain(font.glyphs.keys().copied()));
            let stream = self.encoded_stream(CidSetDict {}, &bytes)?;
            descriptor.cid_set = Some(self.write_object(stream)?);
        }
        let descriptor = self.write_object(descriptor)?;

        let widths = self.write_object(widths(&font.glyphs))?;
        let cid_font = self.write_object(CIDFont {
            subtype: if truetype { CIDFontType::CIDFontType2 } else { CIDFontType::CIDFontType0 },
            base_font: name.clone(),
            cid_system_info: Default::default(),
            font_descriptor: descriptor,
            dw: None,
            w: Some(Object::Indirect(widths)),
            dw2: None,
            w2: None,
            cid_to_gid_map: truetype.then(|| Name::from("Identity")),
        })?;

        let cmap = to_unicode_cmap(&font.name, &font.glyphs);
        let to_unicode = self.encoded_stream(ToUnicodeCMapDict {}, cmap.as_bytes())?;
        let to_unicode = self.write_object(to_unicode)?;

        self.write_object(Font::Composite(CompositeFont {
            subtype: FontType::Type0,
            // a CFF font names the CMap too (ISO 32000-1, 9.6.2.2)
            base_font: if truetype { name } else { Name::from(format!("{}-Identity-H", font.name)) },
            encoding: Name::from("Identity-H"),
            descendant_fonts: [cid_font],
            to_unicode: Some(to_unicode),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyphs(advances: &[(u16, f64)]) -> BTreeMap<u16, EmbeddedGlyph> {
        advances.iter().map(|(cid, advance)| (*cid, EmbeddedGlyph { advance: *advance, text: "x".to_owned() })).collect()
    }

    /// The `W` array says the advance of every CID that it was made for, and of no other.
    #[test]
    fn widths_say_every_advance() {
        let cases: Vec<Vec<(u16, f64)>> = vec![
            vec![],
            vec![(0, 500.0)],
            vec![(3, 400.0), (4, 400.0), (5, 400.0), (6, 400.0)],
            vec![(1, 100.0), (2, 200.0), (3, 300.0), (4, 300.0), (5, 300.0), (6, 300.0), (7, 250.0), (9, 250.0)],
            // two equal in a row are listed; a gap ends a list
            vec![(1, 100.0), (2, 100.0), (3, 200.0), (10, 200.0), (11, 200.0), (12, 300.0)],
            vec![(65535, 1.0), (0, 2.0)],
        ];
        for case in cases {
            let glyphs = glyphs(&case);
            let expanded = expand_widths(&widths(&glyphs));
            let expected: BTreeMap<u32, f64> = glyphs.iter().map(|(cid, glyph)| (u32::from(*cid), glyph.advance)).collect();
            assert_eq!(expanded, expected, "{case:?}");
        }
    }

    #[test]
    fn runs_of_three_are_ranges() {
        let widths = widths(&glyphs(&[(1, 5.0), (2, 5.0), (3, 5.0), (4, 6.0)]));
        assert_eq!(widths.0[0], MetricsEntry::Range { from: 1, to: 3, advance: FontUnit(5.0) });
        assert_eq!(widths.0[1], MetricsEntry::Consecutive { start: 4, advances: vec![FontUnit(6.0)] });
    }

    #[test]
    fn the_to_unicode_map_has_sections_of_100() {
        let many: Vec<(u16, f64)> = (1..=250).map(|cid| (cid, 500.0)).collect();
        let text = to_unicode_cmap("ABCDEF+X", &glyphs(&many));
        assert_eq!(text.matches("beginbfchar").count(), 3);
        assert!(text.contains("100 beginbfchar") && text.contains("50 beginbfchar"));
        assert!(text.contains("<0001>\t<0078>"));
    }

    #[test]
    fn text_outside_the_basic_plane_is_a_surrogate_pair() {
        let mut map = glyphs(&[(1, 500.0)]);
        map.get_mut(&1).unwrap().text = "\u{1F600}".to_owned();
        assert!(to_unicode_cmap("X", &map).contains("<0001>\t<D83DDE00>"));
    }
}
