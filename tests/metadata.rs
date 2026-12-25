//! The metadata of a document, read back from the file: the information dictionary with `lopdf`,
//! the XMP packet with an XML parser (`roxmltree`).

use lemon_pdf::conformance::standard::{Pdfa1b, Pdfa2b, Pdfa3b, Pdfa4, Pdfua2};
use lemon_pdf::conformance::{NoStandard, OutputProfile, V14, V17, V20};
use lemon_pdf::metadata::{
    DocumentMetadata, Identifier, LocalizedText, MetadataError, XmpCategory, XmpProperty, XmpSchema, XmpStruct, XmpValue,
};
use lemon_pdf::DocumentContext;
use std::collections::BTreeMap;
use std::io::Error;

const DC: &str = "http://purl.org/dc/elements/1.1/";
const PDF: &str = "http://ns.adobe.com/pdf/1.3/";
const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XMPIDQ: &str = "http://ns.adobe.com/xmp/Identifier/qual/1.0/";
const PDFA_PROPERTY: &str = "http://www.aiim.org/pdfa/ns/property#";
const PDFA_SCHEMA: &str = "http://www.aiim.org/pdfa/ns/schema#";
const EXAMPLE: &str = "https://example.com/ns/1.0/";

macro_rules! write {
    ($version:ty, $standard:ty, $build:expr) => {{
        let mut bytes = Vec::new();
        let mut context = OutputProfile::<$version, $standard>::new().build(&mut bytes);
        let build: &dyn Fn(&mut DocumentContext) -> Result<(), Error> = &$build;
        build(&mut context).and_then(|()| context.finish()).map(|()| bytes)
    }};
}

/// The entries of the information dictionary and the XMP packet.
fn read(bytes: &[u8]) -> (BTreeMap<String, String>, String) {
    let document = lopdf::Document::load_mem(bytes).unwrap();
    let info = document.trailer.get(b"Info").ok().map(|info| document.get_dictionary(info.as_reference().unwrap()).unwrap());
    let info = info
        .into_iter()
        .flatten()
        .map(|(key, value)| {
            // `Trapped` is a name, and the others are texts
            let text = match value.as_name() {
                Ok(name) => format!("/{}", String::from_utf8_lossy(name)),
                Err(_) => lopdf::decode_text_string(value).unwrap(),
            };
            (String::from_utf8(key.clone()).unwrap(), text)
        })
        .collect();
    let metadata = document.catalog().unwrap().get(b"Metadata").unwrap().as_reference().unwrap();
    let xml = &document.get_object(metadata).unwrap().as_stream().unwrap().content;
    (info, String::from_utf8(xml.clone()).unwrap())
}

/// The property as (array type, items), or ("", [text]).
fn property(xml: &str, namespace: &str, name: &str) -> Option<(String, Vec<String>)> {
    let document = roxmltree::Document::parse(xml).unwrap();
    let mut found = document.descendants().filter(|node| node.has_tag_name((namespace, name)));
    let node = found.next()?;
    assert!(found.next().is_none(), "{name} is there twice");
    let Some(array) = node.first_element_child() else {
        return Some((String::new(), vec![node.text().unwrap_or_default().to_owned()]));
    };
    assert_eq!(array.tag_name().namespace(), Some(RDF));
    let items = array.children().filter(|node| node.is_element()).map(|item| {
        assert!(item.has_tag_name((RDF, "li")));
        let text = item.text().unwrap_or_default();
        match item.attribute(("http://www.w3.org/XML/1998/namespace", "lang")) {
            Some(language) => format!("{language}={text}"),
            None => text.to_owned(),
        }
    });
    Some((array.tag_name().name().to_owned(), items.collect()))
}

