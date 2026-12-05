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
        let result = page.add_content(&mut context, |page| {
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
    page.add_content(&mut context, |page| {
        page.apply_ext_gstate(ExtGState::new().with_fill_alpha(1.0).with_blend_mode(BlendMode::Normal))
    })
    .unwrap();
}

#[test]
fn a_graphics_state_in_the_resources_is_checked_even_if_it_is_not_applied_here() {
    let mut context = document(Some(PdfAPart::Part1));
    let mut page = Page::new();
    let result = page.add_content(&mut context, |page| {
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
        page.add_content(&mut context, |_| Ok(())).unwrap();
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
    page.add_content(&mut context, |_| Ok(())).unwrap();
    context.add_page(page).unwrap();
    context.finish().unwrap();
    assert!(buffer.starts_with(b"%PDF-1.4"));
    assert!(!String::from_utf8_lossy(&buffer).contains("/ObjStm"));
}

#[test]
fn compression_is_the_default_and_a_choice() {
    use lemon_pdf::stream::StreamFilter;
    assert_eq!(document(None).stream_filter(), Some(StreamFilter::Deflate));
    let mut context = document(None);
    context.set_options(WriteOptions::default().with_compression(Choice::Off)).unwrap();
    assert_eq!(context.stream_filter(), None);

    let write = |without: bool| {
        let mut buffer = Vec::new();
        let profile = lemon_pdf::conformance::OutputProfile::<lemon_pdf::conformance::V17>::new();
        let mut context = if without { profile.without_compression() } else { profile }.build(&mut buffer).unwrap();
        let mut page = Page::new();
        page.add_content(&mut context, |page| {
            for _ in 0..200 {
                page.content.rect(lemon_pdf::Pt(0.0), lemon_pdf::Pt(0.0), lemon_pdf::Pt(1.0), lemon_pdf::Pt(1.0))?;
            }
            Ok(())
        })
        .unwrap();
        context.add_page(page).unwrap();
        context.finish().unwrap();
        buffer
    };
    let (compressed, raw) = (write(false), write(true));
    assert!(compressed.len() < raw.len());
    assert!(String::from_utf8_lossy(&raw).contains("1 0 0 1 re") || String::from_utf8_lossy(&raw).contains(" re"));
}

#[test]
fn without_compression_nothing_is_compressed() {
    use lemon_pdf::conformance::{OutputProfile, V17};
    use lemon_pdf::image::Image;
    for without in [false, true] {
        let profile = OutputProfile::<V17>::new();
        let mut buffer = Vec::new();
        {
            let mut context = if without { profile.without_compression() } else { profile }.build(&mut buffer).unwrap();
            // object streams are on: they and the cross-reference stream are streams too
            assert!(context.object_streams());
            let image = Image::from_rgb8(4, 4, vec![7; 48]).unwrap();
            context.write_image(image).unwrap();
            let mut page = Page::new();
            page.add_content(&mut context, |_| Ok(())).unwrap();
            context.add_page(page).unwrap();
            context.finish().unwrap();
        }
        let text = String::from_utf8_lossy(&buffer);
        assert_eq!(text.contains("FlateDecode"), !without, "without compression: {without}");
    }
}
