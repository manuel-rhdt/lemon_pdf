//! The documents that the writer makes for PDF/A, PDF/UA and WTPDF are validated with veraPDF
//! (see `common::verapdf` for how to get it; the tests are skipped without).
//!
//! Random documents are drawn from the strategy of `common::recipe` with the profiles of every
//! level of PDF/A, of PDF/UA-1 and -2 and of the levels of WTPDF 1.0, and of PDF/A-4f with
//! PDF/UA-2 or WTPDF (validated against both standards), written in one batch for each level (a
//! run of veraPDF starts a JVM), and validated. A document that fails is shrunk (a few steps:
//! every try is a run) and reported with its recipe, the rules that it breaks and the file.

mod common;

use std::path::PathBuf;

use common::recipe::{Disallowed, Recipe};
use common::setup::{Setup, Std};
use common::{render, setup_strategy, verapdf};
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::TestRunner;

/// The documents for each level; `VERAPDF_CASES` sets more (or fewer).
fn cases() -> usize {
    std::env::var("VERAPDF_CASES").ok().and_then(|cases| cases.parse().ok()).unwrap_or(24)
}
const SHRINKS: usize = 40;

fn dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lemon_pdf_verapdf_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fails(lib: &std::path::Path, flavour: &str, setup: &Setup, recipe: &Recipe, name: &str) -> Option<verapdf::Verdict> {
    let bytes = render(setup, recipe, Disallowed::Skip, &mut vec![]).expect("a document with only what the profile allows is written");
    let path = dir().join(format!("{name}.pdf"));
    std::fs::write(&path, bytes).unwrap();
    verapdf::validate(lib, flavour, &[path]).pop().filter(|verdict| !verdict.passed)
}

fn check_documents(standard: Std, strategy: proptest::strategy::BoxedStrategy<(Setup, Recipe)>) {
    let Some(lib) = verapdf::lib() else {
        eprintln!("skipped: VERAPDF_LIB is not set (see tools/fetch_verapdf.sh)");
        return;
    };
    let flavour = standard.flavour().unwrap();
    let mut runner = TestRunner::default();
    let mut trees = vec![];
    let mut files = vec![];
    for case in 0..cases() {
        let tree = strategy.new_tree(&mut runner).unwrap();
        let (setup, recipe) = tree.current();
        let bytes = render(&setup, &recipe, Disallowed::Skip, &mut vec![]).expect("a document with only what the profile allows is written");
        let path = dir().join(format!("{flavour}_{case}.pdf"));
        std::fs::write(&path, bytes).unwrap();
        files.push(path);
        trees.push(tree);
    }
    let verdicts = verapdf::validate(&lib, flavour, &files);
    let Some((index, verdict)) = verdicts.iter().enumerate().find(|(_, verdict)| !verdict.passed) else {
        return;
    };
    // shrink the first failure
    let mut tree = trees.swap_remove(index);
    let mut last = (tree.current(), verdict.failures.clone());
    for step in 0..SHRINKS {
        let progressed = if fails_now(&lib, flavour, &tree, step).is_some() { tree.simplify() } else { tree.complicate() };
        if !progressed {
            break;
        }
        if let Some(failed) = fails_now(&lib, flavour, &tree, step) {
            last = (tree.current(), failed.failures);
        }
    }
    let ((setup, recipe), failures) = last;
    let kept = dir().join(format!("{flavour}_failed.pdf"));
    std::fs::write(&kept, render(&setup, &recipe, Disallowed::Skip, &mut vec![]).unwrap()).unwrap();
    panic!("a document does not conform to {flavour}\nrules: {failures:?}\nsetup: {setup:?}\nrecipe: {recipe:#?}\nfile: {}", kept.display());
}

fn check_flavour(standard: Std) {
    let standards: &'static [Std] = Box::leak(Box::new([standard]));
    check_documents(standard, (setup_strategy(standards), common::recipe::recipe()).boxed());
}