fn full() -> DocumentMetadata {
    DocumentMetadata {
        title: LocalizedText::new("Heat & <Work>").with("de", "Wärme").with("ja", "熱"),
        description: LocalizedText { default: None, translations: vec![("en".into(), "About \"heat\"".into()), ("de".into(), "Über".into())] },
        rights: "CC BY 4.0".into(),
        authors: vec!["Zoë Example".into(), "Ann Example".into()],
        contributors: vec!["C".into()],
        publishers: vec!["P".into(), "Q".into()],
        keywords: vec!["entropy".into(), "free energy".into()],
        languages: vec!["en".into(), "de-DE".into()],
        primary_identifier: Some("doi:10.1234/x".into()),
        identifiers: vec![Identifier::new("urn:x"), Identifier::new("10.1234/x").with_scheme("DOI")],
        source: Some("urn:source".into()),
        relations: vec!["urn:r".into()],
        types: vec!["Text".into()],
        dates: vec!["2020".parse().unwrap(), "2020-06".parse().unwrap(), "2020-06-15".parse().unwrap()],
        creation_date: Some("2024-03-05T14:30:07+01:00".parse().unwrap()),
        modification_date: Some("2024-03-06".parse().unwrap()),
        metadata_date: Some("2024-03-07T00:00Z".parse().unwrap()),
        creator_tool: Some("Editor".into()),
        producer: Some("lemon_pdf".into()),
        trapped: Some(false),
        document_id: Some("uuid:6b0e3a52-0d5c-4b1e-9a53-0c4a2b7a3f11".into()),
        extensions: vec![],
    }
}

#[test]
fn every_property_is_in_the_packet_with_its_type() {
    let bytes = write!(V17, NoStandard, |context| context.set_document_metadata(&full())).unwrap();
    let (_, xml) = read(&bytes);
    for (namespace, name, array, items) in [
        (DC, "format", "", vec!["application/pdf"]),
        (DC, "title", "Alt", vec!["x-default=Heat & <Work>", "de=Wärme", "ja=熱"]),
        (DC, "description", "Alt", vec!["x-default=About \"heat\"", "en=About \"heat\"", "de=Über"]),
        (DC, "rights", "Alt", vec!["x-default=CC BY 4.0"]),
        (DC, "creator", "Seq", vec!["Zoë Example", "Ann Example"]),
        (DC, "contributor", "Bag", vec!["C"]),
        (DC, "publisher", "Bag", vec!["P", "Q"]),
        (DC, "subject", "Bag", vec!["entropy", "free energy"]),
        (DC, "language", "Bag", vec!["en", "de-DE"]),
        (DC, "identifier", "", vec!["doi:10.1234/x"]),
        (DC, "source", "", vec!["urn:source"]),
        (DC, "relation", "Bag", vec!["urn:r"]),
        (DC, "type", "Bag", vec!["Text"]),
        (DC, "date", "Seq", vec!["2020", "2020-06", "2020-06-15"]),
        (PDF, "Keywords", "", vec!["entropy, free energy"]),
        (PDF, "Producer", "", vec!["lemon_pdf"]),
        (PDF, "Trapped", "", vec!["False"]),
        ("http://ns.adobe.com/xap/1.0/mm/", "DocumentID", "", vec!["uuid:6b0e3a52-0d5c-4b1e-9a53-0c4a2b7a3f11"]),
        (XMP, "CreatorTool", "", vec!["Editor"]),
        (XMP, "CreateDate", "", vec!["2024-03-05T14:30:07+01:00"]),
        (XMP, "ModifyDate", "", vec!["2024-03-06"]),
        (XMP, "MetadataDate", "", vec!["2024-03-07T00:00Z"]),
    ] {
        let items = items.into_iter().map(str::to_owned).collect();
        assert_eq!(property(&xml, namespace, name), Some((array.to_owned(), items)), "{name}");
    }
    let document = roxmltree::Document::parse(&xml).unwrap();
    let scheme = document.descendants().find(|node| node.has_tag_name((XMPIDQ, "Scheme"))).unwrap();
    assert_eq!(scheme.text(), Some("DOI"));
    let value = scheme.parent().unwrap().children().find(|node| node.has_tag_name((RDF, "value"))).unwrap();
    assert_eq!(value.text(), Some("10.1234/x"));
}

