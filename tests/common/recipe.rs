//! Random documents. A `Recipe` says what is in a document in plain values (so that proptest can
//! generate and shrink it); `apply` writes it to a `DocumentContext`, whatever profile that has.

use std::io;

use lemon_pdf::annotation::{Annotation, Destination, GoToAction, LinkAction, LinkAnnotation, UriAction};
use lemon_pdf::content::{ColorOperand, Matrix};
use lemon_pdf::color_space::LabColorSpace;
use lemon_pdf::conformance::Feature;
use lemon_pdf::graphics_state::{ExtGState, FillRule};
use lemon_pdf::image::{BitDepth, ColorSpace, Image};
use lemon_pdf::font::Font;
use lemon_pdf::object::{IndirectReference, Name, TextString};
use lemon_pdf::structure_tree::{NumberTree, ObjectReference, ParentTreeEntry, StructElem, StructKid, StructParent, StructTreeRoot, StructType};
use lemon_pdf::outline::OutlineItem;
use lemon_pdf::output_intent::{OutputIntentDesc, OutputIntentSubtype};
use lemon_pdf::page_labels::{PageLabel, PageLabelStyle};
use lemon_pdf::pagetree::Page;
use lemon_pdf::viewer_preferences::{Duplex, PrintScaling, ViewerPreferences};
use lemon_pdf::article::{Article, ArticleVersion};
use lemon_pdf::metadata::{Author, Date, DocumentMetadata, Identifier, LocalizedText, XmpSchema, XmpStruct, XmpValue};
use lemon_pdf::{DocumentContext, Pt};
use proptest::prelude::*;

#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    Gray(u8),
    Rgb(u8, u8, u8),
    /// RGB in the ICC space of the sRGB profile (version 2).
    IccRgb(u8, u8, u8),
    /// CIELAB, the lightness in percent and a* and b*.
    Lab(u8, i8, i8),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub paint: Paint,
    pub width: u8,
    pub dashes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// A path of a rectangle or of curves (`curves`), filled and/or stroked, and perhaps a clip.
    Shape { points: [i16; 8], curves: bool, fill: Option<Paint>, stroke: Option<Stroke>, even_odd: bool, clip: bool },
    /// A rectangle with an opacity: transparency.
    Translucent { alpha: u8, rect: [i16; 4], paint: Paint },
    /// A raster image; the profile is the sRGB (version 2) or the Display P3 (version 4) one.
    Image { width: u8, height: u8, gray: bool, sixteen: bool, profile: Option<bool>, seed: u8 },
    /// Text in the embedded font (`common::font`), as a paragraph, a heading or a span.
    Text { characters: Vec<u8>, size: u8, x: i16, y: i16, kind: u8 },
    /// A link to a URI or (with `Err`) to the page with the index modulo the number of pages.
    Link { rect: [i16; 4], target: Result<String, usize> },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meta {
    pub title: Option<String>,
    pub language: Option<String>,
    pub authors: Vec<String>,
    pub description: Option<String>,
    pub keywords: Vec<String>,
    pub creator_tool: Option<String>,
    pub producer: Option<String>,
    pub date: Option<Date>,
    /// The texts of the properties that few documents have; `None` is that this one has none.
    pub rare: Option<(Vec<String>, Vec<Date>)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Viewer {
    pub fit_window: Option<bool>,
    pub hide_toolbar: Option<bool>,
    pub print_scaling_none: Option<bool>,
    pub duplex: Option<u8>,
    pub num_copies: Option<u8>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recipe {
    pub pages: Vec<Vec<Op>>,
    pub meta: Meta,
    pub outline: Vec<String>,
    pub labels: Vec<(u8, u8, String, u8)>,
    pub viewer: Option<Viewer>,
    pub display_title: bool,
    /// Tagged, with a structure tree (the levels A need it anyway).
    pub tagged: bool,
    /// The files that are associated with the document (`/AF`) and perhaps registered in the
    /// embedded files name tree.
    pub attachments: Vec<Attachment>,
}

/// A file that is associated with the document (and maybe registered as an attachment).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Attachment {
    /// The name, ASCII (so that the fallback name is the name itself).
    pub name: String,
    /// The index of the relationship in the list of `AfRelationship`.
    pub relationship: u8,
    /// Whether the file is also in the `/Names /EmbeddedFiles` tree of the document.
    pub register: bool,
}

fn attachment() -> impl Strategy<Value = Attachment> {
    ("[a-z]{1,6}\\.[a-z]{1,4}".prop_map(String::from), 0u8..8, any::<bool>())
        .prop_map(|(name, relationship, register)| Attachment { name, relationship, register })
}

// ---- strategies ----

fn paint() -> impl Strategy<Value = Paint> {
    prop_oneof![
        any::<u8>().prop_map(Paint::Gray),
        (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(r, g, b)| Paint::Rgb(r, g, b)),
        (any::<u8>(), any::<u8>(), any::<u8>()).prop_map(|(r, g, b)| Paint::IccRgb(r, g, b)),
        (0u8..=100, -128i8..=127, -128i8..=127).prop_map(|(l, a, b)| Paint::Lab(l, a, b)),
    ]
}

fn coordinate() -> impl Strategy<Value = i16> {
    // mostly on the page, sometimes far outside
    prop_oneof![9 => -20i16..650, 1 => any::<i16>()]
}

fn text() -> impl Strategy<Value = String> {
    // any characters: what the writer has to escape or refuse is what is of interest
    prop_oneof![3 => "[a-zA-Z0-9 ]{0,12}", 2 => ".{0,12}", 1 => "[<>&'\"\\\\()%/\u{0}-\u{1f}\u{7f}-\u{9f}\u{fffe}\u{ffff}é€😀]{0,6}"]
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (
            prop::array::uniform8(coordinate()),
            any::<bool>(),
            prop::option::of(paint()),
            prop::option::of((paint(), 0u8..40, prop::collection::vec(1u8..20, 0..4)).prop_map(|(paint, width, dashes)| Stroke { paint, width, dashes })),
            any::<bool>(),
            any::<bool>(),
        )
            .prop_map(|(points, curves, fill, stroke, even_odd, clip)| Op::Shape { points, curves, fill, stroke, even_odd, clip }),
        1 => (any::<u8>(), prop::array::uniform4(coordinate()), paint()).prop_map(|(alpha, rect, paint)| Op::Translucent { alpha, rect, paint }),
        1 => (1u8..=6, 1u8..=6, any::<bool>(), any::<bool>(), prop::option::of(any::<bool>()), any::<u8>())
            .prop_map(|(width, height, gray, sixteen, profile, seed)| Op::Image { width, height, gray, sixteen, profile, seed }),
        3 => (prop::collection::vec(0u8..(super::font::ALPHABET.chars().count() as u8), 1..10), 4u8..48, coordinate(), coordinate(), 0u8..3)
            .prop_map(|(characters, size, x, y, kind)| Op::Text { characters, size, x, y, kind }),
        1 => (prop::array::uniform4(coordinate()), prop_oneof!["[a-z]{1,8}".prop_map(|host| Ok(format!("https://{host}.example/"))), (0usize..4).prop_map(Err)])
            .prop_map(|(rect, target)| Op::Link { rect, target }),
    ]
}

