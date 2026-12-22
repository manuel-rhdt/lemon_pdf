//! A PDF/A-3b file with bibliographic metadata: Dublin Core, dates of different precision and a
//! property of a schema of its own. The document information dictionary is derived from it.

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;

use lemon_pdf::conformance::{standard::Pdfa3b, OutputProfile, V17};
use lemon_pdf::metadata::{DocumentMetadata, Identifier, LocalizedText, XmpSchema, XmpValue};
use lemon_pdf::output_intent::{OutputIntentDesc, OutputIntentSubtype};
use lemon_pdf::Page;

fn main() -> Result<(), Box<dyn Error>> {
    let metadata = DocumentMetadata {
        title: LocalizedText::new("Theory of Heat").with("en", "Theory of Heat").with("de", "Theorie der Wärme"),
        description: "An example of document metadata".into(),
        rights: "CC BY 4.0".into(),
        authors: vec!["Jane Example".into(), "Alex Example".into()],
        publishers: vec!["Example University".into()],
        keywords: vec!["entropy".into(), "free energy".into()],
        languages: vec!["en".into()],
        primary_identifier: Some("doi:10.1234/example".into()),
        identifiers: vec![Identifier::new("10.1234/example").with_scheme("DOI")],
        types: vec!["Text".into()],
        // when the work was published: only the day is known
        dates: vec!["2020-06-15".parse()?],
        // when the file was made: the program says so, the writer does not read the clock
        creation_date: Some("2024-03-05T14:30:07+01:00".parse()?),
        modification_date: Some("2024-03-05T14:30:07+01:00".parse()?),
        producer: Some("lemon_pdf".into()),
        extensions: vec![XmpSchema::new("https://example.com/ns/funding/", "funding", "Funding of the work").with(
            "grant",
            XmpValue::Text("EX-42".into()),
            "The number of the grant",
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