#[test]
fn the_information_dictionary_says_the_same() {
    let (info, _) = read(&write!(V17, NoStandard, |context| context.set_document_metadata(&full())).unwrap());
    let expected = [
        ("Title", "Heat & <Work>"),
        ("Author", "Zoë Example, Ann Example"),
        ("Subject", "About \"heat\""),
        ("Keywords", "entropy, free energy"),
        ("Creator", "Editor"),
        ("Producer", "lemon_pdf"),
        ("Trapped", "/False"),
        ("CreationDate", "D:20240305143007+01'00"),
        ("ModDate", "D:20240306"),
    ];
    let map = |entries: &[(&str, &str)]| entries.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect::<BTreeMap<_, _>>();
    assert_eq!(info, map(&expected));
    // PDF 2.0 deprecates all but the dates
    let (info, _) = read(&write!(V20, NoStandard, |context| context.set_document_metadata(&full())).unwrap());
    assert_eq!(info, map(&expected[7..]));
    // PDF/A-4 has no dictionary
    let (info, _) = read(&write!(V20, Pdfa4, |context| context.set_document_metadata(&full())).unwrap());
    assert!(info.is_empty());
    // several authors are not equivalent to `Author` in PDF/A-1, one is
    let (info, _) = read(&write!(V14, Pdfa1b, |context| context.set_document_metadata(&full())).unwrap());
    assert!(!info.contains_key("Author") && info.contains_key("Title"));
    // nor is a date without a time or a zone, or with a fraction of a second
    assert!(info.contains_key("CreationDate") && !info.contains_key("ModDate"));
    for (text, exact) in [("2020-06-15T14:30", false), ("2020-06-15T14:30:07.5Z", false), ("2020-06-15T14:30:07.0Z", true)] {
        let metadata = DocumentMetadata { creation_date: Some(text.parse().unwrap()), ..Default::default() };
        let (info, xml) = read(&write!(V14, Pdfa1b, |context| context.set_document_metadata(&metadata)).unwrap());
        assert_eq!(info.contains_key("CreationDate"), exact, "{text}");
        assert_eq!(property(&xml, XMP, "CreateDate").unwrap().1, [text]);
    }
    let one = DocumentMetadata { authors: vec!["Ann".into()], ..full() };
    let (info, _) = read(&write!(V14, Pdfa1b, |context| context.set_document_metadata(&one)).unwrap());
    assert_eq!(info["Author"], "Ann");
}

#[test]
fn what_is_missing_is_not_written() {
    let empty = DocumentMetadata::default();
    let bytes = write!(V17, NoStandard, |context| context.set_document_metadata(&empty)).unwrap();
    let (info, xml) = read(&bytes);
    assert!(info.is_empty());
    let document = roxmltree::Document::parse(&xml).unwrap();
    let description = document.descendants().find(|node| node.has_tag_name((RDF, "Description"))).unwrap();
    let names: Vec<_> = description.children().filter(|node| node.is_element()).map(|node| node.tag_name().name()).collect();
    assert_eq!(names, ["format"]);
}

#[test]
fn characters_survive_in_both() {
    let text = "a\r\nb\rc\t\u{1}\u{FFFE}𝄞 ]]> '\"";
    let clean = "a\r\nb\rc\t𝄞 ]]> '\"";
    let metadata = DocumentMetadata { title: text.into(), ..Default::default() };
    let (info, xml) = read(&write!(V17, NoStandard, |context| context.set_document_metadata(&metadata)).unwrap());
    assert_eq!(info["Title"], clean);
    assert_eq!(property(&xml, DC, "title").unwrap().1, [format!("x-default={clean}")]);
}

#[test]
fn the_output_is_deterministic_and_the_last_metadata_counts() {
    let first = write!(V17, NoStandard, |context| context.set_document_metadata(&full())).unwrap();
    let second = write!(V17, NoStandard, |context| {
        context.set_document_metadata(&DocumentMetadata { title: "Draft".into(), ..Default::default() })?;
        context.set_document_metadata(&full())
    })
    .unwrap();
    assert!(first == second);
}

fn error(result: Result<Vec<u8>, Error>) -> MetadataError {
    let error = result.unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    error.get_ref().and_then(|error| error.downcast_ref::<MetadataError>()).expect("a MetadataError").clone()
}