fn meta() -> impl Strategy<Value = Meta> {
    (
        prop::option::of(text()),
        prop::option::of(prop::sample::select(vec!["en".to_owned(), "de-DE".to_owned(), "zh-Hant-TW".to_owned()])),
        prop::collection::vec(text(), 0..3),
        prop::option::of(text()),
        prop::collection::vec(text(), 0..3),
        prop::option::of(text()),
        prop::option::of(text()),
        prop::option::of(date()),
        prop::option::of((prop::collection::vec(text(), 1..3), prop::collection::vec(date(), 1..3))),
    )
        .prop_map(|(title, language, authors, description, keywords, creator_tool, producer, date, rare)| Meta {
            title, language, authors, description, keywords, creator_tool, producer, date, rare,
        })
}

/// A date of any precision.
fn date() -> impl Strategy<Value = Date> {
    let zone = prop::sample::select(vec!["", "Z", "+05:30", "-08:00"]);
    (1970u16..2100, 1u8..=12, 1u8..=28, 0u8..24, 0u8..60, 0u8..60, zone, 0usize..6).prop_map(
        |(year, month, day, hour, minute, second, zone, precision)| {
            let day = format!("{year:04}-{month:02}-{day:02}");
            let time = format!("{day}T{hour:02}:{minute:02}");
            let text = match precision {
                0 => day[..4].to_owned(),
                1 => day[..7].to_owned(),
                2 => day,
                3 => format!("{time}{zone}"),
                4 => format!("{time}:{second:02}{zone}"),
                _ => format!("{time}:{second:02}.25{zone}"),
            };
            text.parse().unwrap()
        },
    )
}

