//! PDF 2.0 output, embedded files, associated file and namespace-aware structure trees
//! (issue #17). The documents are built in memory and read back with `lopdf`, which is
//! independent of the writer's serialization.

mod common;

use lemon_pdf::annotation::Destination;
use lemon_pdf::conformance::standard::{Pdfa1b, Pdfa3b, Pdfa4, Pdfa4f};
use lemon_pdf::conformance::{ConformanceError, Feature, OutputProfile, PdfVersion, V17, V20};
use lemon_pdf::file_spec::{AfRelationship, AssociatedFileOptions, EmbeddedFileDict};
use lemon_pdf::object::{ByteString, IndirectReference, Name, TextString};
use lemon_pdf::pagetree::Page;
use lemon_pdf::structure_tree::{
    AttributeObject, AttributeValue, Namespace, NamespaceRoleTarget, NumberTree, ParentTreeEntry, StructElem,
    StructKid, StructParent, StructTreeRoot, StructType,
};
use lemon_pdf::{DocumentContext, Pt};

fn conformance_error(error: &std::io::Error) -> Option<ConformanceError> {
    error.get_ref()?.downcast_ref::<ConformanceError>().cloned()
}

fn decoded_stream(document: &lopdf::Document, object: &lopdf::Object) -> Vec<u8> {
    let id = object.as_reference().expect("a reference to a stream");
    let stream = document.get_object(id).unwrap().as_stream().unwrap();
    stream.decompressed_content().unwrap_or_else(|_| stream.content.clone())
}

fn text(object: &lopdf::Object) -> String {
    lopdf::decode_text_string(object).unwrap()
}

// ---- documents ----

