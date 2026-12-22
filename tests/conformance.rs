use lemon_pdf::conformance::standard::{Pdfa1b, Pdfa2b, Pdfa3b};
use lemon_pdf::conformance::{AsciiOnly, ConformanceError, Feature, NoStandard, OutputProfile, PdfAPart, V14, V17, V20};
use lemon_pdf::font::builtin::BuiltInFont;
use lemon_pdf::graphics_state::{BlendMode, ExtGState};
use lemon_pdf::pagetree::Page;
use lemon_pdf::DocumentContext;

fn conformance_error(error: std::io::Error) -> ConformanceError {
    error.get_ref().and_then(|inner| inner.downcast_ref::<ConformanceError>()).cloned().expect("a conformance error")
}

fn document(part: Option<PdfAPart>) -> DocumentContext<'static> {
    match part {
        None => OutputProfile::<V17>::new().build(Vec::new()),
        Some(PdfAPart::Part1) => OutputProfile::<V17, Pdfa1b>::new().build(Vec::new()),
        Some(PdfAPart::Part2) => OutputProfile::<V17, Pdfa2b>::new().build(Vec::new()),
        Some(PdfAPart::Part3) => OutputProfile::<V17, Pdfa3b>::new().build(Vec::new()),
        Some(PdfAPart::Part4) => OutputProfile::<V20, lemon_pdf::conformance::standard::Pdfa4>::new().build(Vec::new()),
        Some(PdfAPart::Part4e) => OutputProfile::<V20, lemon_pdf::conformance::standard::Pdfa4e>::new().build(Vec::new()),
        Some(PdfAPart::Part4f) => OutputProfile::<V20, lemon_pdf::conformance::standard::Pdfa4f>::new().build(Vec::new()),
    }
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
            assert!(matches!(conformance_error(error), ConformanceError::Standard { feature: Feature::Transparency, .. }));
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
        let mut context = OutputProfile::<V17, Pdfa1b>::new().build(&mut buffer);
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
fn pdfa1_has_neither_object_streams_nor_transparency() {
    let context = document(Some(PdfAPart::Part1));
    assert!(!context.object_streams());
    assert!(!context.allows(Feature::ObjectStreams));
    assert!(!context.allows(Feature::Transparency));
}

#[test]
fn pdf_1_4_files_are_written_without_object_streams() {
    let mut buffer = Vec::new();
    let mut context = OutputProfile::<V14>::new().build(&mut buffer);
    let mut page = Page::new();
    page.add_content(&mut context, |_| Ok(())).unwrap();
    context.add_page(page).unwrap();
    context.finish().unwrap();
    assert!(buffer.starts_with(b"%PDF-1.4"));
    assert!(!String::from_utf8_lossy(&buffer).contains("/ObjStm"));
}