#[test]
#[allow(deprecated)]
fn a_packet_of_the_caller_and_typed_metadata_exclude_each_other() {
    use lemon_pdf::xmp::XmpMetadata;
    let packet = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>";
    let after = write!(V17, NoStandard, |context| {
        context.set_document_metadata(&full())?;
        context.set_metadata(packet)
    });
    assert_eq!(error(after), MetadataError::TwoPackets);
    let before = write!(V17, NoStandard, |context| {
        context.set_xmp(&XmpMetadata::default())?;
        context.set_document_metadata(&full())
    });
    assert_eq!(error(before), MetadataError::TwoPackets);
    let (_, xml) = read(&write!(V17, NoStandard, |context| {
        context.set_xmp(&XmpMetadata { title: Some("Old".into()), ..Default::default() })
    })
    .unwrap());
    assert_eq!(property(&xml, DC, "title").unwrap().1, ["x-default=Old"]);
}

fn example() -> XmpSchema {
    XmpSchema::new(EXAMPLE, "ex", "An <example>")
        .with("grant", XmpValue::Text("A & B".into()), "The grant")
        .with("pages", XmpValue::Integer(12), "The number of pages")
        .with("reviews", XmpValue::Seq(vec![XmpValue::Date("2020-01".parse().unwrap()), XmpValue::Date("2020-02".parse().unwrap())]), "The reviews")
        .with("abstract", XmpValue::Localized(LocalizedText::new("a").with("de", "b")), "The abstract")
}

#[test]
fn extensions_are_next_to_the_identification() {
    let mut schema = example();
    schema.properties[1].category = XmpCategory::Internal;
    let metadata = DocumentMetadata { extensions: vec![schema], ..full() };
    let (_, xml) = read(&write!(V17, Pdfa3b, |context| context.set_document_metadata(&metadata)).unwrap());
    assert_eq!(property(&xml, EXAMPLE, "grant").unwrap().1, ["A & B"]);
    assert_eq!(property(&xml, EXAMPLE, "pages").unwrap().1, ["12"]);
    assert_eq!(property(&xml, EXAMPLE, "reviews").unwrap(), ("Seq".into(), vec!["2020-01".into(), "2020-02".into()]));
    assert_eq!(property(&xml, EXAMPLE, "abstract").unwrap(), ("Alt".into(), vec!["x-default=a".into(), "de=b".into()]));
    assert_eq!(property(&xml, "http://www.aiim.org/pdfa/ns/id/", "part").unwrap().1, ["3"]);
    let document = roxmltree::Document::parse(&xml).unwrap();
    let texts = |namespace: &str, name: &str| -> Vec<_> {
        document.descendants().filter(|node| node.has_tag_name((namespace, name))).map(|node| node.text().unwrap()).collect()
    };
    // (`pdf:Trapped` is not in the schema that PDF/A knows, so that it is described too)
    assert_eq!(texts(PDFA_SCHEMA, "schema"), ["Adobe PDF schema", "An <example>"]);
    assert_eq!(texts(PDFA_SCHEMA, "namespaceURI"), [PDF, EXAMPLE]);
    assert_eq!(texts(PDFA_PROPERTY, "name"), ["Trapped", "grant", "pages", "reviews", "abstract"]);
    assert_eq!(texts(PDFA_PROPERTY, "valueType"), ["Text", "Text", "Integer", "seq Date", "Lang Alt"]);
    assert_eq!(texts(PDFA_PROPERTY, "category"), ["internal", "external", "internal", "external", "external"]);

    // only PDF/A describes schemas
    let (_, xml) = read(&write!(V20, Pdfua2, |context| context.set_document_metadata(&metadata)).unwrap());
    assert!(!xml.contains("pdfaSchema"));
    assert_eq!(property(&xml, "http://www.aiim.org/pdfua/ns/id/", "part").unwrap().1, ["2"]);
    assert_eq!(property(&xml, EXAMPLE, "pages").unwrap().1, ["12"]);
}