/// Builds a V20 document with the given fill, with or without object streams, and loads it
/// again.
fn build_v20(object_streams: bool, fill: impl FnOnce(&mut DocumentContext<'_>)) -> (Vec<u8>, lopdf::Document) {
    let profile = OutputProfile::<V20>::new().enable_compression();
    let profile = if object_streams { profile.enable_object_streams() } else { profile };
    let mut bytes = Vec::new();
    {
        let mut context = profile.build(&mut bytes);
        fill(&mut context);
        context.finish().unwrap();
    }
    assert!(bytes.starts_with(b"%PDF-2.0\n"), "{:?}", String::from_utf8_lossy(&bytes[..16]));
    let document = lopdf::Document::load_mem(&bytes).expect("an independent reader loads the file");
    (bytes, document)
}

/// A page with one marked-content sequence `mcid` drawn as a rectangle.
fn marked_page(context: &mut DocumentContext<'_>, tag: &str, mcid: i64, struct_parents: i64) -> IndirectReference<Page> {
    let page_ref = context.create_reference();
    let mut page = Page::new();
    page.struct_parents = Some(struct_parents);
    page.add_content(context, |page| {
        page.content.begin_structure_content(&Name::from(tag.to_owned()), mcid)?;
        page.content.set_fill_color(lemon_pdf::content::ColorOperand::Gray(0.2))?;
        page.content.rect(Pt(10.0), Pt(10.0), Pt(50.0), Pt(20.0))?;
        page.content.fill_path()?;
        page.content.end_marked_content()?;
        Ok(())
    })
    .unwrap();
    context.add_reserved_page(page_ref, page).unwrap();
    page_ref
}

/// Fixture 1: a tagged V20 document with one `Formula` that has a MathML associated file; the
/// file is recovered through `/AF` of the element, with its MIME type, Unicode name and
/// relationship.
#[test]
fn a_formula_with_mathml_associated_file_round_trips() {
    let mathml = b"<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mi>x</mi></math>";
    for object_streams in [false, true] {
        let (_, document) = build_v20(object_streams, |context| {
            let root_ref = context.create_reference::<StructTreeRoot>();
            let doc_ref = context.create_reference::<StructElem>();
            let formula_ref = context.create_reference::<StructElem>();

            let file = context
                .write_associated_file(
                    mathml,
                    AssociatedFileOptions::new(
                        "formula-001.mml",
                        "application/mathml+xml",
                        AfRelationship::Supplement,
                    ),
                )
                .unwrap();

            let page_ref = marked_page(context, "Formula", 0, 0);

            let mut formula = StructElem::new(StructType::Formula, StructParent::Elem(doc_ref));
            formula.pg = Some(page_ref);
            formula.k.push(StructKid::Mcid(0));
            formula.alt = Some(TextString("x".to_owned()));
            formula.af.push(file);
            context.write_reserved_object(formula_ref, formula).unwrap();

            let mut root_elem = StructElem::new(StructType::Document, StructParent::Root(root_ref));
            root_elem.k.push(StructKid::Elem(formula_ref));
            context.write_reserved_object(doc_ref, root_elem).unwrap();

            let mut parent_tree = NumberTree::default();
            parent_tree.nums.insert(0, ParentTreeEntry::Page(vec![Some(formula_ref)]));
            let root = StructTreeRoot::new(vec![doc_ref], parent_tree, 1);
            context.write_reserved_object(root_ref, root).unwrap();
            context.set_struct_tree_root(root_ref);
            context.set_marked(true);
        });

        let catalog = document.catalog().unwrap();
        let root_ref = catalog.get(b"StructTreeRoot").unwrap().as_reference().unwrap();
        let root = document.get_dictionary(root_ref).unwrap();
        let document_elem = root.get(b"K").unwrap().as_array().unwrap()[0]
            .as_reference()
            .unwrap();
        let document_elem = document.get_dictionary(document_elem).unwrap();
        let formula_ref = document_elem.get(b"K").unwrap().as_array().unwrap()[0]
            .as_reference()
            .unwrap();
        let formula = document.get_dictionary(formula_ref).unwrap();
        assert_eq!(formula.get(b"S").unwrap().as_name().unwrap(), b"Formula");

        let af = formula.get(b"AF").unwrap().as_array().unwrap();
        assert_eq!(af.len(), 1);
        let spec = document.get_dictionary(af[0].as_reference().unwrap()).unwrap();
        assert_eq!(spec.get(b"Type").unwrap().as_name().unwrap(), b"Filespec");
        assert_eq!(spec.get(b"F").unwrap().as_str().unwrap(), b"formula-001.mml");
        assert_eq!(text(spec.get(b"UF").unwrap()), "formula-001.mml");
        assert_eq!(spec.get(b"AFRelationship").unwrap().as_name().unwrap(), b"Supplement");
        let ef = spec.get(b"EF").unwrap().as_dict().unwrap();
        let stream_obj = ef.get(b"F").unwrap();
        let stream = document.get_object(stream_obj.as_reference().unwrap()).unwrap().as_stream().unwrap();
        assert_eq!(stream.dict.get(b"Type").unwrap().as_name().unwrap(), b"EmbeddedFile");
        assert_eq!(
            stream.dict.get(b"Subtype").unwrap().as_name().unwrap(),
            b"application/mathml+xml"
        );
        let params = stream.dict.get(b"Params").unwrap().as_dict().unwrap();
        assert_eq!(params.get(b"Size").unwrap().as_i64().unwrap(), mathml.len() as i64);
        assert_eq!(
            params.get(b"CheckSum").unwrap().as_str().unwrap(),
            lemon_pdf::file_spec::md5(mathml).as_slice()
        );
        // `/EF /UF` is the same stream as `/EF /F`
        assert_eq!(ef.get(b"UF").unwrap().as_reference().unwrap(), stream_obj.as_reference().unwrap());
        assert_eq!(decoded_stream(&document, stream_obj), mathml);

        // the document has no attachment list: nothing put it in the name tree
        assert!(!catalog.has(b"Names"));
    }
}

/// Fixture 2: two figures with different datasets, a document-level source attachment and
/// named destinations; the name trees coexist, references are shared and duplicate names are
/// refused.
#[test]
fn associated_files_of_figures_and_a_document_coexist_with_destinations() {
    let csv_a = b"x,y\n1,2\n";
    let csv_b = b"x,y\n3,4\n";
    let source = b"\\documentclass{article}";
    for object_streams in [false, true] {
        let mut name_error = None;
        let (_, document) = build_v20(object_streams, |context| {
            let root_ref = context.create_reference::<StructTreeRoot>();
            let doc_ref = context.create_reference::<StructElem>();
            let fig_a_ref = context.create_reference::<StructElem>();
            let fig_b_ref = context.create_reference::<StructElem>();

            // the named destinations first: registering files afterwards has to keep them
            let page_ref = context.create_reference();
            let at = Destination::new(page_ref, (Pt(0.0), Pt(0.0)));
            context.set_named_destinations(vec![(b"fig-a".to_vec(), at.clone()), (b"fig-b".to_vec(), at)]);

            let data_a = context
                .write_associated_file(
                    csv_a,
                    AssociatedFileOptions::new("a.csv", "text/csv", AfRelationship::Data)
                        .with_description("The data of figure A"),
                )
                .unwrap();
            let data_b = context
                .write_associated_file(csv_b, AssociatedFileOptions::new("b.csv", "text/csv", AfRelationship::Data))
                .unwrap();
            // the same file specification is associated with the element and registered
            let source_file = context
                .write_associated_file(
                    source,
                    AssociatedFileOptions::new("source.tex", "application/x-tex", AfRelationship::Source)
                        .with_fallback_filename(ByteString(b"source.tex".to_vec())),
                )
                .unwrap();
            context.add_associated_file(source_file).unwrap();
            context
                .register_embedded_file(ByteString(b"source.tex".to_vec()), source_file.file_spec())
                .unwrap();
            context
                .register_embedded_file(ByteString(b"a.csv".to_vec()), data_a.file_spec())
                .unwrap();
            // the same file under the same name again is fine
            context
                .register_embedded_file(ByteString(b"a.csv".to_vec()), data_a.file_spec())
                .unwrap();
            // a different file under the same name is not
            name_error = Some(
                context
                    .register_embedded_file(ByteString(b"a.csv".to_vec()), data_b.file_spec())
                    .unwrap_err(),
            );

            // figure A is marked in the content of the page; figure B reuses the same page and
            // is on marked content 1
            let page = Page::new();
            let mut page = page;
            page.struct_parents = Some(0);
            page.add_content(context, |page| {
                for (tag, mcid) in [("Figure", 0), ("Figure", 1)] {
                    page.content.begin_structure_content(&Name::from(tag.to_owned()), mcid)?;
                    page.content.set_fill_color(lemon_pdf::content::ColorOperand::Gray(0.5))?;
                    page.content.rect(Pt(10.0), Pt(10.0), Pt(50.0), Pt(20.0))?;
                    page.content.fill_path()?;
                    page.content.end_marked_content()?;
                }
                Ok(())
            })
            .unwrap();
            context.add_reserved_page(page_ref, page).unwrap();

            let mut fig_a = StructElem::new(StructType::Figure, StructParent::Elem(doc_ref));
            fig_a.pg = Some(page_ref);
            fig_a.k.push(StructKid::Mcid(0));
            fig_a.af.push(data_a);
            context.write_reserved_object(fig_a_ref, fig_a).unwrap();

            let mut fig_b = StructElem::new(StructType::Figure, StructParent::Elem(doc_ref));
            fig_b.pg = Some(page_ref);
            fig_b.k.push(StructKid::Mcid(1));
            fig_b.af.push(data_b);
            context.write_reserved_object(fig_b_ref, fig_b).unwrap();

            let mut root_elem = StructElem::new(StructType::Document, StructParent::Root(root_ref));
            root_elem.k.push(StructKid::Elem(fig_a_ref));
            root_elem.k.push(StructKid::Elem(fig_b_ref));
            context.write_reserved_object(doc_ref, root_elem).unwrap();

            let mut parent_tree = NumberTree::default();
            parent_tree.nums.insert(
                0,
                ParentTreeEntry::Page(vec![Some(fig_a_ref), Some(fig_b_ref)]),
            );
            let root = StructTreeRoot::new(vec![doc_ref], parent_tree, 1);
            context.write_reserved_object(root_ref, root).unwrap();
            context.set_struct_tree_root(root_ref);
            context.set_marked(true);
        });

        assert_eq!(
            name_error.unwrap().kind(),
            std::io::ErrorKind::InvalidInput,
            "a duplicate name with another file is an error"
        );

        let catalog = document.catalog().unwrap();
        let names = document.dereference(catalog.get(b"Names").unwrap()).unwrap().1.as_dict().unwrap();
        // the three names are in the tree, sorted; the destinations survived
        let files = document.dereference(names.get(b"EmbeddedFiles").unwrap()).unwrap().1;
        let entries = files.as_dict().unwrap().get(b"Names").unwrap().as_array().unwrap();
        let keys: Vec<&[u8]> = entries.chunks(2).map(|pair| pair[0].as_str().unwrap()).collect();
        assert_eq!(keys, vec![&b"a.csv"[..], b"source.tex"]);
        let dests = document.dereference(names.get(b"Dests").unwrap()).unwrap().1;
        let dest_entries = dests.as_dict().unwrap().get(b"Names").unwrap().as_array().unwrap();
        let dest_keys: Vec<&[u8]> = dest_entries.chunks(2).map(|pair| pair[0].as_str().unwrap()).collect();
        assert_eq!(dest_keys, vec![&b"fig-a"[..], b"fig-b"]);

        // the catalog-associated source is the same file specification as the one registered
        let catalog_af = catalog.get(b"AF").unwrap().as_array().unwrap();
        assert_eq!(catalog_af.len(), 1);
        assert_eq!(
            catalog_af[0].as_reference().unwrap(),
            entries[3].as_reference().unwrap(),
            "the catalog's file is the registered source.tex"
        );
        let spec = document.get_dictionary(catalog_af[0].as_reference().unwrap()).unwrap();
        assert_eq!(spec.get(b"AFRelationship").unwrap().as_name().unwrap(), b"Source");
        assert_eq!(text(spec.get(b"F").unwrap()), "source.tex");
        assert_eq!(
            decoded_stream(&document, spec.get(b"EF").unwrap().as_dict().unwrap().get(b"F").unwrap()),
            source
        );
        let a = document.get_dictionary(entries[1].as_reference().unwrap()).unwrap();
        assert_eq!(text(a.get(b"Desc").unwrap()), "The data of figure A");

        // the two figures keep their own files
        let root_ref = catalog.get(b"StructTreeRoot").unwrap().as_reference().unwrap();
        let root = document.get_dictionary(root_ref).unwrap();
        let document_elem = root.get(b"K").unwrap().as_array().unwrap()[0].as_reference().unwrap();
        let kids = document.get_dictionary(document_elem).unwrap().get(b"K").unwrap().as_array().unwrap().clone();
        let mut payloads = vec![];
        for kid in kids {
            let fig = document.get_dictionary(kid.as_reference().unwrap()).unwrap();
            let af = fig.get(b"AF").unwrap().as_array().unwrap();
            let fig_spec = document.get_dictionary(af[0].as_reference().unwrap()).unwrap();
            assert_eq!(fig_spec.get(b"AFRelationship").unwrap().as_name().unwrap(), b"Data");
            let ef = fig_spec.get(b"EF").unwrap().as_dict().unwrap();
            payloads.push(decoded_stream(&document, ef.get(b"F").unwrap()));
        }
        assert_eq!(payloads, vec![csv_a.to_vec(), csv_b.to_vec()]);
    }
}

/// Fixture 3: a native MathML namespace subtree with a fraction, token-level marked content
/// and a namespaced attribute, with multi-page marked-content references, a PDF 2.0 role, a
/// cross-namespace role map, an `IDTree` and a structure reference.
#[test]
fn a_native_mathml_subtree_with_namespaces_round_trips() {
    for object_streams in [false, true] {
        let (_, document) = build_v20(object_streams, |context| {
            let root_ref = context.create_reference::<StructTreeRoot>();
            let doc_ref = context.create_reference::<StructElem>();
            let formula_ref = context.create_reference::<StructElem>();
            let math_ref = context.create_reference::<StructElem>();
            let frac_ref = context.create_reference::<StructElem>();
            let numerator_ref = context.create_reference::<StructElem>();
            let denominator_ref = context.create_reference::<StructElem>();
            let footnote_ref = context.create_reference::<StructElem>();

            // two pages: the numerator is on the first, the denominator on the second
            let page_refs: Vec<IndirectReference<Page>> = (0..2i64)
                .map(|index| {
                    let page_ref = context.create_reference();
                    let mut page = Page::new();
                    page.struct_parents = Some(index);
                    page.add_content(context, |page| {
                        page.content.begin_structure_content(&Name::from("Span"), 0)?;
                        page.content.set_fill_color(lemon_pdf::content::ColorOperand::Gray(0.1))?;
                        page.content.rect(Pt(10.0), Pt(10.0), Pt(50.0), Pt(20.0))?;
                        page.content.fill_path()?;
                        page.content.end_marked_content()?;
                        Ok(())
                    })
                    .unwrap();
                    context.add_reserved_page(page_ref, page).unwrap();
                    page_ref
                })
                .collect();

            // a custom namespace that maps its role to a PDF 2.0 role of the PDF 2.0 namespace
            let pdf20 = context.write_namespace(Namespace::pdf20()).unwrap();
            let custom = context
                .write_namespace(
                    Namespace::new("urn:example:journal")
                        .with_role_map("emphasis", NamespaceRoleTarget::Qualified(StructType::Em, pdf20)),
                )
                .unwrap();
            let mathml = context
                .write_namespace(Namespace::mathml().with_role_map("math", NamespaceRoleTarget::Default(StructType::Formula)))
                .unwrap();

            let mut math = StructElem::new(StructType::Other(Name::from("math")), StructParent::Elem(formula_ref));
            math.ns = Some(mathml);
            math.k.push(StructKid::Elem(frac_ref));
            context.write_reserved_object(math_ref, math).unwrap();

            let mut frac =
                StructElem::new(StructType::Other(Name::from("mfrac")), StructParent::Elem(math_ref));
            frac.ns = Some(mathml);
            frac.k.push(StructKid::Elem(numerator_ref));
            frac.k.push(StructKid::Elem(denominator_ref));
            context.write_reserved_object(frac_ref, frac).unwrap();

            let mut numerator = StructElem::new(StructType::Other(Name::from("mi")), StructParent::Elem(frac_ref));
            numerator.ns = Some(mathml);
            numerator.pg = Some(page_refs[0]);
            numerator.k.push(StructKid::Mcid(0));
            numerator.alt = Some(TextString("x".to_owned()));
            context.write_reserved_object(numerator_ref, numerator).unwrap();

            // the denominator is on the other page: a marked-content reference with its page
            let mut denominator =
                StructElem::new(StructType::Other(Name::from("mn")), StructParent::Elem(frac_ref));
            denominator.ns = Some(mathml);
            denominator
                .k
                .push(StructKid::MarkedContent(lemon_pdf::structure_tree::MarkedContentReference {
                    pg: Some(page_refs[1]),
                    stm: None,
                    mcid: 0,
                }));
            let mut attributes = AttributeObject::namespaced(mathml);
            attributes
                .attributes
                .insert("lspace".to_owned(), AttributeValue::Text(TextString("2pt".to_owned())));
            denominator.a.push(attributes);
            context.write_reserved_object(denominator_ref, denominator).unwrap();

            let mut formula = StructElem::new(StructType::Formula, StructParent::Elem(doc_ref));
            formula.ns = Some(pdf20);
            formula.k.push(StructKid::Elem(math_ref));
            formula.references.push(footnote_ref);
            context.write_reserved_object(formula_ref, formula).unwrap();

            // a PDF 2.0 role (`FENote`) with a cross-namespace role map on an `Aside`
            let mut note = StructElem::new(StructType::FENote, StructParent::Elem(doc_ref));
            note.ns = Some(pdf20);
            note.k.push(StructKid::Elem(footnote_ref));
            let note_ref = context.write_object(note).unwrap();
            let mut footnote = StructElem::new(StructType::Other(Name::from("emphasis")), StructParent::Elem(note_ref));
            footnote.ns = Some(custom);
            footnote.pg = Some(page_refs[0]);
            footnote.id = Some(ByteString(b"fn1".to_vec()));
            context.write_reserved_object(footnote_ref, footnote).unwrap();

            let mut root_elem = StructElem::new(StructType::Document, StructParent::Root(root_ref));
            root_elem.k.push(StructKid::Elem(formula_ref));
            root_elem.k.push(StructKid::Elem(note_ref));
            root_elem.k.push(StructKid::Elem(footnote_ref));
            context.write_reserved_object(doc_ref, root_elem).unwrap();

            let mut parent_tree = NumberTree::default();
            parent_tree.nums.insert(0, ParentTreeEntry::Page(vec![Some(numerator_ref), Some(footnote_ref)]));
            parent_tree.nums.insert(1, ParentTreeEntry::Page(vec![Some(denominator_ref)]));
            let mut root = StructTreeRoot::new(vec![doc_ref], parent_tree, 2);
            root.namespaces = vec![pdf20, custom, mathml];
            let mut ids = lemon_pdf::structure_tree::StructureIdTree::default();
            ids.names.insert(b"fn1".to_vec(), footnote_ref);
            root.id_tree = Some(ids);
            context.write_reserved_object(root_ref, root).unwrap();
            context.set_struct_tree_root(root_ref);
            context.set_marked(true);
        });

        let catalog = document.catalog().unwrap();
        let root_ref = catalog.get(b"StructTreeRoot").unwrap().as_reference().unwrap();
        let root = document.get_dictionary(root_ref).unwrap();
        let namespaces = root.get(b"Namespaces").unwrap().as_array().unwrap();
        assert_eq!(namespaces.len(), 3);
        let ns_names: Vec<String> = namespaces
            .iter()
            .map(|reference| {
                let ns = document.get_dictionary(reference.as_reference().unwrap()).unwrap();
                assert_eq!(ns.get(b"Type").unwrap().as_name().unwrap(), b"Namespace");
                text(ns.get(b"NS").unwrap())
            })
            .collect();
        assert_eq!(
            ns_names,
            vec![
                "http://iso.org/pdf2/ssn",
                "urn:example:journal",
                "http://www.w3.org/1998/Math/MathML"
            ]
        );
        // the custom namespace maps `emphasis` to `Em` of the PDF 2.0 namespace
        let custom_ref = namespaces[1].as_reference().unwrap();
        let custom = document.get_dictionary(custom_ref).unwrap();
        let role_map = custom.get(b"RoleMapNS").unwrap().as_dict().unwrap();
        let target = role_map.get(b"emphasis").unwrap().as_array().unwrap();
        assert_eq!(target[0].as_name().unwrap(), b"Em");
        // `/Em` is a role of PDF 2.0: it needs the structure type feature, which V20 has
        assert_eq!(target[1].as_reference().unwrap(), namespaces[0].as_reference().unwrap());

        // the tree: Document > Formula > math > mfrac > mi, mn; Document > FENote > emphasis
        let document_elem = root.get(b"K").unwrap().as_array().unwrap()[0].as_reference().unwrap();
        let kids = document.get_dictionary(document_elem).unwrap().get(b"K").unwrap().as_array().unwrap();
        let formula_ref = kids[0].as_reference().unwrap();
        let formula = document.get_dictionary(formula_ref).unwrap();
        assert_eq!(formula.get(b"S").unwrap().as_name().unwrap(), b"Formula");
        let pdf20_ref = namespaces[0].as_reference().unwrap();
        let mathml_ref = namespaces[2].as_reference().unwrap();
        assert_eq!(formula.get(b"NS").unwrap().as_reference().unwrap(), pdf20_ref);
        let math_ref = formula.get(b"K").unwrap().as_array().unwrap()[0].as_reference().unwrap();
        let math = document.get_dictionary(math_ref).unwrap();
        assert_eq!(math.get(b"S").unwrap().as_name().unwrap(), b"math");
        assert_eq!(math.get(b"NS").unwrap().as_reference().unwrap(), mathml_ref);
        let frac_ref = math.get(b"K").unwrap().as_array().unwrap()[0].as_reference().unwrap();
        let frac = document.get_dictionary(frac_ref).unwrap();
        assert_eq!(frac.get(b"S").unwrap().as_name().unwrap(), b"mfrac");
        let frac_kids = frac.get(b"K").unwrap().as_array().unwrap();
        let numerator = document.get_dictionary(frac_kids[0].as_reference().unwrap()).unwrap();
        assert_eq!(numerator.get(b"S").unwrap().as_name().unwrap(), b"mi");
        let numerator_k = numerator.get(b"K").unwrap().as_array().unwrap();
        assert_eq!(numerator_k.len(), 1);
        assert_eq!(numerator_k[0].as_i64().unwrap(), 0);
        let denominator = document.get_dictionary(frac_kids[1].as_reference().unwrap()).unwrap();
        assert_eq!(denominator.get(b"S").unwrap().as_name().unwrap(), b"mn");
        let mcr = denominator.get(b"K").unwrap().as_array().unwrap()[0].as_dict().unwrap();
        assert_eq!(mcr.get(b"Type").unwrap().as_name().unwrap(), b"MCR");
        assert_eq!(mcr.get(b"MCID").unwrap().as_i64().unwrap(), 0);
        // the page of the MCR is the second page
        let pages: Vec<lopdf::ObjectId> = document.get_pages().iter().map(|(_, id)| *id).collect();
        assert_eq!(mcr.get(b"Pg").unwrap().as_reference().unwrap(), pages[1]);

        // the namespaced attribute: `/O /NSO /NS mathml /lspace (2pt)`
        let a = denominator.get(b"A").unwrap().as_array().unwrap();
        let attributes = a[0].as_dict().unwrap();
        assert_eq!(attributes.get(b"O").unwrap().as_name().unwrap(), b"NSO");
        assert_eq!(attributes.get(b"NS").unwrap().as_reference().unwrap(), mathml_ref);
        assert_eq!(text(attributes.get(b"lspace").unwrap()), "2pt");

        // the reference and the ID tree
        let referenced = formula.get(b"Ref").unwrap().as_array().unwrap();
        assert_eq!(referenced.len(), 1);
        let footnote = document.get_dictionary(referenced[0].as_reference().unwrap()).unwrap();
        assert_eq!(footnote.get(b"ID").unwrap().as_str().unwrap(), b"fn1");
        assert_eq!(footnote.get(b"NS").unwrap().as_reference().unwrap(), custom_ref);
        let id_tree = root.get(b"IDTree").unwrap().as_dict().unwrap();
        let entries = id_tree.get(b"Names").unwrap().as_array().unwrap();
        assert_eq!(entries[0].as_str().unwrap(), b"fn1");
        assert_eq!(entries[1].as_reference().unwrap(), referenced[0].as_reference().unwrap());
    }
}

// ---- feature gating ----

fn profile_v17() -> DocumentContext<'static> {
    OutputProfile::<V17>::new().build(Vec::new())
}