/// The metadata of the recipe, with every kind of property if it has the rare ones.
fn document_metadata(meta: &Meta, pdfa1: bool) -> DocumentMetadata {
    let mut metadata = DocumentMetadata {
        title: meta.title.clone().map(LocalizedText::new).unwrap_or_default(),
        languages: meta.language.iter().cloned().collect(),
        authors: meta.authors.iter().cloned().map(Author::new).collect(),
        description: meta.description.clone().map(LocalizedText::new).unwrap_or_default(),
        keywords: meta.keywords.clone(),
        creator_tool: meta.creator_tool.clone(),
        producer: meta.producer.clone(),
        creation_date: meta.date.clone(),
        modification_date: meta.date.clone(),
        ..Default::default()
    };
    let Some((texts, dates)) = &meta.rare else { return metadata };
    let text = &texts[0];
    let localized = LocalizedText::new(text.clone()).with("de", text.clone()).with("zh-Hant", "\u{66F8}");
    if meta.title.is_some() {
        metadata.title = metadata.title.with("fr", text.clone());
    }
    metadata.rights = localized.clone();
    metadata.contributors = texts.clone();
    metadata.publishers = texts.clone();
    metadata.primary_identifier = Some(text.clone());
    metadata.identifiers = vec![Identifier::new(text.clone()), Identifier::new("10.1234/x").with_scheme("DOI")];
    metadata.source = Some(text.clone());
    metadata.relations = texts.clone();
    metadata.types = texts.clone();
    metadata.dates = dates.clone();
    metadata.metadata_date = Some(dates[0].clone());
    if let Some(author) = metadata.authors.first_mut() {
        author.orcid = Some("0000-0002-1825-0097".to_owned());
    }
    let some = || Some(text.clone());
    metadata.article = Some(Article {
        doi: Some("10.1234/a<b>".to_owned()),
        url: None,
        subtitle: some(),
        publication_name: some(),
        publication_type: Some("journal".to_owned()),
        issn: Some("0031-899X".to_owned()),
        eissn: Some("2041-1723".to_owned()),
        isbn: some(),
        volume: some(),
        issue: some(),
        first_page: some(),
        last_page: some(),
        page_range: None,
        cover_date: Some(dates[0].clone()),
        cover_display_date: some(),
        version: Some(ArticleVersion::AcceptedManuscript),
        licenses: vec!["https://example.com/1".to_owned(), "https://example.com/2".to_owned()],
    });
    // a structure in a structure, with fields in two namespaces, and one that lacks a field
    let funder = XmpStruct::new("Funder", "https://example.com/ns/funder/", "funder", "A funder")
        .with("name", XmpValue::Localized(localized.clone()), "The name")
        .with("ids", XmpValue::Bag(vec![XmpValue::Uri("urn:f".to_owned())]), "The identifiers");
    let grant = |number: i64| XmpStruct::new("Grant", "https://example.com/ns/a&b/", "ex", "A grant").with("number", XmpValue::Integer(number), "The number");
    let grants = vec![XmpValue::Struct(grant(1)), XmpValue::Struct(grant(2).with("funder", XmpValue::Struct(funder.clone()), "Who pays"))];
    let mut basic = XmpSchema::new("http://ns.adobe.com/xap/1.0/", "xmp", "XMP Basic")
        .with("Nickname", XmpValue::Text(text.clone()), "")
        .with("BaseURL", XmpValue::Uri("https://example.com/".to_owned()), "");
    if !pdfa1 {
        basic = basic.with("Label", XmpValue::Text(text.clone()), "").with("Rating", XmpValue::Integer(3), "");
    }
    metadata.extensions = vec![
        XmpSchema::new("http://purl.org/dc/elements/1.1/", "dc", "Dublin Core").with("coverage", XmpValue::Text(text.clone()), ""),
        basic,
        XmpSchema::new("http://ns.adobe.com/xap/1.0/rights/", "xmpRights", "XMP Rights Management")
            .with("Certificate", XmpValue::Uri("https://example.com/c".to_owned()), "")
            .with("Marked", XmpValue::Boolean(true), "")
            .with("Owner", XmpValue::Bag(vec![XmpValue::Text(text.clone())]), "")
            .with("UsageTerms", XmpValue::Localized(localized.clone()), "")
            .with("WebStatement", XmpValue::Uri("https://example.com/r".to_owned()), ""),
        XmpSchema::new("http://ns.adobe.com/xap/1.0/mm/", "xmpMM", "XMP Media Management")
            .with("DocumentID", XmpValue::Uri("uuid:1".to_owned()), "The document"),
        XmpSchema::new("https://example.com/ns/a&b/", "ex", text.clone())
            .with("grants", XmpValue::Seq(grants), "Some grants")
            .with("funder", XmpValue::Struct(funder), "A funder")
            .with("text", XmpValue::Text(text.clone()), text.clone())
            .with("uri", XmpValue::Uri("urn:x".to_owned()), "A URI")
            .with("integer", XmpValue::Integer(-7), "A number")
            .with("boolean", XmpValue::Boolean(false), "A truth value")
            .with("date", XmpValue::Date(dates[0].clone()), "A date")
            .with("localized", XmpValue::Localized(localized), "A text")
            .with("bag", XmpValue::Bag(texts.iter().cloned().map(XmpValue::Text).collect()), "Some texts")
            .with("seq", XmpValue::Seq(dates.iter().cloned().map(XmpValue::Date).collect()), "Some dates")
            .with("numbers", XmpValue::Seq(vec![XmpValue::Integer(1), XmpValue::Integer(2)]), "Some numbers"),
    ];
    metadata
}

