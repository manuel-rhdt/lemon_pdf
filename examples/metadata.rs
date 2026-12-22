//! A PDF/A-3b file with the metadata of a scientific article: Dublin Core, the journal, the ORCID iD
//! of an author, dates of different precision, and the funding as a schema of its own. The document information dictionary is derived from it.

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;

use lemon_pdf::conformance::{standard::Pdfa3b, OutputProfile, V17};
use lemon_pdf::article::{Article, ArticleVersion};
use lemon_pdf::metadata::{Author, DocumentMetadata, LocalizedText, XmpSchema, XmpStruct, XmpValue};
use lemon_pdf::output_intent::{OutputIntentDesc, OutputIntentSubtype};
use lemon_pdf::Page;

fn main() -> Result<(), Box<dyn Error>> {
    // there is no common vocabulary for funding in PDF, so this one is made up
    let funding = "https://example.com/ns/funding/";
    let grant = XmpStruct::new("Grant", funding, "funding", "A grant")
        .with("funder", XmpValue::Text("Example Foundation".into()), "The name of the funder")
        .with("number", XmpValue::Text("EX-42".into()), "The number of the grant");
    let metadata = DocumentMetadata {
        title: LocalizedText::new("Theory of Heat").with("en", "Theory of Heat").with("de", "Theorie der Wärme"),
        description: "An example of document metadata".into(),
        rights: "CC BY 4.0".into(),
        authors: vec![Author::new("Josiah Carberry").with_orcid("0000-0002-1825-0097"), "Alex Example".into()],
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
        article: Some(Article {
            doi: Some("10.1234/example.5".into()),
            publication_name: Some("Journal of Examples".into()),
            publication_type: Some("journal".into()),
            volume: Some("7".into()),
            issue: Some("2".into()),
            first_page: Some("12".into()),
            last_page: Some("19".into()),
            version: Some(ArticleVersion::AcceptedManuscript),
            licenses: vec!["https://creativecommons.org/licenses/by/4.0/".into()],
            ..Default::default()
        }),
        extensions: vec![XmpSchema::new(funding, "funding", "Funding of the work").with(
            "grants",
            XmpValue::Bag(vec![XmpValue::Struct(grant)]),
            "The grants",
        )],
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