fn profile_v20() -> DocumentContext<'static> {
    OutputProfile::<V20>::new().build(Vec::new())
}

#[test]
fn the_new_features_need_their_version_and_standard() {
    // the ladder: PDF 2.0 is at least 1.4 to 1.7 and 2.0
    fn at_least_20<V: lemon_pdf::conformance::AtLeast20>() {}
    at_least_20::<V20>();
    assert_eq!(<V20 as lemon_pdf::conformance::PdfVersion>::VERSION, lemon_pdf::Version::Pdf2_0);
    assert_eq!(V20::VERSION.to_string(), "2.0");
    assert!(V17::VERSION < V20::VERSION);

    let v17 = profile_v17();
    let v20 = profile_v20();
    for feature in [
        Feature::AssociatedFiles,
        Feature::StructureNamespaces,
        Feature::StructureTypes2,
        Feature::StructureReferences,
        Feature::StructureDestinations,
    ] {
        assert!(!v17.allows(feature), "{feature:?} in PDF 1.7");
        assert!(v20.allows(feature), "{feature:?} in PDF 2.0");
    }
    // embedded files are ordinary files, not a PDF 2.0 feature
    assert!(v17.allows(Feature::EmbeddedFiles) && v20.allows(Feature::EmbeddedFiles));
    // PDF/A-3 has associated files with PDF 1.7; the other PDF 2.0 features it does not
    let pdfa3 = lemon_pdf::conformance::Standards { pdfa: Some(lemon_pdf::conformance::PdfALevel::Pdfa3b), ..Default::default() };
    assert!(Feature::AssociatedFiles.check(lemon_pdf::Version::Pdf1_7, pdfa3).is_ok());
    assert!(Feature::StructureNamespaces.check(lemon_pdf::Version::Pdf1_7, pdfa3).is_err());
    // and PDF/A-3 wants every embedded file associated; its relationships are five, not the
    // three that PDF 2.0 adds
    let mut pdfa3 = OutputProfile::<V17, Pdfa3b>::new().build(Vec::new());
    assert!(pdfa3.write_associated_file(b"x", AssociatedFileOptions::new("x.txt", "text/plain", AfRelationship::Unspecified)).is_ok());
    for ok in [AfRelationship::Source, AfRelationship::Data, AfRelationship::Alternative, AfRelationship::Supplement, AfRelationship::Unspecified] {
        assert!(OutputProfile::<V17, Pdfa3b>::new().build(Vec::new()).write_associated_file(b"x", AssociatedFileOptions::new(format!("{ok:?}.txt"), "text/plain", ok)).is_ok(), "{ok:?}");
    }
    for refused in [AfRelationship::EncryptedPayload, AfRelationship::FormData, AfRelationship::Schema] {
        let error = OutputProfile::<V17, Pdfa3b>::new().build(Vec::new()).write_associated_file(b"x", AssociatedFileOptions::new(format!("{refused:?}.txt"), "text/plain", refused)).unwrap_err();
        assert!(matches!(conformance_error(&error), Some(ConformanceError::Standard { feature: Feature::AfRelationshipPdf2, .. })), "{refused:?}: {error:?}");
        // and PDF 2.0 has them
        assert!(OutputProfile::<V20>::new().build(Vec::new()).write_associated_file(b"x", AssociatedFileOptions::new(format!("{refused:?}.txt"), "text/plain", refused)).is_ok());
    }
    // PDF/A-1 and -2 have no embedded files at all
    let mut pdfa1 = OutputProfile::<V17, Pdfa1b>::new().build(Vec::new());
    let error = pdfa1.write_embedded_file(EmbeddedFileDict::new("text/plain"), b"x").unwrap_err();
    assert!(conformance_error(&error).is_some());
    // an embedded file stream written directly (not through `write_embedded_file`) is refused
    // in a file that has no embedded files either
    let mut pdfa1_objects = OutputProfile::<V17, Pdfa1b>::new().build(Vec::new());
    let stream = lemon_pdf::stream::Stream::new(EmbeddedFileDict::new("text/plain"), b"x".to_vec());
    let error = pdfa1_objects.write_object(stream).unwrap_err();
    assert!(matches!(conformance_error(&error), Some(ConformanceError::Standard { feature: Feature::EmbeddedFiles, .. })));
    // PDF/A-4 has none either, PDF/A-4f has them and associated files
    let mut pdfa4 = OutputProfile::<V20, Pdfa4>::new().build(Vec::new());
    assert!(pdfa4.write_associated_file(b"x", AssociatedFileOptions::new("x.txt", "text/plain", AfRelationship::Data)).is_err());
    let mut pdfa4f = OutputProfile::<V20, Pdfa4f>::new().build(Vec::new());
    assert!(pdfa4f.write_associated_file(b"x", AssociatedFileOptions::new("x.txt", "text/plain", AfRelationship::Data)).is_ok());
}