fn viewer() -> impl Strategy<Value = Viewer> {
    (prop::option::of(any::<bool>()), prop::option::of(any::<bool>()), prop::option::of(any::<bool>()), prop::option::of(0u8..3), prop::option::of(1u8..9))
        .prop_map(|(fit_window, hide_toolbar, print_scaling_none, duplex, num_copies)| Viewer { fit_window, hide_toolbar, print_scaling_none, duplex, num_copies })
}

pub fn recipe() -> impl Strategy<Value = Recipe> {
    (
        prop::collection::vec(prop::collection::vec(op(), 0..6), 1..4),
        meta(),
        prop::collection::vec(text(), 0..4),
        prop::collection::vec((0u8..4, 0u8..5, text(), 0u8..20), 0..3),
        prop::option::of(viewer()),
        any::<bool>(),
        any::<bool>(),
        prop::collection::vec(attachment(), 0..3),
    )
        .prop_map(|(pages, meta, outline, labels, viewer, display_title, tagged, attachments)| Recipe {
            pages,
            meta,
            outline,
            labels,
            viewer,
            display_title,
            tagged,
            attachments,
        })
}

// ---- writing ----

fn unit(value: u8) -> f64 {
    f64::from(value) / 255.0
}

/// What `apply` does with something that the profile of the document does not allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disallowed {
    /// Leave it out, to have a document that is valid.
    Skip,
    /// Write it anyway: the writer has to refuse, with an error that says which feature.
    Try,
}

/// What a piece of content is in the structure tree.
enum Mark {
    /// Not part of the content of the document.
    Artifact,
    Structure(StructType, Option<&'static str>),
}

struct Writer<'a> {
    disallowed: Disallowed,
    pdfa: bool,
    /// Whether the document claims a standard of PDF 2.0 that wants the structure of the PDF 2.0
    /// namespace: PDF/UA-2 or WTPDF (the Document element in that namespace, and no element in a
    /// place where ISO/TS 32005 does not allow it).
    structure2: bool,
    /// Whether the document claims PDF/UA or WTPDF.
    accessible: bool,
    /// Whether the document has a structure tree: every piece of content is marked.
    tagged: bool,
    font: Option<IndirectReference<Font>>,
    /// The structure of the page that is written: what each marked-content identifier is.
    marks: Vec<(StructType, Option<&'static str>)>,
    /// The elements of the finished pages, and the parent tree: the marks of each page by their
    /// identifier, and the elements of links by the key of their annotation.
    elements: Vec<IndirectReference<StructElem>>,
    parent_tree: NumberTree<ParentTreeEntry>,
    document_element: Option<IndirectReference<StructElem>>,
    next_key: i64,
    /// The features that were tried although the profile does not allow them.
    refused: &'a mut Vec<Feature>,
}

impl Writer<'_> {
    /// Whether to write what needs `feature`.
    fn wanted(&mut self, context: &DocumentContext<'_>, feature: Feature) -> bool {
        if context.allows(feature) {
            return true;
        }
        match self.disallowed {
            Disallowed::Skip => false,
            Disallowed::Try => {
                self.refused.push(feature);
                true
            }
        }
    }
}

