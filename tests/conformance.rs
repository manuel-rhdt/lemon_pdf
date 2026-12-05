use lemon_pdf::conformance::{Choice, ConformanceError, Feature, PdfAPart, WriteOptions};
use lemon_pdf::font::builtin::BuiltInFont;
use lemon_pdf::graphics_state::{BlendMode, ExtGState};
use lemon_pdf::pagetree::Page;
use lemon_pdf::{DocumentContext, Version};

fn conformance_error(error: std::io::Error) -> ConformanceError {
    error.get_ref().and_then(|inner| inner.downcast_ref::<ConformanceError>()).cloned().expect("a conformance error")
}

fn document(part: Option<PdfAPart>) -> DocumentContext<'static> {
    let mut context = DocumentContext::with_writer(Vec::new(), Version::Pdf1_7).unwrap();
    if let Some(part) = part {
        context.set_pdfa(part).unwrap();
    }
    context
}

#[test]
fn translucent_graphics_states_are_errors_in_pdfa1_only() {
    for (part, ok) in [(None, true), (Some(PdfAPart::Part1), false), (Some(PdfAPart::Part2), true)] {
        let mut context = document(part);
        let mut page = Page::new();
        let result = page.add_content(&mut context, None, |page| {
            page.apply_ext_gstate(ExtGState::new().with_fill_alpha(0.5))
        });
        assert_eq!(result.is_ok(), ok, "{part:?}");
        if let Err(error) = result {
            assert!(matches!(conformance_error(error), ConformanceError::PdfA { feature: Feature::Transparency, .. }));
        }
    }
}

#[test]
fn opaque_normal_graphics_states_are_fine_in_pdfa1() {
    let mut context = document(Some(PdfAPart::Part1));
    let mut page = Page::new();
    page.add_content(&mut context, None, |page| {
        page.apply_ext_gstate(ExtGState::new().with_fill_alpha(1.0).with_blend_mode(BlendMode::Normal))
    })
    .unwrap();
}

#[test]
fn a_graphics_state_in_the_resources_is_checked_even_if_it_is_not_applied_here() {
    let mut context = document(Some(PdfAPart::Part1));
    let mut page = Page::new();
    let result = page.add_content(&mut context, None, |page| {
        page.resources.add_ext_gstate(ExtGState::new().with_blend_mode(BlendMode::Multiply));
        Ok(())
    });
    assert!(result.is_err());
}

#[test]
fn builtin_fonts_are_errors_in_every_pdfa_part() {
    for part in [PdfAPart::Part1, PdfAPart::Part2, PdfAPart::Part3] {
        let mut context = document(Some(part));
        assert!(BuiltInFont::Helvetica.font(&mut context).is_err(), "{part}");
    }
    assert!(BuiltInFont::Helvetica.font(&mut document(None)).is_ok());
}

#[test]
fn pdfa1_files_have_no_object_streams() {
    let mut buffer = Vec::new();
    {
        let mut context = DocumentContext::with_writer(&mut buffer, Version::Pdf1_7).unwrap();
        context.set_pdfa(PdfAPart::Part1).unwrap();
        let mut page = Page::new();
        page.add_content(&mut context, None, |_| Ok(())).unwrap();
        context.add_page(page).unwrap();
        context.finish().unwrap();
    }
    let text = String::from_utf8_lossy(&buffer);
    assert!(!text.contains("/ObjStm") && !text.contains("/XRef"));
    assert!(text.contains("\nxref\n"));
}

#[test]
fn object_streams_cannot_be_forced_on_in_pdfa1() {
    let mut context = document(Some(PdfAPart::Part1));
    let error = context.set_options(WriteOptions::default().with_object_streams(Choice::On)).unwrap_err();
    assert!(matches!(conformance_error(error), ConformanceError::PdfA { feature: Feature::ObjectStreams, .. }));
    assert!(!context.object_streams());
    assert!(!context.allows(Feature::ObjectStreams));
    assert!(!context.allows(Feature::Transparency));
}

#[test]
fn pdf_1_4_files_are_written_without_object_streams() {
    let mut buffer = Vec::new();
    let mut context = DocumentContext::with_writer(&mut buffer, Version::Pdf1_4).unwrap();
    let mut page = Page::new();
    page.add_content(&mut context, None, |_| Ok(())).unwrap();
    context.add_page(page).unwrap();
    context.finish().unwrap();
    assert!(buffer.starts_with(b"%PDF-1.4"));
    assert!(!String::from_utf8_lossy(&buffer).contains("/ObjStm"));
}