#[test]
fn a_low_level_write_is_checked_too() {
    // a `StructElem` with `/NS`, `/AF` or `/Ref`, a namespace, an attribute object with `/NS`,
    // a file specification with a relationship and an embedded stream: all written with
    // `write_object` and `write_reserved_object`, which check the profile of the document.
    let namespace = Namespace::mathml();
    let mut v17 = profile_v17();
    // the direct write of a namespace
    assert!(v17.write_namespace(namespace.clone()).is_err());
    // a reserved object with a namespace reference (`write_reserved_object`)
    let reserved_ns = v17.create_reference();
    let attribute = AttributeObject::namespaced(reserved_ns);
    let error = v17.write_object(attribute.clone()).unwrap_err();
    assert!(matches!(conformance_error(&error), Some(ConformanceError::Version { feature: Feature::StructureNamespaces, .. })));
    // an element with a namespace, an associated file, a reference, and a PDF 2.0 role
    let parent = StructParent::Elem(v17.create_reference());
    let elem = StructElem::new(StructType::P, parent).in_namespace(reserved_ns);
    assert!(v17.write_object(elem).is_err());
    let pdf2_role = StructElem::new(StructType::Aside, parent);
    assert!(matches!(conformance_error(&v17.write_object(pdf2_role).unwrap_err()), Some(ConformanceError::Version { feature: Feature::StructureTypes2, .. })));
    let heading = StructElem::new(StructType::Hn(9), parent);
    assert!(v17.write_object(heading).is_err());
    // the structure tree root with namespaces
    let mut root_v17 = StructTreeRoot::new(vec![], NumberTree::default(), 0);
    root_v17.namespaces.push(reserved_ns);
    assert!(v17.write_object(root_v17).is_err());
    // an embedded file is fine in PDF 1.7, a relationship is not
    let stream = EmbeddedFileDict::new("text/plain");
    assert!(v17.write_embedded_file(stream.clone(), b"x").is_ok());
    let stream_ref: lemon_pdf::file_spec::EmbeddedFileRef = v17.write_embedded_file(stream, b"x").unwrap();
    let spec = lemon_pdf::file_spec::FileSpec::embedded(
        ByteString(b"a.txt".to_vec()),
        TextString("a.txt".to_owned()),
        stream_ref,
    );
    // a plain file specification is fine
    assert!(v17.write_file_spec(spec.clone()).is_ok());
    // one with a relationship is not
    assert!(v17.write_associated_file_spec(spec.with_relationship(AfRelationship::Data)).is_err());
    // a stream with the embedded file dictionary is checked as well: written through the
    // reserved object of the document
    let reserved: IndirectReference<lemon_pdf::file_spec::EmbeddedFile> = v17.create_reference();
    let stream = lemon_pdf::stream::Stream::new(EmbeddedFileDict::new("text/plain"), b"x".to_vec());
    // a stream of PDF 1.7 is fine (the dictionary is EmbeddedFile, an ordinary entry)
    let error = v17.write_reserved_object(reserved, stream);
    assert!(error.is_ok());
    // an attribute object with a namespace nested in a structure element is checked too
    let nested = StructElem {
        a: vec![AttributeObject::namespaced(reserved_ns)],
        ..StructElem::new(StructType::P, parent)
    };
    let error = v17.write_object(nested).unwrap_err();
    assert!(matches!(conformance_error(&error), Some(ConformanceError::Version { feature: Feature::StructureNamespaces, .. })));
    // the same object in an object stream (PDF 2.0? no: PDF 1.5 object streams, a V17 profile
    // with object streams): the error is the error of `write_object`, not of `finish`
    let mut v17_objects = OutputProfile::<V17>::new().enable_object_streams().build(Vec::new());
    let nested = StructElem {
        a: vec![AttributeObject::namespaced(reserved_ns)],
        ..StructElem::new(StructType::P, parent)
    };
    assert!(v17_objects.write_object(nested).is_err());
    // and PDF 2.0 allows it all
    let mut v20 = profile_v20();
    assert!(v20.write_namespace(namespace).is_ok());
    assert!(v20.write_object(attribute).is_ok());
    assert!(v20.write_object(StructElem::new(StructType::Aside, parent)).is_ok());
}

