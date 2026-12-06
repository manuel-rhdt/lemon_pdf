//! Properties of the writer, for random documents and profiles (no veraPDF needed; the
//! validation with it is in `verapdf.rs`).

mod common;

use common::recipe::{recipe, Disallowed};
use common::setup::{config, Std};
use common::{render, setup_strategy};
use lemon_pdf::conformance::{ConformanceError, Feature};
use proptest::prelude::*;

fn conformance_error(error: &std::io::Error) -> Option<ConformanceError> {
    error.get_ref()?.downcast_ref::<ConformanceError>().cloned()
}

fn feature_of(error: &ConformanceError) -> Feature {
    match error {
        ConformanceError::Version { feature, .. } | ConformanceError::PdfA { feature, .. } => *feature,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// The writer refuses exactly what the rules of the profile forbid: a document is written if
    /// and only if every feature it needs is allowed, and a refusal names a feature that the
    /// document asked for although it is not allowed.
    #[test]
    fn what_the_profile_forbids_is_refused_and_nothing_else(setup in setup_strategy(&Std::ALL), recipe in recipe()) {
        let mut refused = vec![];
        let result = render(&setup, &recipe, Disallowed::Try, &mut refused);
        match result {
            Ok(_) => prop_assert!(refused.is_empty(), "written although {refused:?} is not allowed"),
            Err(error) => {
                let error = conformance_error(&error);
                let error = error.ok_or_else(|| TestCaseError::fail("an error that is not about the profile"))?;
                prop_assert!(refused.contains(&feature_of(&error)), "refused {error} but asked for {refused:?}");
            }
        }
    }

    /// What is written when only allowed features are used loads again, with the pages that were
    /// written, the version of the profile, and the structure that the profile enables.
    #[test]
    fn allowed_documents_load_with_the_structure_of_the_profile(setup in setup_strategy(&Std::ALL), recipe in recipe()) {
        let bytes = render(&setup, &recipe, Disallowed::Skip, &mut vec![]).map_err(|error| TestCaseError::fail(error.to_string()))?;
        let config = config(&setup);
        let document = lopdf::Document::load_mem(&bytes).map_err(|error| TestCaseError::fail(error.to_string()))?;
        prop_assert_eq!(document.get_pages().len(), recipe.pages.len());
        let version = format!("{}", bytes.iter().take(8).map(|byte| *byte as char).collect::<String>());
        prop_assert_eq!(version, format!("%PDF-{}", config.version()));
        if config.ascii_only() {
            prop_assert!(bytes.is_ascii());
        }
        let has = |needle: &[u8]| bytes.windows(needle.len()).any(|window| window == needle);
        prop_assert_eq!(has(b"/Type /XRef") || has(b"/Type/XRef"), config.xref_streams());
        if !config.object_streams() {
            prop_assert!(!has(b"/ObjStm"));
        }
        for page_id in document.get_pages().values() {
            let content = document.get_page_content(*page_id);
            lopdf::content::Content::decode(&content).map_err(|error| TestCaseError::fail(error.to_string()))?;
        }
    }
}

fn plain_document() -> common::setup::Setup {
    common::setup::Setup::new(common::setup::Version::V17, Std::None)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// A number in a content stream is written in the notation of PDF (ISO 32000-1, 7.3.3), which
    /// has no exponent, however large or small the value is.
    #[test]
    fn numbers_in_content_have_no_exponent(values in prop::collection::vec(any::<f64>().prop_filter("finite", |value| value.is_finite()), 4)) {
        use lemon_pdf::{DocumentContext, Pt};
        let mut bytes = Vec::new();
        let mut context = DocumentContext::new(&mut bytes, config(&plain_document()));
        let mut page = lemon_pdf::Page::new();
        page.add_content(&mut context, |page| page.content.rect(Pt(values[0]), Pt(values[1]), Pt(values[2]), Pt(values[3]))).unwrap();
        context.add_page(page).unwrap();
        context.finish().unwrap();
        let document = lopdf::Document::load_mem(&bytes).map_err(|error| TestCaseError::fail(error.to_string()))?;
        let id = *document.get_pages().values().next().unwrap();
        let content = document.get_page_content(id);
        let decoded = lopdf::content::Content::decode(&content).map_err(|error| TestCaseError::fail(error.to_string()))?;
        prop_assert_eq!(decoded.operations.len(), 1, "{}", String::from_utf8_lossy(&content));
        let operands = &decoded.operations[0].operands;
        prop_assert_eq!(operands.len(), 4);
        for operand in operands {
            match operand {
                // an integer is at most 2147483647 for PDF/A (ISO 19005-1, 6.1.12)
                lopdf::Object::Integer(value) => prop_assert!(value.abs() <= i64::from(i32::MAX), "{value}"),
                lopdf::Object::Real(_) => {}
                other => prop_assert!(false, "{other:?}"),
            }
        }
        // and the text has no exponent (the operator is `re`)
        let text = String::from_utf8(content).unwrap();
        prop_assert!(!text.trim_end().trim_end_matches("re").contains(['e', 'E']), "{text}");
    }

    /// A value that is not a number is an error, or it is not written: the content has no `NaN`
    /// and no `inf`.
    #[test]
    fn values_that_are_not_numbers_do_not_get_into_the_file(value in prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)]) {
        use lemon_pdf::{DocumentContext, Pt};
        let mut bytes = Vec::new();
        let mut context = DocumentContext::new(&mut bytes, config(&plain_document()));
        let mut page = lemon_pdf::Page::new();
        let result = page.add_content(&mut context, |page| page.content.rect(Pt(value), Pt(0.0), Pt(1.0), Pt(1.0)));
        if result.is_ok() {
            context.add_page(page).unwrap();
            context.finish().unwrap();
            let text = String::from_utf8_lossy(&bytes).to_lowercase();
            prop_assert!(!text.contains("nan") && !text.contains("inf "), "a non-number is in the file");
        }
    }
}