#[test]
fn compression_is_a_feature_of_the_profile() {
    use lemon_pdf::stream::StreamFilter;
    assert_eq!(document(None).stream_filter(), None);
    assert_eq!(OutputProfile::<V17>::new().enable_compression().build(Vec::new()).stream_filter(), Some(StreamFilter::Deflate(lemon_pdf::stream::FlateLevel::Default)));

    let write = |compressed: bool| {
        let mut buffer = Vec::new();
        let profile = OutputProfile::<V17>::new();
        let mut context = if compressed { profile.enable_compression() } else { profile }.build(&mut buffer);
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
    let (compressed, raw) = (write(true), write(false));
    assert!(compressed.len() < raw.len());
    assert!(String::from_utf8_lossy(&raw).contains("1 0 0 1 re") || String::from_utf8_lossy(&raw).contains(" re"));
}

#[test]
fn without_compression_nothing_is_compressed() {
    use lemon_pdf::conformance::{OutputProfile, V17};
    use lemon_pdf::image::Image;
    for without in [false, true] {
        let profile = OutputProfile::<V17>::new().enable_object_streams();
        let mut buffer = Vec::new();
        {
            let mut context = if without { profile } else { profile.enable_compression() }.build(&mut buffer);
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

/// The bytes of base 85 data, decoded.
fn ascii85_decode(encoded: &[u8]) -> Vec<u8> {
    let digits: Vec<u8> =
        encoded.iter().copied().take_while(|b| *b != b'~').filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::new();
    for chunk in digits.chunks(5) {
        let mut value = 0u64;
        for i in 0..5 {
            value = value * 85 + u64::from(chunk.get(i).map_or(84, |digit| digit - b'!'));
        }
        out.extend_from_slice(&(value as u32).to_be_bytes()[..chunk.len() - 1]);
    }
    out
}

#[test]
fn an_ascii_only_file_has_only_ascii_bytes() {
    use lemon_pdf::image::Image;
    use lemon_pdf::object::TextString;
    use lemon_pdf::output_intent::{OutputIntentDesc, OutputIntentSubtype};

    for compressed in [true, false] {
        let profile = OutputProfile::<V17, NoStandard, AsciiOnly>::new();
        let profile = if compressed { profile.enable_compression() } else { profile };
        let mut buffer = Vec::new();
        {
            let mut context = profile.build(&mut buffer);
            assert!(context.ascii_only() && !context.object_streams());
            context.document_info.insert("Title".to_owned(), TextString("Grüße €".to_owned()));
            context
                .set_metadata("<?xpacket begin=\"\u{FEFF}\" id=\"x\"?><x:xmpmeta xmlns:x=\"adobe:ns:meta/\">Grüße</x:xmpmeta>")
                .unwrap();
            context
                .add_output_intent(
                    OutputIntentDesc {
                        subtype: OutputIntentSubtype::PdfA,
                        output_condition_identifier: "sRGB".to_owned(),
                        info: None,
                        profile: lemon_pdf::icc::srgb_profile(),
                        components: 3,
                    },
                )
                .unwrap();
            context.write_image(Image::from_rgb8(4, 4, (0..48).collect()).unwrap()).unwrap();
            let mut page = Page::new();
            page.add_content(&mut context, |page| page.content.rect(lemon_pdf::Pt(1.0), lemon_pdf::Pt(2.0), lemon_pdf::Pt(3.0), lemon_pdf::Pt(4.0))).unwrap();
            context.add_page(page).unwrap();
            context.finish().unwrap();
        }
        assert!(buffer.is_ascii(), "compressed: {compressed}: byte {:?}", buffer.iter().position(|b| !b.is_ascii()));
        let text = String::from_utf8(buffer).unwrap();
        assert!(!text.contains("/ObjStm") && !text.contains("/XRef"));
        assert!(text.contains("/Filter /ASCII85Decode") || text.contains("/Filter [ /ASCII85Decode /FlateDecode ]"));
        // the metadata is not filtered, and has the references
        assert!(text.contains("Gr&#xFC;&#xDF;e"), "{text}");
        assert!(text.contains("<?xpacket begin=\"\" id=\"x\"?>"));
        // the content is encoded whether it is compressed or not
        assert!(!text.contains("1 2 3 4 re"));
    }
}

#[test]
fn ascii_only_content_can_be_decoded_again() {
    use lemon_pdf::conformance::{AsciiOnly, OutputProfile, V17};
    let mut buffer = Vec::new();
    {
        let mut context = OutputProfile::<V17, lemon_pdf::conformance::NoStandard, AsciiOnly>::new().build(&mut buffer);
        let mut page = Page::new();
        page.add_content(&mut context, |page| page.content.rect(lemon_pdf::Pt(1.0), lemon_pdf::Pt(2.0), lemon_pdf::Pt(3.0), lemon_pdf::Pt(4.0))).unwrap();
        context.add_page(page).unwrap();
        context.finish().unwrap();
    }
    let text = String::from_utf8(buffer).unwrap();
    let marker = "/Filter /ASCII85Decode";
    let at = text.find(marker).expect("an encoded stream");
    let data_start = at + text[at..].find("stream\n").unwrap() + "stream\n".len();
    let data_end = data_start + text[data_start..].find("~>").unwrap() + 2;
    let decoded = ascii85_decode(text[data_start..data_end].as_bytes());
    assert!(String::from_utf8_lossy(&decoded).contains("1 2 3 4 re"), "{:?}", String::from_utf8_lossy(&decoded));
}

#[test]
fn ascii_only_has_no_object_streams() {
    let context = OutputProfile::<V17, NoStandard, AsciiOnly>::new().build(Vec::new());
    assert!(context.ascii_only() && !context.object_streams());
}

#[test]
fn the_metadata_says_the_level_that_the_document_is_written_for() {
    use lemon_pdf::conformance::PdfALevel;
    use lemon_pdf::metadata::DocumentMetadata;

    let write = |level: Option<PdfALevel>| {
        let mut output = Vec::new();
        {
            let mut context = match level {
                Some(PdfALevel::Pdfa2u) => OutputProfile::<V17, lemon_pdf::conformance::standard::Pdfa2u>::new().build(&mut output),
                _ => OutputProfile::<V17>::new().build(&mut output),
            };
            assert_eq!(context.pdfa_level(), level);
            context.set_document_metadata(&DocumentMetadata { title: "T".into(), ..Default::default() }).unwrap();
            context.finish().unwrap();
        }
        String::from_utf8_lossy(&output).into_owned()
    };
    let pdf = write(Some("2u".parse().unwrap()));
    assert!(pdf.contains("<pdfaid:part>2</pdfaid:part>") && pdf.contains("<pdfaid:conformance>U</pdfaid:conformance>"));
    assert!(!write(None).contains("pdfaid"));
}

#[test]
fn sixteen_bit_images_and_icc_v4_profiles_need_pdf_15() {
    use lemon_pdf::image::{BitDepth, ColorSpace, Image};
    let image = || Image::new(1, 1, ColorSpace::DeviceGray, BitDepth::Sixteen, vec![0, 0]).unwrap();
    let mut old = OutputProfile::<V14>::new().build(Vec::new());
    let error = conformance_error(old.write_image(image()).unwrap_err());
    assert!(matches!(error, ConformanceError::Version { .. }), "{error}");
    OutputProfile::<V17>::new().build(Vec::new()).write_image(image()).unwrap();
    // the sRGB profile that is built in is version 2, a version 4 one is not for PDF/A-1
    let v4 = lemon_pdf::icc::display_p3_profile();
    let info = lemon_pdf::icc::inspect_profile(&v4).unwrap();
    assert!(info.major_version >= 3, "the profile is meant to be version 4");
    {
        let error = conformance_error(document(Some(PdfAPart::Part1)).write_icc_profile(v4.clone(), 3).unwrap_err());
        assert!(matches!(error, ConformanceError::Standard { .. }), "{error}");
        assert!(old.write_icc_profile(v4.clone(), 3).is_err());
        document(Some(PdfAPart::Part2)).write_icc_profile(v4, 3).unwrap();
    }
    document(Some(PdfAPart::Part1)).write_icc_profile(lemon_pdf::icc::srgb_profile(), 3).unwrap();
}

#[test]
fn the_profile_identifies_pdfua_and_wtpdf_in_the_metadata() {
    use lemon_pdf::conformance::standard::{Pdfua2, WtpdfAccessibility, WtpdfReuse};
    use lemon_pdf::conformance::{PdfUa, Wtpdf};
    use lemon_pdf::metadata::DocumentMetadata;

    fn written<V: lemon_pdf::conformance::PdfVersion, S: lemon_pdf::conformance::StandardFor<V>>() -> String {
        let mut output = Vec::new();
        {
            let mut context = OutputProfile::<V, S>::new().build(&mut output);
            context.set_document_metadata(&DocumentMetadata { title: "T".into(), ..Default::default() }).unwrap();
            context.finish().unwrap();
        }
        String::from_utf8_lossy(&output).into_owned()
    }

    let ua2 = written::<V20, Pdfua2>();
    assert!(ua2.contains("<pdfuaid:part>2</pdfuaid:part>") && ua2.contains("<pdfuaid:rev>2024</pdfuaid:rev>"));
    assert!(!ua2.contains("pdfaid") && !ua2.contains("pdfd:"));

    let accessibility = written::<V20, WtpdfAccessibility>();
    assert!(accessibility.contains("<pdfd:conformsTo>http://pdfa.org/declarations/wtpdf#accessibility1.0</pdfd:conformsTo>"));
    assert!(!accessibility.contains("<pdfuaid:") && !accessibility.contains("pdfaid"));
    let reuse = written::<V20, WtpdfReuse>();
    assert!(reuse.contains("http://pdfa.org/declarations/wtpdf#reuse1.0"));

    let context = OutputProfile::<V20, Pdfua2>::new().build(Vec::new());
    assert_eq!(context.pdfua(), Some(PdfUa::Part2));
    assert_eq!(context.wtpdf(), None);
    assert_eq!(context.pdfa_level(), None);
    let context = OutputProfile::<V20, WtpdfAccessibility>::new().build(Vec::new());
    assert_eq!(context.wtpdf(), Some(Wtpdf::Accessibility));
    assert_eq!(context.pdfua(), None);
}