#[test]
fn bad_metadata_is_refused() {
    let refused = |metadata: DocumentMetadata| error(write!(V17, Pdfa2b, |context| context.set_document_metadata(&metadata)));
    let extension = |schemas: Vec<XmpSchema>| refused(DocumentMetadata { extensions: schemas, ..Default::default() });
    let one = |namespace: &str, prefix: &str, name: &str, value: XmpValue| extension(vec![XmpSchema::new(namespace, prefix, "").with(name, value, "")]);
    let text = || XmpValue::Text("x".into());

    for language in ["", "e n", "en_US", "x-default", "en-", "\"><x/>"] {
        let title = LocalizedText::new("a").with(language, "b");
        assert_eq!(refused(DocumentMetadata { title, ..Default::default() }), MetadataError::InvalidLanguage(language.into()));
        assert_eq!(
            refused(DocumentMetadata { languages: vec![language.into()], ..Default::default() }),
            MetadataError::InvalidLanguage(language.into())
        );
    }
    let twice = LocalizedText::default().with("de", "a").with("DE", "b");
    assert_eq!(refused(DocumentMetadata { rights: twice, ..Default::default() }), MetadataError::DuplicateLanguage("DE".into()));

    // the identification of the standards, under any prefix, and the syntax
    for namespace in ["http://www.aiim.org/pdfa/ns/id/", "http://www.aiim.org/pdfua/ns/id/", "http://pdfa.org/declarations/", RDF] {
        assert_eq!(one(namespace, "ex", "part", text()), MetadataError::Reserved(namespace.into()));
    }
    for prefix in ["pdfaid", "pdfuaid", "rdf", "dc", "xmlx", "XML"] {
        assert_eq!(one(EXAMPLE, prefix, "part", text()), MetadataError::Reserved(prefix.into()));
    }
    // properties with a field, unknown ones and wrong types
    for (namespace, name, value) in
        [(DC, "title", text()), (DC, "nonsense", text()), (PDF, "Trapped", text()), (XMP, "CreateDate", text()), (XMP, "Rating", text())]
    {
        assert!(matches!(one(namespace, "ex", name, value), MetadataError::UnsupportedProperty(_)), "{name}");
    }
    for name in ["", "1a", "a b", "a>", "é"] {
        assert_eq!(one(EXAMPLE, "ex", name, text()), MetadataError::InvalidName(name.into()));
        assert_eq!(one(EXAMPLE, name, "a", text()), MetadataError::InvalidName(name.into()));
    }
    for namespace in ["", "example", "http://a b/"] {
        assert_eq!(one(namespace, "ex", "a", text()), MetadataError::InvalidNamespace(namespace.into()));
    }
    for array in [vec![], vec![text(), XmpValue::Integer(1)], vec![XmpValue::Bag(vec![text()])]] {
        assert_eq!(one(EXAMPLE, "ex", "a", XmpValue::Bag(array)), MetadataError::InvalidValue);
    }
    assert_eq!(extension(vec![example(), example()]), MetadataError::Duplicate(EXAMPLE.into()));
    let same_prefix = XmpSchema::new("urn:other:", "ex", "").with("a", text(), "");
    assert_eq!(extension(vec![example(), same_prefix]), MetadataError::Duplicate("ex".into()));
    let mut schema = example();
    schema.properties.push(XmpProperty { name: "grant".into(), value: text(), description: String::new(), category: XmpCategory::External });
    assert_eq!(extension(vec![schema]), MetadataError::Duplicate("ex:grant".into()));

    // PDF/A-1 does not predefine `xmp:Rating`, the others do
    let rating = DocumentMetadata {
        extensions: vec![XmpSchema::new(XMP, "xmp", "").with("Rating", XmpValue::Integer(5), "")],
        ..Default::default()
    };
    assert!(write!(V17, Pdfa2b, |context| context.set_document_metadata(&rating)).is_ok());
    let old = write!(V14, Pdfa1b, |context| context.set_document_metadata(&rating));
    assert_eq!(error(old), MetadataError::UnsupportedProperty("xmp:Rating".into()));
}

const PDFA_TYPE: &str = "http://www.aiim.org/pdfa/ns/type#";
const PDFA_FIELD: &str = "http://www.aiim.org/pdfa/ns/field#";

