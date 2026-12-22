//! A PDF/A-3b file with the metadata of a scientific article: Dublin Core, the journal, the ORCID iD
//! of an author and dates of different precision.
//!
//! PDF has no one vocabulary for articles. The namespaces here are what publishers write: PRISM Basic
//! Metadata, the Journal Article Versions of NISO (`AM` is an accepted manuscript, `VoR` the version of
//! record), the NISO Access and License Indicators, and for ORCID iDs the schema of Springer Nature. The document information dictionary is derived from it.

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;

use lemon_pdf::conformance::{standard::Pdfa3b, OutputProfile, V17};
use lemon_pdf::metadata::{DocumentMetadata, LocalizedText, XmpSchema, XmpStruct, XmpValue};
use lemon_pdf::output_intent::{OutputIntentDesc, OutputIntentSubtype};
use lemon_pdf::Page;

fn main() -> Result<(), Box<dyn Error>> {
    let text = |text: &str| XmpValue::Text(text.into());
    let uri = |uri: &str| XmpValue::Uri(uri.into());

    let prism = XmpSchema::new("http://prismstandard.org/namespaces/basic/3.0/", "prism", "PRISM Basic Metadata")
        .with("doi", text("10.1234/example.5"), "Digital Object Identifier of the article")
        .with("url", uri("https://doi.org/10.1234/example.5"), "URL of the article")
        .with("aggregationType", text("journal"), "Type of the publication")
        .with("publicationName", text("Journal of Examples"), "Title of the publication")
        .with("volume", text("7"), "Volume of the publication")
        .with("number", text("2"), "Issue in the volume")
        .with("startingPage", text("12"), "First page of the article")
        .with("endingPage", text("19"), "Last page of the article");
    let version = XmpSchema::new("http://www.niso.org/schemas/jav/1.0/", "jav", "NISO Journal Article Versions")
        .with("journal_article_version", text("AM"), "Version of the article");
    let ali = "http://www.niso.org/schemas/ali/1.0/";
    let license = XmpStruct::new("LicenseRef", ali, "ali", "A licence")
        .with("uri", uri("https://creativecommons.org/licenses/by/4.0/"), "URL of the licence");
    let licenses = XmpSchema::new(ali, "ali", "NISO Access and License Indicators")
        .with("license_ref", XmpValue::Bag(vec![XmpValue::Struct(license)]), "Licences of the article");
    let author = XmpStruct::new(
        "AuthorInformation",
        "http://springernature.com/ns/xmpExtensions/2.0/authorInfo/",
        "author",
        "Name and ORCID iD of an author",
    )
    .with("name", text("Josiah Carberry"), "Name of the author")
    .with("orcid", uri("https://orcid.org/0000-0002-1825-0097"), "ORCID iD of the author");
    let authors = XmpSchema::new("http://springernature.com/ns/xmpExtensions/2.0/", "sn", "Springer Nature XMP extensions")
        .with("authorInfo", XmpValue::Bag(vec![XmpValue::Struct(author)]), "Authors with an ORCID iD");

    let metadata = DocumentMetadata {
        title: LocalizedText::new("Theory of Heat").with("en", "Theory of Heat").with("de", "Theorie der Wärme"),
        description: "An example of document metadata".into(),
        rights: "CC BY 4.0".into(),
        authors: vec!["Josiah Carberry".into(), "Alex Example".into()],
        publishers: vec!["Example University".into()],
        keywords: vec!["entropy".into(), "free energy".into()],
        languages: vec!["en".into()],
        types: vec!["Text".into()],
        // when the work was published: only the day is known
        dates: vec!["2020-06-15".parse()?],
        // when the file was made: the program says so, the writer does not read the clock
        creation_date: Some("2024-03-05T14:30:07+01:00".parse()?),
        modification_date: Some("2024-03-05T14:30:07+01:00".parse()?),
        producer: Some("lemon_pdf".into()),
        primary_identifier: Some("doi:10.1234/example.5".into()),
        extensions: vec![prism, version, licenses, authors],
        ..Default::default()
    };

    let mut context = OutputProfile::<V17, Pdfa3b>::recommended().build(BufWriter::new(File::create("metadata.pdf")?));
    context.set_document_metadata(&metadata)?;
    context.set_lang("en");
    context.add_output_intent(OutputIntentDesc {
        subtype: OutputIntentSubtype::PdfA,
        output_condition_identifier: "sRGB IEC61966-2.1".to_owned(),
        info: None,
        profile: lemon_pdf::icc::srgb_profile(),
        components: 3,
    })?;
    context.add_page(Page::new())?;
    context.finish()?;
    Ok(())
}
