//! The metadata of a document, read back from the file: the information dictionary with `lopdf`,
//! the XMP packet with an XML parser (`roxmltree`).

use lemon_pdf::conformance::standard::{Pdfa1b, Pdfa2b, Pdfa3b, Pdfa4, Pdfua2};
use lemon_pdf::conformance::{NoStandard, OutputProfile, V14, V17, V20};
use lemon_pdf::article::{Article, ArticleVersion};
use lemon_pdf::metadata::{
    Author, DocumentMetadata, Identifier, LocalizedText, MetadataError, XmpCategory, XmpProperty, XmpSchema, XmpStruct, XmpValue,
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
        .map(|(key, value)| (String::from_utf8(key.clone()).unwrap(), lopdf::decode_text_string(value).unwrap()))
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
        article: None,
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
        ("CreationDate", "D:20240305143007+01'00"),
        ("ModDate", "D:20240306"),
    ];
    let map = |entries: &[(&str, &str)]| entries.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect::<BTreeMap<_, _>>();
    assert_eq!(info, map(&expected));
    // PDF 2.0 deprecates all but the dates
    let (info, _) = read(&write!(V20, NoStandard, |context| context.set_document_metadata(&full())).unwrap());
    assert_eq!(info, map(&expected[6..]));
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
    assert_eq!(texts(PDFA_SCHEMA, "schema"), ["An <example>"]);
    assert_eq!(texts(PDFA_SCHEMA, "namespaceURI"), [EXAMPLE]);
    assert_eq!(texts(PDFA_PROPERTY, "name"), ["grant", "pages", "reviews", "abstract"]);
    assert_eq!(texts(PDFA_PROPERTY, "valueType"), ["Text", "Integer", "seq Date", "Lang Alt"]);
    assert_eq!(texts(PDFA_PROPERTY, "category"), ["external", "internal", "external", "external"]);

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

const PRISM: &str = "http://prismstandard.org/namespaces/basic/3.0/";
const ALI: &str = "http://www.niso.org/schemas/ali/1.0/";
const SN: &str = "http://springernature.com/ns/xmpExtensions/2.0/";
const SN_AUTHOR: &str = "http://springernature.com/ns/xmpExtensions/2.0/authorInfo/";
const PDFA_TYPE: &str = "http://www.aiim.org/pdfa/ns/type#";
const PDFA_FIELD: &str = "http://www.aiim.org/pdfa/ns/field#";

fn article() -> DocumentMetadata {
    DocumentMetadata {
        authors: vec![Author::new("Josiah Carberry").with_orcid("0000-0002-1825-0097"), "Ann Example".into()],
        article: Some(Article {
            doi: Some("10.1234/example.5".into()),
            publication_name: Some("Journal of Examples".into()),
            issn: Some("0031-899X".into()),
            first_page: Some("12".into()),
            last_page: Some("19".into()),
            cover_date: Some("2020-06".parse().unwrap()),
            version: Some(ArticleVersion::AcceptedManuscript),
            licenses: vec!["https://example.com/l".into()],
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn an_article_has_the_properties_of_publishers() {
    let (info, xml) = read(&write!(V17, Pdfa3b, |context| context.set_document_metadata(&article())).unwrap());
    for (name, text) in [
        ("doi", "10.1234/example.5"),
        ("url", "https://doi.org/10.1234/example.5"),
        ("publicationName", "Journal of Examples"),
        ("issn", "0031-899X"),
        ("startingPage", "12"),
        ("endingPage", "19"),
        ("pageRange", "12-19"),
        ("coverDate", "2020-06"),
    ] {
        assert_eq!(property(&xml, PRISM, name), Some((String::new(), vec![text.to_owned()])), "{name}");
    }
    assert_eq!(property(&xml, PRISM, "volume"), None);
    assert_eq!(property(&xml, "http://www.niso.org/schemas/jav/1.0/", "journal_article_version").unwrap().1, ["AM"]);
    assert_eq!(property(&xml, DC, "identifier").unwrap().1, ["doi:10.1234/example.5"]);
    // the names stay a plain list; only the author with an iD is in the other one
    assert_eq!(property(&xml, DC, "creator").unwrap().1, ["Josiah Carberry", "Ann Example"]);
    assert_eq!(info["Author"], "Josiah Carberry, Ann Example");
    let document = roxmltree::Document::parse(&xml).unwrap();
    let find = |namespace: &str, name: &str| document.descendants().filter(|node| node.has_tag_name((namespace, name))).collect::<Vec<_>>();
    assert_eq!(find(SN, "authorInfo").len(), 1);
    assert_eq!(find(SN_AUTHOR, "name").iter().map(|node| node.text().unwrap()).collect::<Vec<_>>(), ["Josiah Carberry"]);
    assert_eq!(find(SN_AUTHOR, "orcid")[0].text(), Some("https://orcid.org/0000-0002-1825-0097"));
    assert_eq!(find(ALI, "uri")[0].text(), Some("https://example.com/l"));
    assert!(find(ALI, "uri")[0].ancestors().any(|node| node.has_tag_name((ALI, "license_ref"))));
    // the types of both structures are described for PDF/A
    let types: Vec<_> = find(PDFA_TYPE, "type").iter().map(|node| node.text().unwrap()).collect();
    assert_eq!(types, ["LicenseRef", "AuthorInformation"]);
    assert_eq!(find(PDFA_FIELD, "name").iter().map(|node| node.text().unwrap()).collect::<Vec<_>>(), ["uri", "name", "orcid"]);

    // an identifier of the caller is kept, and so are more properties of PRISM
    let metadata = DocumentMetadata {
        primary_identifier: Some("urn:x".into()),
        extensions: vec![XmpSchema::new(PRISM, "prism", "PRISM").with("section", XmpValue::Text("Letters".into()), "Section")],
        ..article()
    };
    let (_, xml) = read(&write!(V17, Pdfa3b, |context| context.set_document_metadata(&metadata)).unwrap());
    assert_eq!(property(&xml, DC, "identifier").unwrap().1, ["urn:x"]);
    assert_eq!(property(&xml, PRISM, "section").unwrap().1, ["Letters"]);
    assert_eq!(property(&xml, PRISM, "doi").unwrap().1, ["10.1234/example.5"]);
}

#[test]
fn bad_articles_are_refused() {
    let refused = |metadata: DocumentMetadata| error(write!(V17, NoStandard, |context| context.set_document_metadata(&metadata)));
    let with = |article: Article| refused(DocumentMetadata { article: Some(article), ..Default::default() });
    let doi = "https://doi.org/10.1234/x";
    assert_eq!(with(Article { doi: Some(doi.into()), ..Default::default() }), MetadataError::InvalidIdentifier("DOI", doi.into()));
    let issn = "0031-8999";
    assert_eq!(with(Article { eissn: Some(issn.into()), ..Default::default() }), MetadataError::InvalidIdentifier("ISSN", issn.into()));
    let authors = vec![Author::new("A").with_orcid("0000-0002-1825-0098")];
    assert!(matches!(refused(DocumentMetadata { authors, ..Default::default() }), MetadataError::InvalidIdentifier("ORCID iD", _)));
    // the caller cannot say something else about a property that the article has
    let extensions = vec![XmpSchema::new(PRISM, "prism", "").with("doi", XmpValue::Text("10.1/y".into()), "")];
    assert_eq!(refused(DocumentMetadata { extensions, ..article() }), MetadataError::Duplicate("prism:doi".into()));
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