#[test]
fn structures_are_written_and_described() {
    const FUNDER: &str = "https://example.com/ns/funder/";
    let funder = XmpStruct::new("Funder", FUNDER, "funder", "A <funder>").with("name", XmpValue::Text("A & B".into()), "The name");
    let grant = |number| XmpStruct::new("Grant", EXAMPLE, "ex", "A grant").with("number", XmpValue::Integer(number), "The number");
    let grants = vec![XmpValue::Struct(grant(1)), XmpValue::Struct(grant(2).with("funder", XmpValue::Struct(funder), "Who pays"))];
    let schema = XmpSchema::new(EXAMPLE, "ex", "Funding").with("grants", XmpValue::Seq(grants), "The grants");
    let metadata = DocumentMetadata { extensions: vec![schema], ..Default::default() };
    let (_, xml) = read(&write!(V17, Pdfa3b, |context| context.set_document_metadata(&metadata)).unwrap());
    let document = roxmltree::Document::parse(&xml).unwrap();
    let find = |namespace: &str, name: &str| document.descendants().filter(|node| node.has_tag_name((namespace, name))).collect::<Vec<_>>();
    let texts = |namespace: &str, name: &str| find(namespace, name).iter().map(|node| node.text().unwrap()).collect::<Vec<_>>();
    assert_eq!(texts(EXAMPLE, "number"), ["1", "2"]);
    assert_eq!(texts(FUNDER, "name"), ["A & B"]);
    let parents: Vec<_> = find(FUNDER, "name")[0].ancestors().skip(1).take(4).map(|node| node.tag_name().name()).collect();
    assert_eq!(parents, ["funder", "li", "Seq", "grants"]);
    // the type has the fields of both grants
    assert_eq!(texts(PDFA_PROPERTY, "valueType"), ["seq Grant"]);
    assert_eq!(texts(PDFA_TYPE, "type"), ["Grant", "Funder"]);
    assert_eq!(texts(PDFA_FIELD, "name"), ["number", "funder", "name"]);
    assert_eq!(texts(PDFA_FIELD, "valueType"), ["Integer", "Funder", "Text"]);
}

#[test]
fn structures_are_checked() {
    let grant = |namespace: &str, prefix: &str| XmpStruct::new("Grant", namespace, prefix, "A grant");
    let refused = |values: Vec<XmpStruct>| {
        let values = XmpValue::Bag(values.into_iter().map(XmpValue::Struct).collect());
        let extensions = vec![XmpSchema::new(EXAMPLE, "ex", "").with("grants", values, "")];
        let metadata = DocumentMetadata { extensions, ..Default::default() };
        error(write!(V17, NoStandard, |context| context.set_document_metadata(&metadata)))
    };
    let number = || XmpValue::Integer(1);
    assert_eq!(refused(vec![grant(EXAMPLE, "ex")]), MetadataError::InvalidValue);
    assert_eq!(refused(vec![grant(EXAMPLE, "ex").with("a", number(), "").with("a", number(), "")]), MetadataError::Duplicate("ex:a".into()));
    let text = grant(EXAMPLE, "ex").with("a", XmpValue::Text("1".into()), "");
    assert_eq!(refused(vec![grant(EXAMPLE, "ex").with("a", number(), ""), text]), MetadataError::Duplicate("Grant".into()));
    // the prefix and the namespace of the schema cannot mean something else in a structure
    assert_eq!(refused(vec![grant("urn:other:", "ex").with("a", number(), "")]), MetadataError::Duplicate("ex".into()));
    assert_eq!(refused(vec![grant(EXAMPLE, "other").with("a", number(), "")]), MetadataError::Duplicate(EXAMPLE.into()));
    assert_eq!(refused(vec![grant(RDF, "ex2").with("a", number(), "")]), MetadataError::Reserved(RDF.into()));
    let named = XmpStruct::new("text", EXAMPLE, "ex", "").with("a", number(), "");
    assert_eq!(refused(vec![named]), MetadataError::InvalidName("text".into()));
}
