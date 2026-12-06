//! A font for the tests, made here: a TrueType font whose glyphs are boxes of different widths
//! (the shapes do not matter for the checks, the metrics and the structure of the file do), and
//! the objects that embed it as a CIDFont with `Identity-H`, as a program that has a font file would.

use std::io;

use lemon_pdf::font::descriptor::{FontDescriptor, TrueTypeFontFileDict};
use lemon_pdf::font::type0::{CIDFont, CIDFontType, CompositeFont, MetricsEntry, Widths};
use lemon_pdf::font::{Font, FontType, FontUnit, ToUnicodeCMapDict};
use lemon_pdf::object::{IndirectReference, Name};
use lemon_pdf::stream::Stream;
use lemon_pdf::DocumentContext;

/// The characters that the font has glyphs for, after `.notdef`: the glyph of the n-th character is n + 1.
pub const ALPHABET: &str = " 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz\u{e9}\u{20ac}\u{65e5}";

const UNITS_PER_EM: u16 = 1000;
const ASCENT: i16 = 800;
const DESCENT: i16 = -200;
const HEIGHT: i16 = 700;

pub fn glyph_count() -> u16 {
    ALPHABET.chars().count() as u16 + 1
}

/// The glyph of a character of `ALPHABET`.
pub fn glyph(character: char) -> Option<u16> {
    ALPHABET.chars().position(|candidate| candidate == character).map(|index| index as u16 + 1)
}

/// The advance of a glyph, in units of the em (1000 to the em).
pub fn advance(glyph: u16) -> u16 {
    300 + (glyph * 37) % 400
}

fn u16s(out: &mut Vec<u8>, values: &[u16]) {
    for value in values {
        out.extend_from_slice(&value.to_be_bytes());
    }
}

fn i16s(out: &mut Vec<u8>, values: &[i16]) {
    for value in values {
        out.extend_from_slice(&value.to_be_bytes());
    }
}

