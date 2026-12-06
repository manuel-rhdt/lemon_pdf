//! Random documents. A `Recipe` says what is in a document in plain values (so that proptest can
//! generate and shrink it); `apply` writes it to a `DocumentContext`, whatever profile that has.

use std::io;

use lemon_pdf::annotation::{Annotation, Destination, GoToAction, LinkAction, LinkAnnotation, UriAction};
use lemon_pdf::content::{ColorOperand, Matrix};
use lemon_pdf::color_space::LabColorSpace;
use lemon_pdf::conformance::Feature;
use lemon_pdf::graphics_state::{ExtGState, FillRule};
use lemon_pdf::image::{BitDepth, ColorSpace, Image};
use lemon_pdf::object::IndirectReference;
use lemon_pdf::outline::OutlineItem;
use lemon_pdf::output_intent::{OutputIntentDesc, OutputIntentSubtype};
use lemon_pdf::page_labels::{PageLabel, PageLabelStyle};
use lemon_pdf::pagetree::Page;
use lemon_pdf::viewer_preferences::{Duplex, PrintScaling, ViewerPreferences};
use lemon_pdf::xmp::XmpMetadata;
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
    /// A link to a URI or (with `Err`) to the page with the index modulo the number of pages.
    Link { rect: [i16; 4], target: Result<String, usize> },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meta {
    pub title: Option<String>,
    pub language: Option<String>,
    pub authors: Vec<String>,
    pub description: Option<String>,
    pub keywords: Option<String>,
    pub creator_tool: Option<String>,
    pub producer: Option<String>,
    pub date: Option<(u16, u8, u8)>,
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
        prop::option::of(text()),
        prop::option::of(text()),
        prop::option::of(text()),
        prop::option::of((1970u16..2100, 1u8..=12, 1u8..=28)),
    )
        .prop_map(|(title, language, authors, description, keywords, creator_tool, producer, date)| Meta {
            title, language, authors, description, keywords, creator_tool, producer, date,
        })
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
    )
        .prop_map(|(pages, meta, outline, labels, viewer, display_title)| Recipe { pages, meta, outline, labels, viewer, display_title })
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

struct Writer<'a> {
    disallowed: Disallowed,
    pdfa: bool,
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
pub fn apply(context: &mut DocumentContext<'_>, recipe: &Recipe, disallowed: Disallowed, refused: &mut Vec<Feature>) -> io::Result<()> {
    let mut writer = Writer { disallowed, pdfa: context.pdfa().is_some(), refused };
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
        page.add_content(context, |page_context| {
            for op in ops {
                writer.op(page_context, op, &references, &mut annotations)?;
            }
            Ok(())
        })?;
        for annotation in annotations {
            page.add_annotation(context, annotation)?;
        }
        context.add_reserved_page(references[index], page)?;
    }
    writer.document(context, recipe, &references)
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

    fn op(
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
            Op::Link { rect: [x0, y0, x1, y1], target } => {
                let rect = [pt(*x0.min(x1)), pt(*y0.min(y1)), pt(*x0.max(x1)), pt(*y0.max(y1))];
                let action = match target {
                    Ok(uri) => LinkAction::Uri(UriAction { uri: uri.as_str().into() }),
                    Err(index) => LinkAction::GoTo(GoToAction { destination: Destination { page: references[index % references.len()], point: (Pt(0.0), Pt(0.0)) } }),
                };
                annotations.push(Annotation::Link(LinkAnnotation::new(rect, action)));
                Ok(())
            }
        }
    }

    fn document(&mut self, context: &mut DocumentContext<'_>, recipe: &Recipe, references: &[IndirectReference<Page>]) -> io::Result<()> {
        let meta = &recipe.meta;
        let date = meta.date.map(|(year, month, day)| format!("{year:04}-{month:02}-{day:02}T12:00:00Z"));
        context.set_xmp(&XmpMetadata {
            title: meta.title.clone(),
            language: meta.language.clone(),
            authors: meta.authors.clone(),
            description: meta.description.clone(),
            keywords: meta.keywords.clone(),
            creator_tool: meta.creator_tool.clone(),
            producer: meta.producer.clone(),
            create_date: date.clone(),
            modify_date: date,
            pdfua_part: None,
        })?;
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
        if recipe.display_title && meta.title.is_some() {
            context.set_display_doc_title(true);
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
        Ok(())
    }
}