#[test]
fn a_pdf2_file_has_the_header_and_nothing_of_pdf2_in_older_ones() {
    // plain V20 output in every mode of the profile: the header is `%PDF-2.0`, the file loads,
    // and it claims no conformance (no XMP identification of PDF/A or PDF/UA); a V17 file built
    // with the same code has none of the PDF 2.0 entries
    for (object_streams, compressed) in [(false, false), (false, true), (true, true)] {
        let profile = OutputProfile::<V20>::new();
        let profile = if compressed { profile.enable_compression() } else { profile };
        let profile = if object_streams { profile.enable_object_streams() } else { profile };
        let mut bytes = Vec::new();
        {
            let mut context = profile.build(&mut bytes);
            let mut page = Page::new();
            page.add_content(&mut context, |page| page.content.rect(Pt(1.0), Pt(2.0), Pt(3.0), Pt(4.0))).unwrap();
            context.add_page(page).unwrap();
            context.finish().unwrap();
        }
        assert!(bytes.starts_with(b"%PDF-2.0"));
        // the binary comment follows the header
        assert!(bytes[9..].starts_with(b"%"));
        let document = lopdf::Document::load_mem(&bytes).unwrap();
        assert_eq!(document.get_pages().len(), 1);
        let catalog = document.catalog().unwrap();
        for key in [&b"Metadata"[..], b"AF", b"Names"] {
            assert!(!catalog.has(key), "plain V20 has /{}", String::from_utf8_lossy(key));
        }
        assert!(String::from_utf8_lossy(&bytes).contains("/ObjStm") == object_streams);
    }

    let mut older = Vec::new();
    {
        let mut context = OutputProfile::<V17>::new().build(&mut older);
        let mut page = Page::new();
        page.add_content(&mut context, |page| page.content.rect(Pt(1.0), Pt(2.0), Pt(3.0), Pt(4.0))).unwrap();
        context.add_page(page).unwrap();
        context.finish().unwrap();
    }
    assert!(older.starts_with(b"%PDF-1.7"));
    for needle in [&b"/Namespace"[..], b"/AF", b"/AFRelationship", b"/IDTree", b"/RoleMapNS", b"/NS "] {
        assert!(
            !older.windows(needle.len()).any(|window| window == needle),
            "PDF 1.7 output has {:?}",
            String::from_utf8_lossy(needle)
        );
    }
}