/// A recipe made to have what PDF/UA and WTPDF want of a document: tagged, with a title, a
/// language and the title in the window.
fn accessible(mut recipe: Recipe) -> Recipe {
    recipe.tagged = true;
    recipe.display_title = true;
    recipe.meta.title.get_or_insert_with(|| "Title".to_owned());
    recipe.meta.language.get_or_insert_with(|| "en".to_owned());
    // text for people has no characters of the private use areas (ISO 14289-2, 8.6)
    for title in &mut recipe.outline {
        title.retain(|c| !matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{10ffff}'));
    }
    recipe
}

/// The documents that claim PDF/UA (or WTPDF) with `standard`, made to have what those standards
/// want of them, conform to it.
fn check_accessible(standard: Std) {
    let standards: &'static [Std] = Box::leak(Box::new([standard]));
    let strategy = (setup_strategy(standards), common::recipe::recipe()).prop_map(|(setup, recipe)| (setup, accessible(recipe)));
    check_documents(standard, strategy.boxed());
}

fn fails_now(lib: &std::path::Path, flavour: &str, tree: &impl ValueTree<Value = (Setup, Recipe)>, step: usize) -> Option<verapdf::Verdict> {
    let (setup, recipe) = tree.current();
    fails(lib, flavour, &setup, &recipe, &format!("{flavour}_shrink_{step}"))
}

#[test]
fn pdfa_1a_documents_conform() {
    check_flavour(Std::A1a);
}

#[test]
fn pdfa_2a_documents_conform() {
    check_flavour(Std::A2a);
}

#[test]
fn pdfa_3a_documents_conform() {
    check_flavour(Std::A3a);
}

#[test]
fn pdfa_1b_documents_conform() {
    check_flavour(Std::A1b);
}

#[test]
fn pdfa_2b_documents_conform() {
    check_flavour(Std::A2b);
}

#[test]
fn pdfa_2u_documents_conform() {
    check_flavour(Std::A2u);
}

#[test]
fn pdfa_3b_documents_conform() {
    check_flavour(Std::A3b);
}

#[test]
fn pdfa_3u_documents_conform() {
    check_flavour(Std::A3u);
}

#[test]
fn pdfa_4_documents_conform() {
    check_flavour(Std::A4);
}

#[test]
fn pdfa_4e_documents_conform() {
    check_flavour(Std::A4e);
}

#[test]
fn pdfa_4f_documents_conform() {
    check_flavour(Std::A4f);
}

/// The documents that claim PDF/UA-1 conform to it.
#[test]
fn pdfua_1_documents_conform() {
    check_accessible(Std::Ua1);
}

/// The documents that claim PDF/UA-2 conform to it.
#[test]
fn pdfua_2_documents_conform() {
    check_accessible(Std::Ua2);
}

/// The documents that claim WTPDF 1.0 accessibility conform to it.
#[test]
fn wtpdf_accessibility_documents_conform() {
    check_accessible(Std::WtpdfAccessibility);
}

/// The documents that claim WTPDF 1.0 reuse conform to it.
#[test]
fn wtpdf_reuse_documents_conform() {
    check_accessible(Std::WtpdfReuse);
}

/// The documents that claim PDF/A-4f and PDF/UA-2 (or WTPDF 1.0 accessibility) conform to both
/// standards: they are validated with the flavour of each.
fn check_combination(standard: Std, flavours: &[&str]) {
    let Some(lib) = verapdf::lib() else {
        eprintln!("skipped: VERAPDF_LIB is not set (see tools/fetch_verapdf.sh)");
        return;
    };
    let standards: &'static [Std] = Box::leak(Box::new([standard]));
    let strategy = (setup_strategy(standards), common::recipe::recipe()).prop_map(|(setup, recipe)| (setup, accessible(recipe)));
    let mut runner = TestRunner::default();
    let mut files = vec![];
    let mut recipes = vec![];
    for case in 0..cases() {
        let (setup, recipe) = strategy.new_tree(&mut runner).unwrap().current();
        let bytes = render(&setup, &recipe, Disallowed::Skip, &mut vec![]).expect("a document with only what the profile allows is written");
        let path = dir().join(format!("{}_combined_{case}.pdf", standard.flavour().unwrap()));
        std::fs::write(&path, bytes).unwrap();
        files.push(path);
        recipes.push((setup, recipe));
    }
    for flavour in flavours {
        let verdicts = verapdf::validate(&lib, flavour, &files);
        if let Some((index, verdict)) = verdicts.iter().enumerate().find(|(_, verdict)| !verdict.passed) {
            let (setup, recipe) = &recipes[index];
            panic!(
                "a document does not conform to {flavour}\nrules: {:?}\nsetup: {setup:?}\nrecipe: {recipe:#?}\nfile: {}",
                verdict.failures,
                verdict.path.display()
            );
        }
    }
}

/// PDF/A-4f with PDF/UA-2.
#[test]
fn pdfa4f_with_pdfua2_documents_conform() {
    check_combination(Std::A4fUa2, &["4f", "ua2"]);
}

/// PDF/A-4f with WTPDF 1.0 accessibility.
#[test]
fn pdfa4f_with_wtpdf_documents_conform() {
    check_combination(Std::A4fWtpdfAccessibility, &["4f", "wt1a"]);
}

/// PDF/A-3b with PDF/UA-1, whose `pdfuaid` properties the XMP schema of PDF/A declares.
#[test]
fn pdfa3b_with_pdfua1_documents_conform() {
    check_combination(Std::A3bUa1, &["3b", "ua1"]);
}

/// A PDF/A-4f document with a native MathML namespace subtree, PDF 2.0 roles, a namespace-
/// owned attribute and associated files (the MathML of the formula on its `Formula` element,
/// the source on the document), validated by veraPDF.
#[test]
fn a_native_mathml_pdfa4f_document_conforms() {
    use lemon_pdf::conformance::standard::Pdfa4f;
    use lemon_pdf::conformance::{OutputProfile, V20};
    use lemon_pdf::file_spec::{AfRelationship, AssociatedFileOptions};
    use lemon_pdf::object::{ByteString, Name, TextString};
    use lemon_pdf::output_intent::{OutputIntentDesc, OutputIntentSubtype};
    use lemon_pdf::structure_tree::{
        AttributeObject, AttributeValue, Namespace, NamespaceRoleTarget, NumberTree, ParentTreeEntry, StructElem,
        StructKid, StructParent, StructTreeRoot, StructType,
    };
    use lemon_pdf::metadata::DocumentMetadata;
    use lemon_pdf::Page;

    let Some(lib) = verapdf::lib() else {
        eprintln!("skipped: VERAPDF_LIB is not set (see tools/fetch_verapdf.sh)");
        return;
    };
    let mut bytes = Vec::new();
    {
        let mut context = OutputProfile::<V20, Pdfa4f>::new().enable_object_streams().enable_compression().build(&mut bytes);
        context
            .set_document_metadata(&DocumentMetadata {
                title: "A formula".into(),
                languages: vec!["en".to_owned()],
                ..Default::default()
            })
            .unwrap();
        context.set_lang("en");
        context
            .add_output_intent(OutputIntentDesc {
                subtype: OutputIntentSubtype::PdfA,
                output_condition_identifier: "sRGB IEC61966-2.1".to_owned(),
                info: None,
                profile: lemon_pdf::icc::srgb_profile(),
                components: 3,
            })
            .unwrap();

        let pdf20 = context.write_namespace(Namespace::pdf20()).unwrap();
        let mathml = context.write_namespace(Namespace::mathml()).unwrap();
        let custom = context
            .write_namespace(
                Namespace::new("urn:example:journal")
                    .with_role_map("emph", NamespaceRoleTarget::Qualified(StructType::Em, pdf20)),
            )
            .unwrap();
        let source = context
            .write_associated_file(
                b"<math><mi>x</mi></math>",
                AssociatedFileOptions::new("formula.mml", "application/mathml+xml", AfRelationship::Supplement)
                    .with_mod_date(ByteString(b"D:20240305143007Z".to_vec())),
            )
            .unwrap();
        let note = context
            .write_associated_file(
                b"the source of the document",
                AssociatedFileOptions::new("source.txt", "text/plain", AfRelationship::Source),
            )
            .unwrap();
        context
            .register_embedded_file(ByteString(b"source.txt".to_vec()), note.file_spec())
            .unwrap();
        context.add_associated_file(note).unwrap();

        let root_ref = context.create_reference::<StructTreeRoot>();
        let doc_ref = context.create_reference::<StructElem>();
        let formula_ref = context.create_reference::<StructElem>();
        let math_ref = context.create_reference::<StructElem>();
        let mi_ref = context.create_reference::<StructElem>();
        let note_ref = context.create_reference::<StructElem>();
        let emph_ref = context.create_reference::<StructElem>();

        let page_ref = context.create_reference::<lemon_pdf::Page>();
        let mut page = Page::new();
        page.struct_parents = Some(0);
        page.add_content(&mut context, |page| {
            page.content.begin_structure_content(&Name::from("Span"), 0)?;
            page.content.set_fill_color(lemon_pdf::content::ColorOperand::Gray(0.9))?;
            page.content.rect(lemon_pdf::Pt(10.0), lemon_pdf::Pt(10.0), lemon_pdf::Pt(20.0), lemon_pdf::Pt(20.0))?;
            page.content.fill_path()?;
            page.content.end_marked_content()?;
            Ok(())
        })
        .unwrap();
        context.add_reserved_page(page_ref, page).unwrap();

        let mut formula = StructElem::new(StructType::Formula, StructParent::Elem(doc_ref)).in_namespace(pdf20);
        formula.pg = Some(page_ref);
        formula.k.push(StructKid::Elem(math_ref));
        formula.af.push(source);
        formula.alt = Some(TextString("x".to_owned()));
        // a PDF 2.0 role of the PDF 2.0 namespace
        context.write_reserved_object(formula_ref, formula).unwrap();

        let mut math = StructElem::new(StructType::Other(Name::from("math")), StructParent::Elem(formula_ref)).in_namespace(mathml);
        math.k.push(StructKid::Elem(mi_ref));
        context.write_reserved_object(math_ref, math).unwrap();

        let mut mi = StructElem::new(StructType::Other(Name::from("mi")), StructParent::Elem(math_ref)).in_namespace(mathml);
        mi.pg = Some(page_ref);
        mi.k.push(StructKid::Mcid(0));
        let mut attributes = AttributeObject::namespaced(mathml);
        attributes.attributes.insert("mathvariant".to_owned(), AttributeValue::Text(TextString("italic".to_owned())));
        mi.a.push(attributes);
        context.write_reserved_object(mi_ref, mi).unwrap();

        let mut note_elem = StructElem::new(StructType::FENote, StructParent::Elem(doc_ref)).in_namespace(pdf20);
        note_elem.pg = Some(page_ref);
        note_elem.k.push(StructKid::Elem(emph_ref));
        context.write_reserved_object(note_ref, note_elem).unwrap();
        // a custom namespace that maps its role to `Em` of the PDF 2.0 namespace
        let emph = StructElem::new(StructType::Other(Name::from("emph")), StructParent::Elem(note_ref)).in_namespace(custom);
        context.write_reserved_object(emph_ref, emph).unwrap();

        let mut doc = StructElem::new(StructType::Document, StructParent::Root(root_ref));
        doc.k.push(StructKid::Elem(formula_ref));
        doc.k.push(StructKid::Elem(note_ref));
        context.write_reserved_object(doc_ref, doc).unwrap();

        let mut parent_tree = NumberTree::default();
        parent_tree.nums.insert(0, ParentTreeEntry::Page(vec![Some(mi_ref)]));
        let mut root = StructTreeRoot::new(vec![doc_ref], parent_tree, 1);
        root.namespaces = vec![pdf20, mathml, custom];
        context.write_reserved_object(root_ref, root).unwrap();
        context.set_struct_tree_root(root_ref);
        context.set_marked(true);
        context.finish().unwrap();
    }
    let path = dir().join("mathml_4f.pdf");
    std::fs::write(&path, &bytes).unwrap();
    let verdicts = verapdf::validate(&lib, "4f", std::slice::from_ref(&path));
    assert!(verdicts[0].passed, "PDF/A-4f: {:?}\nfile: {}", verdicts[0].failures, path.display());
}

/// A PDF/A-3a document with associated files on the catalog and a structure element (what
/// PDF/A-3 allows instead of the namespaces of PDF 2.0), validated by veraPDF.
#[test]
fn a_pdfa3a_document_with_associated_files_conforms() {
    use lemon_pdf::conformance::standard::Pdfa3a;
    use lemon_pdf::conformance::{OutputProfile, V17};
    use lemon_pdf::file_spec::{AfRelationship, AssociatedFileOptions};
    use lemon_pdf::object::{ByteString, Name, TextString};
    use lemon_pdf::output_intent::{OutputIntentDesc, OutputIntentSubtype};
    use lemon_pdf::structure_tree::{NumberTree, ParentTreeEntry, StructElem, StructKid, StructParent, StructTreeRoot, StructType};
    use lemon_pdf::metadata::DocumentMetadata;
    use lemon_pdf::Page;

    let Some(lib) = verapdf::lib() else {
        eprintln!("skipped: VERAPDF_LIB is not set (see tools/fetch_verapdf.sh)");
        return;
    };
    let mut bytes = Vec::new();
    {
        let mut context = OutputProfile::<V17, Pdfa3a>::new().enable_object_streams().enable_compression().build(&mut bytes);
        context
            .set_document_metadata(&DocumentMetadata { title: "A chart".into(), languages: vec!["en".to_owned()], ..Default::default() })
            .unwrap();
        context.set_lang("en");
        context
            .add_output_intent(OutputIntentDesc {
                subtype: OutputIntentSubtype::PdfA,
                output_condition_identifier: "sRGB IEC61966-2.1".to_owned(),
                info: None,
                profile: lemon_pdf::icc::srgb_profile(),
                components: 3,
            })
            .unwrap();
        // the fallback name is given (ASCII), the Unicode name too; the date is the caller's
        let data = context
            .write_associated_file(
                b"x,y\n1,2\n",
                AssociatedFileOptions::new("messwerte.csv", "text/csv", AfRelationship::Data)
                    .with_fallback_filename(ByteString(b"messwerte.csv".to_vec()))
                    .with_mod_date(ByteString(b"D:20240305143007Z".to_vec())),
            )
            .unwrap();
        context.register_embedded_file(ByteString(b"messwerte.csv".to_vec()), data.file_spec()).unwrap();
        let source = context
            .write_associated_file(
                b"the source",
                AssociatedFileOptions::new("source.txt", "text/plain", AfRelationship::Source),
            )
            .unwrap();
        context.add_associated_file(source).unwrap();

        let root_ref = context.create_reference::<StructTreeRoot>();
        let doc_ref = context.create_reference::<StructElem>();
        let figure_ref = context.create_reference::<StructElem>();
        let page_ref = context.create_reference::<lemon_pdf::Page>();
        let mut page = Page::new();
        page.struct_parents = Some(0);
        page.add_content(&mut context, |page| {
            page.content.begin_structure_content(&Name::from("Figure"), 0)?;
            page.content.set_fill_color(lemon_pdf::content::ColorOperand::Gray(0.9))?;
            page.content.rect(lemon_pdf::Pt(10.0), lemon_pdf::Pt(10.0), lemon_pdf::Pt(20.0), lemon_pdf::Pt(20.0))?;
            page.content.fill_path()?;
            page.content.end_marked_content()?;
            Ok(())
        })
        .unwrap();
        context.add_reserved_page(page_ref, page).unwrap();
        let mut figure = StructElem::new(StructType::Figure, StructParent::Elem(doc_ref));
        figure.pg = Some(page_ref);
        figure.k.push(StructKid::Mcid(0));
        figure.alt = Some(TextString("A chart".to_owned()));
        figure.af.push(data);
        context.write_reserved_object(figure_ref, figure).unwrap();
        let mut doc = StructElem::new(StructType::Document, StructParent::Root(root_ref));
        doc.k.push(StructKid::Elem(figure_ref));
        context.write_reserved_object(doc_ref, doc).unwrap();
        let mut parent_tree = NumberTree::default();
        parent_tree.nums.insert(0, ParentTreeEntry::Page(vec![Some(figure_ref)]));
        let root = StructTreeRoot::new(vec![doc_ref], parent_tree, 1);
        context.write_reserved_object(root_ref, root).unwrap();
        context.set_struct_tree_root(root_ref);
        context.set_marked(true);
        context.finish().unwrap();
    }
    let path = dir().join("af_3a.pdf");
    std::fs::write(&path, &bytes).unwrap();
    let verdicts = verapdf::validate(&lib, "3a", std::slice::from_ref(&path));
    assert!(verdicts[0].passed, "PDF/A-3a: {:?}\nfile: {}", verdicts[0].failures, path.display());
}

/// The content of a transparency group that belongs to the structure: a paragraph with text on the
/// page and in the form, which has a key of its own in the parent tree.
#[test]
fn a_tagged_form_conforms() {
    use lemon_pdf::conformance::standard::Pdfua1;
    use lemon_pdf::conformance::{OutputProfile, V17};
    use lemon_pdf::form::TransparencyGroup;
    use lemon_pdf::image::ColorSpace;
    use lemon_pdf::metadata::DocumentMetadata;
    use lemon_pdf::object::{Name, TextString};
    use lemon_pdf::structure_tree::{
        MarkedContentReference, NumberTree, ParentTreeEntry, StructElem, StructKid, StructParent, StructTreeRoot, StructType,
    };
    use lemon_pdf::content::PageContext;
    use lemon_pdf::{Page, Pt};

    fn square(context: &mut PageContext<'_, '_>, x: f64) -> std::io::Result<()> {
        context.content.begin_structure_content(&Name::from("Figure"), 0)?;
        context.content.rect(Pt(x), Pt(10.0), Pt(20.0), Pt(20.0))?;
        context.content.fill_path()?;
        context.content.end_marked_content()
    }

    let mut bytes = Vec::new();
    {
        let mut context = OutputProfile::<V17, Pdfua1>::new().build(&mut bytes);
        context
            .set_document_metadata(&DocumentMetadata { title: "Squares".into(), languages: vec!["en".to_owned()], ..Default::default() })
            .unwrap();
        context.set_lang("en");
        context.set_display_doc_title(true);
        let root_ref = context.create_reference::<StructTreeRoot>();
        let doc_ref = context.create_reference::<StructElem>();
        let figure_ref = context.create_reference::<StructElem>();
        let page_ref = context.create_reference::<Page>();
        let bbox = [Pt(0.0), Pt(0.0), Pt(100.0), Pt(100.0)];
        let group = TransparencyGroup::new(ColorSpace::DeviceRGB);
        let form = context.write_tagged_form(bbox, Some(group), 1, |form| square(form, 40.0)).unwrap();
        let mut page = Page::new();
        page.struct_parents = Some(0);
        page.add_content(&mut context, |page| {
            square(page, 10.0)?;
            let key = page.resources.add_xobject(form);
            page.content.paint_xobject(&key)
        })
        .unwrap();
        context.add_reserved_page(page_ref, page).unwrap();
        let mut figure = StructElem::new(StructType::Figure, StructParent::Elem(doc_ref));
        figure.pg = Some(page_ref);
        figure.alt = Some(TextString("Two squares".to_owned()));
        figure.k = vec![
            StructKid::Mcid(0),
            StructKid::MarkedContent(MarkedContentReference { pg: None, stm: Some(form), mcid: 0 }),
        ];
        context.write_reserved_object(figure_ref, figure).unwrap();
        let mut doc = StructElem::new(StructType::Document, StructParent::Root(root_ref));
        doc.k.push(StructKid::Elem(figure_ref));
        context.write_reserved_object(doc_ref, doc).unwrap();
        let mut parent_tree = NumberTree::default();
        parent_tree.nums.insert(0, ParentTreeEntry::Page(vec![Some(figure_ref)]));
        parent_tree.nums.insert(1, ParentTreeEntry::Page(vec![Some(figure_ref)]));
        context.write_reserved_object(root_ref, StructTreeRoot::new(vec![doc_ref], parent_tree, 2)).unwrap();
        context.set_struct_tree_root(root_ref);
        context.set_marked(true);
        context.finish().unwrap();
    }
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("/StructParents 1") && text.contains("/Stm "));

    let Some(lib) = verapdf::lib() else {
        eprintln!("skipped: VERAPDF_LIB is not set (see tools/fetch_verapdf.sh)");
        return;
    };
    let path = dir().join("tagged_form.pdf");
    std::fs::write(&path, &bytes).unwrap();
    let verdicts = verapdf::validate(&lib, "ua1", std::slice::from_ref(&path));
    assert!(verdicts[0].passed, "PDF/UA-1: {:?}\nfile: {}", verdicts[0].failures, path.display());
}