/// Writes the document. With `Disallowed::Try` the first thing that the writer refuses is the
/// error that is returned, and `refused` has the features that had to be refused for it.
pub fn apply(context: &mut DocumentContext<'_>, recipe: &Recipe, tagged: bool, disallowed: Disallowed, refused: &mut Vec<Feature>) -> io::Result<()> {
    let mut writer = Writer {
        disallowed,
        pdfa: context.pdfa().is_some(),
        structure2: context.wtpdf().is_some() || context.pdfua() == Some(lemon_pdf::conformance::PdfUa::Part2),
        accessible: context.pdfua().is_some() || context.wtpdf().is_some(),
        tagged,
        font: None,
        marks: vec![],
        elements: vec![],
        parent_tree: NumberTree::default(),
        document_element: None,
        next_key: recipe.pages.len() as i64,
        refused,
    };
    let root = tagged.then(|| context.create_reference::<StructTreeRoot>());
    if tagged {
        writer.document_element = Some(context.create_reference());
    }
    if writer.pdfa {
        context.add_output_intent(OutputIntentDesc {
            subtype: OutputIntentSubtype::PdfA,
            output_condition_identifier: "sRGB IEC61966-2.1".to_owned(),
            info: Some("sRGB IEC61966-2.1".to_owned()),
            profile: lemon_pdf::icc::srgb_profile(),
            components: 3,
        })?;
    }
    let references: Vec<IndirectReference<Page>> = recipe.pages.iter().map(|_| context.create_reference()).collect();
    for (index, ops) in recipe.pages.iter().enumerate() {
        let mut page = Page::new();
        let mut annotations = vec![];
        writer.marks.clear();
        if tagged {
            page.struct_parents = Some(index as i64);
            // the annotations are in the order of the structure (PDF/UA wants it)
            page.tabs = Some(Name::from("S"));
        }
        page.add_content(context, |page_context| {
            for op in ops {
                writer.op(page_context, op, &references, &mut annotations)?;
            }
            Ok(())
        })?;
        let mut links = vec![];
        for mut annotation in annotations {
            if tagged {
                let Annotation::Link(link) = &mut annotation;
                link.struct_parent = Some(writer.next_key);
                writer.next_key += 1;
            }
            let key = match &annotation {
                Annotation::Link(link) => link.struct_parent,
            };
            let reference = page.add_annotation(context, annotation)?;
            links.push((key, reference));
        }
        if tagged {
            writer.structure_of_page(context, references[index], index as i64, links)?;
        }
        context.add_reserved_page(references[index], page)?;
    }
    writer.document(context, recipe, &references, root)
}