/// Structure destinations are next to the page destinations in an action of an outline item, in a
/// link and in the dictionary of a named destination, and lead to the element.
#[test]
fn structure_destinations_are_next_to_the_page_destinations() {
    use lemon_pdf::annotation::{Annotation, GoToAction, LinkAction, LinkAnnotation};
    use lemon_pdf::outline::OutlineItem;

    for object_streams in [false, true] {
        let (_, document) = build_v20(object_streams, |context| {
            let root_ref = context.create_reference::<StructTreeRoot>();
            let doc_ref = context.create_reference::<StructElem>();
            let heading_ref = context.create_reference::<StructElem>();
            let page_ref = marked_page(context, "H1", 0, 0);
            let destination = Destination::new(page_ref, (Pt(10.0), Pt(30.0))).with_element(heading_ref);

            // the element is written after everything that refers to it
            let mut page = Page::new();
            let action = LinkAction::GoTo(GoToAction { destination: destination.clone() });
            let link = LinkAnnotation::new([Pt(0.0), Pt(0.0), Pt(9.0), Pt(9.0)], action);
            page.add_annotation(context, Annotation::Link(link)).unwrap();
            context.add_page(page).unwrap();
            context.set_outlines(&[OutlineItem::new("Heading", destination.clone())]).unwrap();
            context.set_named_destinations(vec![(b"heading".to_vec(), destination)]);

            let mut heading = StructElem::new(StructType::H1, StructParent::Elem(doc_ref));
            heading.pg = Some(page_ref);
            heading.k.push(StructKid::Mcid(0));
            context.write_reserved_object(heading_ref, heading).unwrap();
            let mut element = StructElem::new(StructType::Document, StructParent::Root(root_ref));
            element.k.push(StructKid::Elem(heading_ref));
            context.write_reserved_object(doc_ref, element).unwrap();
            let mut parent_tree = NumberTree::default();
            parent_tree.nums.insert(0, ParentTreeEntry::Page(vec![Some(heading_ref)]));
            context.write_reserved_object(root_ref, StructTreeRoot::new(vec![doc_ref], parent_tree, 1)).unwrap();
            context.set_struct_tree_root(root_ref);
            context.set_marked(true);
        });

        let follow = |object: &lopdf::Object| document.dereference(object).unwrap().1.clone();
        let entry = |object: &lopdf::Object, key: &[u8]| follow(follow(object).as_dict().unwrap().get(key).unwrap());
        let check = |target: &lopdf::Object| {
            let page = entry(target, b"D").as_array().unwrap().clone();
            let element = entry(target, b"SD").as_array().unwrap().clone();
            assert_eq!(entry(&page[0], b"Type").as_name().unwrap(), b"Page");
            assert_eq!(entry(&element[0], b"S").as_name().unwrap(), b"H1");
            assert_eq!(page[1..], element[1..]);
        };
        let catalog = lopdf::Object::Dictionary(document.catalog().unwrap().clone());
        let item = entry(&entry(&catalog, b"Outlines"), b"First");
        assert!(item.as_dict().unwrap().get(b"Dest").is_err());
        check(&entry(&item, b"A"));
        let names = entry(&entry(&entry(&catalog, b"Names"), b"Dests"), b"Names");
        check(&follow(&names.as_array().unwrap()[1]));
        let link_page = lopdf::Object::Reference(document.get_pages()[&2]);
        check(&entry(&entry(&link_page, b"Annots").as_array().unwrap()[0], b"A"));
    }
}

#[test]
fn structure_destinations_need_pdf_2() {
    use lemon_pdf::outline::OutlineItem;

    let refused = |error: std::io::Error| {
        let error = conformance_error(&error).expect("an error of the profile");
        assert!(matches!(error, ConformanceError::Version { feature: Feature::StructureDestinations, .. }), "{error:?}");
    };
    let mut context = OutputProfile::<V17>::new().build(Vec::new());
    let page = context.create_reference();
    let destination = Destination::new(page, (Pt(0.0), Pt(0.0))).with_element(context.create_reference());
    refused(context.set_outlines(&[OutlineItem::new("Heading", destination.clone())]).unwrap_err());

    let mut context = OutputProfile::<V17>::new().build(Vec::new());
    let page = context.create_reference();
    context.add_reserved_page(page, Page::new()).unwrap();
    context.set_named_destinations(vec![(b"heading".to_vec(), Destination { page, ..destination })]);
    refused(context.finish().unwrap_err());
}