fn u32s(out: &mut Vec<u8>, values: &[u32]) {
    for value in values {
        out.extend_from_slice(&value.to_be_bytes());
    }
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

fn glyph_outline(glyph: u16) -> Vec<u8> {
    let advance = advance(glyph) as i16;
    // a box inside the advance (the space has none)
    if glyph == 1 {
        return vec![];
    }
    let (x0, x1, y0, y1) = (50, advance - 50, 0, HEIGHT);
    let mut out = vec![];
    i16s(&mut out, &[1, x0, y0, x1, y1]); // one contour, the bounding box
    u16s(&mut out, &[3]); // the last point of the contour
    u16s(&mut out, &[0]); // no instructions
    out.extend_from_slice(&[1, 1, 1, 1]); // on-curve points, 16 bit deltas
    i16s(&mut out, &[x0, x1 - x0, 0, x0 - x1]);
    i16s(&mut out, &[y0, 0, y1 - y0, 0]);
    while out.len() % 4 != 0 {
        out.push(0);
    }
    out
}

/// The font file.
pub fn font_file() -> Vec<u8> {
    let count = glyph_count();
    let max_advance = (1..count).map(advance).max().unwrap();

    let mut glyf = vec![];
    let mut loca = vec![];
    for glyph in 0..count {
        u32s(&mut loca, &[glyf.len() as u32]);
        glyf.extend(glyph_outline(if glyph == 0 { 2 } else { glyph }));
    }
    u32s(&mut loca, &[glyf.len() as u32]);

    let mut head = vec![];
    u32s(&mut head, &[0x0001_0000, 0x0001_0000, 0, 0x5F0F_3CF5]);
    u16s(&mut head, &[0x0003, UNITS_PER_EM]);
    head.extend_from_slice(&[0; 16]); // created, modified
    i16s(&mut head, &[50, 0, max_advance as i16 - 50, HEIGHT]);
    u16s(&mut head, &[0, 8, 2]);
    i16s(&mut head, &[1, 0]); // long offsets in `loca`, the glyph data format

    let mut hhea = vec![];
    u32s(&mut hhea, &[0x0001_0000]);
    i16s(&mut hhea, &[ASCENT, DESCENT, 0]);
    u16s(&mut hhea, &[max_advance]);
    i16s(&mut hhea, &[50, 50, max_advance as i16 - 50, 1, 0, 0, 0, 0, 0, 0, 0]);
    u16s(&mut hhea, &[count]);

    let mut maxp = vec![];
    u32s(&mut maxp, &[0x0001_0000]);
    u16s(&mut maxp, &[count, 4, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);

    let mut hmtx = vec![];
    for glyph in 0..count {
        let advance = if glyph == 0 { advance(2) } else { advance(glyph) };
        u16s(&mut hmtx, &[advance]);
        i16s(&mut hmtx, &[if glyph == 1 { 0 } else { 50 }]);
    }

    // format 4, a segment for every character and the last one that the format wants
    let mut characters: Vec<(u16, u16)> = ALPHABET.chars().map(|character| (character as u16, glyph(character).unwrap())).collect();
    characters.sort();
    let segments = characters.len() as u16 + 1;
    let mut format4 = vec![];
    let length = 16 + 8 * segments;
    u16s(&mut format4, &[4, length, 0, segments * 2, 0, 0, 0]);
    for (code, _) in &characters {
        u16s(&mut format4, &[*code]);
    }
    u16s(&mut format4, &[0xFFFF, 0]);
    for (code, _) in &characters {
        u16s(&mut format4, &[*code]);
    }
    u16s(&mut format4, &[0xFFFF, 0]);
    for (code, glyph) in &characters {
        u16s(&mut format4, &[glyph.wrapping_sub(*code)]);
    }
    u16s(&mut format4, &[1, 0]);
    for _ in 0..segments {
        u16s(&mut format4, &[0]);
    }
    let mut cmap = vec![];
    u16s(&mut cmap, &[0, 1, 3, 1]);
    u32s(&mut cmap, &[12]);
    cmap.extend(format4);

    let names = [(1u16, "TestSans"), (2, "Regular"), (4, "TestSans"), (6, "TestSans")];
    let mut name = vec![];
    u16s(&mut name, &[0, names.len() as u16, 6 + 12 * names.len() as u16]);
    let mut strings = vec![];
    for (id, text) in names {
        let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        u16s(&mut name, &[3, 1, 0x409, id, utf16.len() as u16, strings.len() as u16]);
        strings.extend(utf16);
    }
    name.extend(strings);

    let mut post = vec![];
    u32s(&mut post, &[0x0003_0000, 0]);
    i16s(&mut post, &[-100, 50]);
    u32s(&mut post, &[0, 0, 0, 0, 0]);

    let mut os2 = vec![];
    u16s(&mut os2, &[0, 500, 400, 5, 0]);
    i16s(&mut os2, &[0; 10]);
    u16s(&mut os2, &[0]);
    os2.extend_from_slice(&[0; 10]);
    u32s(&mut os2, &[0, 0, 0, 0]);
    os2.extend_from_slice(b"NONE");
    u16s(&mut os2, &[0x40, 0x20, 0xFFFF]);
    i16s(&mut os2, &[ASCENT, DESCENT, 0, ASCENT, -DESCENT]);

    let mut tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"OS/2", os2),
        (b"cmap", cmap),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
        (b"name", name),
        (b"post", post),
    ];
    tables.sort_by_key(|(tag, _)| **tag);
    let mut file = vec![];
    let tables_count = tables.len() as u16;
    let mut search = 1u16;
    let mut log = 0u16;
    while search * 2 <= tables_count {
        search *= 2;
        log += 1;
    }
    u32s(&mut file, &[0x0001_0000]);
    u16s(&mut file, &[tables_count, search * 16, log, tables_count * 16 - search * 16]);
    let mut offset = 12 + 16 * tables.len();
    let mut body = vec![];
    for (tag, data) in &tables {
        file.extend_from_slice(*tag);
        u32s(&mut file, &[checksum(data), offset as u32, data.len() as u32]);
        body.extend_from_slice(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        offset = 12 + 16 * tables.len() + body.len();
    }
    file.extend(body);
    // the checksum of the whole file goes in `head`
    let adjustment = 0xB1B0_AFBAu32.wrapping_sub(checksum(&file));
    let head_offset = tables.iter().scan(12 + 16 * tables.len(), |at, (tag, data)| {
        let here = *at;
        *at += (data.len() + 3) & !3;
        Some((**tag, here))
    }).find(|(tag, _)| tag == b"head").unwrap().1;
    file[head_offset + 8..head_offset + 12].copy_from_slice(&adjustment.to_be_bytes());
    file
}

/// Embeds the font in the document as a Type 0 font and returns it.
pub fn embed(context: &mut DocumentContext<'_>) -> io::Result<IndirectReference<Font>> {
    let program = font_file();
    let length = program.len();
    let font_file = context.write_object(Stream::new(TrueTypeFontFileDict { length1: length }, program))?;
    let unit = |value: i16| FontUnit(f64::from(value));
    let name = Name::from("TestSans");
    let mut descriptor = FontDescriptor::new(name.clone());
    descriptor.font_b_box = [unit(50), unit(0), unit(750), unit(HEIGHT)];
    descriptor.ascent = unit(ASCENT);
    descriptor.descent = unit(DESCENT);
    descriptor.cap_height = unit(HEIGHT);
    descriptor.stem_v = unit(80);
    descriptor.font_file2 = Some(font_file);
    let descriptor = context.write_object(descriptor)?;

    let advances: Vec<FontUnit> = (0..glyph_count()).map(|glyph| FontUnit(f64::from(if glyph == 0 { advance(2) } else { advance(glyph) }))).collect();
    let widths = context.write_object(Widths(vec![MetricsEntry::Consecutive { start: 0, advances }]))?;
    let cid_font = context.write_object(CIDFont {
        subtype: CIDFontType::CIDFontType2,
        base_font: name.clone(),
        cid_system_info: Default::default(),
        font_descriptor: descriptor,
        dw: None,
        w: Some(lemon_pdf::object::Object::Indirect(widths)),
        dw2: None,
        w2: None,
        cid_to_gid_map: Some(Name::from("Identity")),
    })?;

    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    cmap.push_str(&format!("{} beginbfchar\n", ALPHABET.chars().count()));
    for character in ALPHABET.chars() {
        cmap.push_str(&format!("<{:04X}> <{:04X}>\n", glyph(character).unwrap(), character as u32));
    }
    cmap.push_str("endbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    let to_unicode = context.write_object(Stream::new(ToUnicodeCMapDict {}, cmap.into_bytes()))?;

    context.write_object(Font::Composite(CompositeFont {
        subtype: FontType::Type0,
        base_font: name,
        encoding: Name::from("Identity-H"),
        descendant_fonts: [cid_font],
        to_unicode: Some(to_unicode),
    }))
}