impl Writer<'_> {
    fn paint(&mut self, page: &mut lemon_pdf::content::PageContext<'_, '_>, paint: &Paint, stroke: bool) -> io::Result<()> {
        // PDF/A has the colours of its output intent (RGB): a device gray needs more than that
        let paint = match paint {
            Paint::Gray(gray) if self.pdfa => &Paint::Rgb(*gray, *gray, *gray),
            paint => paint,
        };
        let set = |page: &mut lemon_pdf::content::PageContext<'_, '_>, operand: ColorOperand<'_>| {
            if stroke { page.content.set_stroke_color(operand) } else { page.content.set_fill_color(operand) }
        };
        match paint {
            Paint::Gray(gray) => set(page, ColorOperand::Gray(unit(*gray))),
            Paint::Rgb(r, g, b) => set(page, ColorOperand::Rgb(unit(*r), unit(*g), unit(*b))),
            Paint::IccRgb(r, g, b) => {
                let space = page.pdf_context.icc_color_space("srgb", lemon_pdf::icc::srgb_profile, 3)?;
                let key = page.resources.add_color_space(space);
                set(page, ColorOperand::Space(&key, &[unit(*r), unit(*g), unit(*b)]))
            }
            Paint::Lab(l, a, b) => {
                let key = page.resources.add_color_space(LabColorSpace::d50());
                set(page, ColorOperand::Space(&key, &[f64::from(*l), f64::from(*a), f64::from(*b)]))
            }
        }
    }

    /// Writes the content of `op`, marked as the structure tree wants it if the document is tagged.
    fn op(
        &mut self,
        page: &mut lemon_pdf::content::PageContext<'_, '_>,
        op: &Op,
        references: &[IndirectReference<Page>],
        annotations: &mut Vec<Annotation>,
    ) -> io::Result<()> {
        let mark = match op {
            Op::Shape { .. } | Op::Translucent { .. } => Mark::Artifact,
            Op::Image { .. } => Mark::Structure(StructType::Figure, Some("An image")),
            Op::Text { kind, .. } => {
                let kind = match usize::from(*kind) % 3 {
                    0 => StructType::P,
                    1 => StructType::H1,
                    // a Span may not be a child of the Document element (ISO/TS 32005)
                    _ if self.structure2 => StructType::P,
                    _ => StructType::Span,
                };
                Mark::Structure(kind, None)
            }
            Op::Link { .. } => return self.op_content(page, op, references, annotations),
        };
        if !self.tagged {
            return self.op_content(page, op, references, annotations);
        }
        match mark {
            Mark::Artifact => page.content.begin_artifact(None)?,
            Mark::Structure(kind, alt) => {
                let tag = match kind {
                    StructType::P => "P",
                    StructType::H1 => "H1",
                    StructType::Span => "Span",
                    _ => "Figure",
                };
                page.content.begin_structure_content(&Name::from(tag), self.marks.len() as i64)?;
                self.marks.push((kind, alt));
            }
        }
        self.op_content(page, op, references, annotations)?;
        page.content.end_marked_content()
    }

    /// The elements of a page that is finished, for the structure tree.
    fn structure_of_page(
        &mut self,
        context: &mut DocumentContext<'_>,
        page: IndirectReference<Page>,
        key: i64,
        links: Vec<(Option<i64>, IndirectReference<Annotation>)>,
    ) -> io::Result<()> {
        let document = self.document_element.expect("a tagged document has an element");
        let mut by_identifier = vec![];
        for (index, (kind, alt)) in std::mem::take(&mut self.marks).into_iter().enumerate() {
            let element = context.write_object(StructElem {
                pg: Some(page),
                k: vec![StructKid::Mcid(index as i64)],
                alt: alt.map(|alt| TextString(alt.to_owned())),
                ..StructElem::new(kind, StructParent::Elem(document))
            })?;
            self.elements.push(element);
            by_identifier.push(Some(element));
        }
        self.parent_tree.nums.insert(key, ParentTreeEntry::Page(by_identifier));
        for (link_key, annotation) in links {
            let element = context.write_object(StructElem {
                pg: Some(page),
                k: vec![StructKid::Object(ObjectReference { pg: Some(page), obj: annotation })],
                alt: Some(TextString("A link".to_owned())),
                ..StructElem::new(StructType::Link, StructParent::Elem(document))
            })?;
            self.elements.push(element);
            self.parent_tree.nums.insert(link_key.expect("a link of a tagged document has a key"), ParentTreeEntry::Object(element));
        }
        Ok(())
    }

    fn op_content(
        &mut self,
        page: &mut lemon_pdf::content::PageContext<'_, '_>,
        op: &Op,
        references: &[IndirectReference<Page>],
        annotations: &mut Vec<Annotation>,
    ) -> io::Result<()> {
        let pt = |value: i16| Pt(f64::from(value));
        match op {
            Op::Shape { points, curves, fill, stroke, even_odd, clip } => {
                page.content.save_graphics_state()?;
                if let Some(fill) = fill {
                    self.paint(page, fill, false)?;
                }
                if let Some(stroke) = stroke {
                    self.paint(page, &stroke.paint, true)?;
                    page.content.set_line_width(Pt(f64::from(stroke.width) / 4.0))?;
                    let dashes: Vec<Pt> = stroke.dashes.iter().map(|dash| Pt(f64::from(*dash))).collect();
                    page.content.set_dash_pattern(&dashes, Pt(0.0))?;
                }
                let [x0, y0, x1, y1, x2, y2, x3, y3] = points.map(pt);
                if *curves {
                    page.content.move_to(x0, y0)?;
                    page.content.curve_to(x1, y1, x2, y2, x3, y3)?;
                    page.content.line_to(x0, y3)?;
                } else {
                    page.content.rect(x0, y0, x1, y1)?;
                }
                let rule = if *even_odd { FillRule::EvenOdd } else { FillRule::NonZero };
                if *clip {
                    page.content.clip(rule)?;
                }
                match (fill.is_some(), stroke.is_some()) {
                    (true, true) => page.content.fill_and_stroke_path(rule)?,
                    (true, false) => page.content.fill_path_with_rule(rule)?,
                    (false, true) => page.content.stroke_path()?,
                    (false, false) => page.content.end_path()?,
                }
                page.content.restore_graphics_state()
            }
            Op::Translucent { alpha, rect: [x, y, w, h], paint } => {
                // an opacity of 1 is not transparency (PDF/A-1 allows it)
                if *alpha != 255 && !self.wanted(page.pdf_context, Feature::Transparency) {
                    return Ok(());
                }
                page.content.save_graphics_state()?;
                page.apply_ext_gstate(ExtGState::new().with_fill_alpha(unit(*alpha)))?;
                self.paint(page, paint, false)?;
                page.content.rect(pt(*x), pt(*y), pt(*w), pt(*h))?;
                page.content.fill_path()?;
                page.content.restore_graphics_state()
            }
            Op::Image { width, height, gray, sixteen, profile, seed } => {
                let (width, height) = (u32::from(*width), u32::from(*height));
                // PDF/A has no device gray (see `paint`)
                let gray = *gray && !self.pdfa;
                if *sixteen && !self.wanted(page.pdf_context, Feature::SixteenBitImages) {
                    return Ok(());
                }
                let depth = if *sixteen { BitDepth::Sixteen } else { BitDepth::Eight };
                let (space, components) = if gray { (ColorSpace::DeviceGray, 1) } else { (ColorSpace::DeviceRGB, 3) };
                let bytes = (width * height * components) as usize * if *sixteen { 2 } else { 1 };
                let samples: Vec<u8> = (0..bytes).map(|index| seed.wrapping_mul(31).wrapping_add(index as u8)).collect();
                let mut image = Image::new(width, height, space, depth, samples).expect("the samples fit");
                if let (Some(version4), false) = (profile, gray) {
                    if !*version4 || self.wanted(page.pdf_context, Feature::IccProfileV4) {
                        let space = if *version4 {
                            page.pdf_context.icc_color_space("p3", lemon_pdf::icc::display_p3_profile, 3)?
                        } else {
                            page.pdf_context.icc_color_space("srgb", lemon_pdf::icc::srgb_profile, 3)?
                        };
                        image = image.with_icc_profile(space);
                    }
                }
                let reference = page.pdf_context.write_image(image)?;
                let key = page.resources.add_xobject(reference);
                page.content.save_graphics_state()?;
                page.content.concatenate_matrix(Matrix::new(100.0, 0.0, 0.0, 100.0, 20.0, 20.0))?;
                page.content.paint_xobject(&key)?;
                page.content.restore_graphics_state()
            }
            Op::Text { characters, size, x, y, kind: _ } => {
                let alphabet: Vec<char> = super::font::ALPHABET.chars().collect();
                let glyphs: Vec<u16> = characters.iter().map(|index| super::font::glyph(alphabet[usize::from(*index) % alphabet.len()]).unwrap()).collect();
                let font = match self.font {
                    Some(font) => font,
                    None => {
                        let font = super::font::embed(page.pdf_context)?;
                        self.font = Some(font);
                        font
                    }
                };
                let key = page.resources.add_font(font);
                page.content.begin_text()?;
                page.content.set_font(&key, Pt(f64::from(*size)))?;
                page.content.move_text_position(pt(*x), pt(*y))?;
                page.content.show_cid_glyphs(glyphs)?;
                page.content.end_text()
            }
            Op::Link { rect: [x0, y0, x1, y1], target } => {
                let rect = [pt(*x0.min(x1)), pt(*y0.min(y1)), pt(*x0.max(x1)), pt(*y0.max(y1))];
                let action = match target {
                    Ok(uri) => LinkAction::Uri(UriAction { uri: uri.as_str().into() }),
                    Err(index) => LinkAction::GoTo(GoToAction { destination: Destination { page: references[index % references.len()], point: (Pt(0.0), Pt(0.0)) } }),
                };
                let mut link = LinkAnnotation::new(rect, action);
                link.contents = Some(TextString("A link".to_owned()));
                annotations.push(Annotation::Link(link));
                Ok(())
            }
        }
    }

    fn document(&mut self, context: &mut DocumentContext<'_>, recipe: &Recipe, references: &[IndirectReference<Page>], root: Option<IndirectReference<StructTreeRoot>>) -> io::Result<()> {
        if let (Some(root), Some(document)) = (root, self.document_element) {
            let kids = self.elements.iter().map(|element| StructKid::Elem(*element)).collect();
            let mut element = StructElem { k: kids, ..StructElem::new(StructType::Document, StructParent::Root(root)) };
            let mut namespaces = vec![];
            if self.structure2 {
                let namespace = context.write_namespace(lemon_pdf::structure_tree::Namespace::pdf20())?;
                element = element.in_namespace(namespace);
                namespaces.push(namespace);
            }
            context.write_reserved_object(document, element)?;
            let parent_tree = std::mem::take(&mut self.parent_tree);
            let mut tree = StructTreeRoot::new(vec![document], parent_tree, self.next_key);
            tree.namespaces = namespaces;
            context.write_reserved_object(root, tree)?;
            context.set_struct_tree_root(root);
            context.set_marked(true);
            if recipe.meta.language.is_none() {
                context.set_lang("en");
            }
        }
        let meta = &recipe.meta;
        let pdfa1 = context.pdfa() == Some(lemon_pdf::conformance::PdfAPart::Part1);
        context.set_document_metadata(&document_metadata(meta, pdfa1))?;
        if let Some(language) = &meta.language {
            context.set_lang(language);
        }
        if !recipe.outline.is_empty() {
            let items: Vec<OutlineItem> = recipe
                .outline
                .iter()
                .enumerate()
                .map(|(index, title)| OutlineItem::new(title.clone(), Destination { page: references[index % references.len()], point: (Pt(0.0), Pt(0.0)) }))
                .collect();
            context.set_outlines(&items)?;
        }
        if !recipe.labels.is_empty() {
            context.set_page_labels(recipe.labels.iter().map(|(start, style, prefix, number)| {
                let style = [PageLabelStyle::Decimal, PageLabelStyle::UpperRoman, PageLabelStyle::LowerRoman, PageLabelStyle::UpperLetters, PageLabelStyle::LowerLetters][usize::from(*style) % 5];
                (usize::from(*start), PageLabel::numbered(style, u32::from(*number) + 1).with_prefix(prefix.clone()))
            }));
        }
        if let Some(viewer) = &recipe.viewer {
            let mut preferences = ViewerPreferences { fit_window: viewer.fit_window, hide_toolbar: viewer.hide_toolbar, ..Default::default() };
            if let Some(none) = viewer.print_scaling_none {
                if self.wanted(context, Feature::ViewerPrintScaling) {
                    preferences.print_scaling = Some(if none { PrintScaling::None } else { PrintScaling::AppDefault });
                }
            }
            let options = viewer.duplex.is_some() || viewer.num_copies.is_some();
            if options && self.wanted(context, Feature::ViewerPrintOptions) {
                preferences.duplex = viewer.duplex.map(|duplex| [Duplex::Simplex, Duplex::DuplexFlipShortEdge, Duplex::DuplexFlipLongEdge][usize::from(duplex) % 3]);
                preferences.num_copies = viewer.num_copies.map(i64::from);
            }
            context.set_viewer_preferences(preferences)?;
        }
        // after the viewer preferences, which replace the ones that were set before
        if recipe.display_title && meta.title.is_some() {
            context.set_display_doc_title(true);
        }
        // the files: each embedded, associated with the document and perhaps registered
        let relationships = [
            lemon_pdf::file_spec::AfRelationship::Source,
            lemon_pdf::file_spec::AfRelationship::Data,
            lemon_pdf::file_spec::AfRelationship::Alternative,
            lemon_pdf::file_spec::AfRelationship::Supplement,
            lemon_pdf::file_spec::AfRelationship::EncryptedPayload,
            lemon_pdf::file_spec::AfRelationship::FormData,
            lemon_pdf::file_spec::AfRelationship::Schema,
            lemon_pdf::file_spec::AfRelationship::Unspecified,
        ];
        for file in &recipe.attachments {
            if !self.wanted(context, Feature::EmbeddedFiles) {
                break;
            }
            let mut relationship = relationships[usize::from(file.relationship) % relationships.len()];
            if matches!(
                relationship,
                lemon_pdf::file_spec::AfRelationship::EncryptedPayload
                    | lemon_pdf::file_spec::AfRelationship::FormData
                    | lemon_pdf::file_spec::AfRelationship::Schema
            ) && !self.wanted(context, Feature::AfRelationshipPdf2)
            {
                relationship = lemon_pdf::file_spec::AfRelationship::Data;
            }
            if !self.wanted(context, Feature::AssociatedFiles) {
                break;
            }
            let mut options = lemon_pdf::file_spec::AssociatedFileOptions::new(
                file.name.clone(),
                "text/plain",
                relationship,
            )
            .with_mod_date(lemon_pdf::object::ByteString(b"D:20240305143007Z".to_vec()));
            if self.accessible {
                // PDF/UA-2 and WTPDF want a description of every file in the embedded files tree
                options = options.with_description(format!("The file {}", file.name));
            }
            let associated = context.write_associated_file(b"the content of the file\n", options)?;
            context.add_associated_file(associated)?;
            if file.register {
                context.register_embedded_file(
                    lemon_pdf::object::ByteString(file.name.as_bytes().to_vec()),
                    associated.file_spec(),
                )?;
            }
        }
        Ok(())
    }
}
