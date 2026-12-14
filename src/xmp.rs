//! The XMP packet of the document metadata (ISO 32000-1, 14.3.2), with the identification of the
//! standards that the file claims: PDF/A (`pdfaid`, ISO 19005) and PDF/UA (`pdfuaid`, ISO 14289).
//!
//! `DocumentContext::set_xmp` writes the packet with the PDF/A level that the context was
//! given by `DocumentContext::new`, so the claim that the file makes is the one that the writer kept
//! to. `set_metadata` takes a packet that the caller made.

use std::fmt::Write as _;

use crate::conformance::{PdfAConformance, PdfALevel};

/// The properties of the metadata. Every one is optional; the dates are as XMP writes them
/// (ISO 8601, like `2024-03-05T14:30:07Z`).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct XmpMetadata {
    /// `dc:title`.
    pub title: Option<String>,
    /// `dc:language`, a language tag like `en-US`.
    pub language: Option<String>,
    /// `dc:creator`, in the order of the authors.
    pub authors: Vec<String>,
    /// `dc:description`.
    pub description: Option<String>,
    /// `pdf:Keywords`.
    pub keywords: Option<String>,
    /// `xmp:CreatorTool`: the program that made the document that was converted to PDF.
    pub creator_tool: Option<String>,
    /// `pdf:Producer`: the program that wrote the PDF.
    pub producer: Option<String>,
    /// `xmp:CreateDate`.
    pub create_date: Option<String>,
    /// `xmp:ModifyDate`.
    pub modify_date: Option<String>,
    /// The part of PDF/UA that the file claims (`pdfuaid:part`), 1 for ISO 14289-1.
    pub pdfua_part: Option<u8>,
}

impl XmpMetadata {
    /// The XMP packet. With a PDF/A `level` it has the identification of the file, the
    /// namespaces that PDF/A wants declared, and the declaration of the schema of PDF/UA if the
    /// file claims that too (ISO 19005-2, 6.6.2.3: a schema that is not predefined has to be
    /// described).
    pub fn to_xml(&self, pdfa: Option<PdfALevel>) -> String {
        let mut properties = String::new();
        let alt = |tag: &str, text: &str| {
            format!("   <{tag}><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></{tag}>\n", escape(text))
        };
        if let Some(title) = &self.title {
            properties += &alt("dc:title", title);
        }
        if let Some(language) = &self.language {
            let _ = writeln!(properties, "   <dc:language><rdf:Bag><rdf:li>{}</rdf:li></rdf:Bag></dc:language>", escape(language));
        }
        if !self.authors.is_empty() {
            let authors: String = self.authors.iter().map(|author| format!("<rdf:li>{}</rdf:li>", escape(author))).collect();
            let _ = writeln!(properties, "   <dc:creator><rdf:Seq>{authors}</rdf:Seq></dc:creator>");
        }
        if let Some(description) = &self.description {
            properties += &alt("dc:description", description);
        }
        if let Some(keywords) = &self.keywords {
            let _ = writeln!(properties, "   <pdf:Keywords>{}</pdf:Keywords>", escape(keywords));
        }
        if let Some(tool) = &self.creator_tool {
            let _ = writeln!(properties, "   <xmp:CreatorTool>{}</xmp:CreatorTool>", escape(tool));
        }
        if let Some(date) = &self.create_date {
            let _ = writeln!(properties, "   <xmp:CreateDate>{}</xmp:CreateDate>", escape(date));
        }
        if let Some(date) = &self.modify_date {
            let _ = writeln!(properties, "   <xmp:ModifyDate>{}</xmp:ModifyDate>", escape(date));
        }
        if let Some(producer) = &self.producer {
            let _ = writeln!(properties, "   <pdf:Producer>{}</pdf:Producer>", escape(producer));
        }
        if let Some(part) = self.pdfua_part {
            let _ = writeln!(properties, "   <pdfuaid:part>{part}</pdfuaid:part>");
        }
        if let Some(level) = pdfa {
            // ISO 19005-2 and -3, 6.6.4, and ISO 19005-4, 6.7.3: the identification of the file.
            // Part 4 identifies the revision of the standard (`pdfaid:rev`, 2020) and has no
            // conformance letter, except the E and F of its levels.
            let part = level.part();
            let mut identification = format!("   <pdfaid:part>{}</pdfaid:part>\n", part.number());
            if part.is_pdf2() {
                identification.push_str("   <pdfaid:rev>2020</pdfaid:rev>\n");
            }
            let conformance = match level {
                PdfALevel::Pdfa4e => Some("E"),
                PdfALevel::Pdfa4f => Some("F"),
                _ => level.conformance().map(|conformance| match conformance {
                    PdfAConformance::A => "A",
                    PdfAConformance::B => "B",
                    PdfAConformance::U => "U",
                }),
            };
            if let Some(conformance) = conformance {
                identification.push_str(&format!("   <pdfaid:conformance>{conformance}</pdfaid:conformance>\n"));
            }
            properties.push_str(&identification);
            if self.pdfua_part.is_some() {
                properties += PDFUA_EXTENSION_SCHEMA;
            }
        }
        let pdfa_namespaces = if pdfa.is_some() { PDFA_NAMESPACES } else { "" };
        format!(
            "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">
 <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">
  <rdf:Description rdf:about=\"\"
    xmlns:dc=\"http://purl.org/dc/elements/1.1/\"
    xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\"
    xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"
    xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\"{pdfa_namespaces}>
{properties}  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end=\"w\"?>"
        )
    }
}

/// Escapes text for XML 1.0. The characters that XML cannot have (most controls) are dropped.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || matches!(c as u32, 0xFFFE | 0xFFFF) => {}
            c => out.push(c),
        }
    }
    out
}

/// The declaration of the schema of `pdfuaid:part` for the XMP of a PDF/A file (ISO 19005-2, 6.6.2.3).
const PDFUA_EXTENSION_SCHEMA: &str = "   <pdfaExtension:schemas>
    <rdf:Bag>
     <rdf:li rdf:parseType=\"Resource\">
      <pdfaSchema:schema>PDF/UA identification schema</pdfaSchema:schema>
      <pdfaSchema:namespaceURI>http://www.aiim.org/pdfua/ns/id/</pdfaSchema:namespaceURI>
      <pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>
      <pdfaSchema:property>
       <rdf:Seq>
        <rdf:li rdf:parseType=\"Resource\">
         <pdfaProperty:name>part</pdfaProperty:name>
         <pdfaProperty:valueType>Integer</pdfaProperty:valueType>
         <pdfaProperty:category>internal</pdfaProperty:category>
         <pdfaProperty:description>Indicates, which part of ISO 14289 standard is followed</pdfaProperty:description>
        </rdf:li>
       </rdf:Seq>
      </pdfaSchema:property>
     </rdf:li>
    </rdf:Bag>
   </pdfaExtension:schemas>
";

/// The namespaces of the XMP packet of a PDF/A file, on top of the others.
const PDFA_NAMESPACES: &str = "
    xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\"
    xmlns:pdfaExtension=\"http://www.aiim.org/pdfa/ns/extension/\"
    xmlns:pdfaSchema=\"http://www.aiim.org/pdfa/ns/schema#\"
    xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\"";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conformance::{PdfAConformance, PdfAPart};

    fn level(text: &str) -> PdfALevel {
        text.parse().unwrap()
    }

    #[test]
    fn plain_metadata_has_no_pdfa_parts() {
        let xml = XmpMetadata { title: Some("A & B <1>".into()), authors: vec!["Ann".into(), "Bo".into()], ..Default::default() }
            .to_xml(None);
        assert!(xml.contains("<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">A &amp; B &lt;1&gt;</rdf:li>"));
        assert!(xml.contains("<dc:creator><rdf:Seq><rdf:li>Ann</rdf:li><rdf:li>Bo</rdf:li></rdf:Seq></dc:creator>"));
        assert!(!xml.contains("pdfaid"));
        assert!(!xml.contains("pdfaExtension"));
    }

    #[test]
    fn the_identification_is_the_level() {
        let xml = XmpMetadata::default().to_xml(Some(level("2u")));
        assert!(xml.contains("<pdfaid:part>2</pdfaid:part>"));
        assert!(xml.contains("<pdfaid:conformance>U</pdfaid:conformance>"));
        assert!(xml.contains("xmlns:pdfaid="));
        // no PDF/UA claim, so no schema for it
        assert!(!xml.contains("<pdfaSchema:schema>"));
    }

    #[test]
    fn pdfa4_is_identified_by_part_and_revision() {
        let xml = XmpMetadata::default().to_xml(Some(PdfALevel::Pdfa4));
        assert!(xml.contains("<pdfaid:part>4</pdfaid:part>") && xml.contains("<pdfaid:rev>2020</pdfaid:rev>"));
        assert!(!xml.contains("pdfaid:conformance"));
        let f = XmpMetadata::default().to_xml(Some(PdfALevel::Pdfa4f));
        assert!(f.contains("<pdfaid:part>4</pdfaid:part>") && f.contains("<pdfaid:conformance>F</pdfaid:conformance>"));
        let e = XmpMetadata::default().to_xml(Some(PdfALevel::Pdfa4e));
        assert!(e.contains("<pdfaid:conformance>E</pdfaid:conformance>"));
        // older parts have no `rev`
        let two = XmpMetadata::default().to_xml(Some(PdfALevel::Pdfa2b));
        assert!(two.contains("<pdfaid:part>2</pdfaid:part>") && !two.contains("pdfaid:rev"));
    }

    #[test]
    fn pdfua_in_a_pdfa_file_declares_its_schema() {
        let metadata = XmpMetadata { pdfua_part: Some(1), ..Default::default() };
        assert!(metadata.to_xml(Some(level("3a"))).contains("<pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>"));
        let plain = metadata.to_xml(None);
        assert!(plain.contains("<pdfuaid:part>1</pdfuaid:part>"));
        assert!(!plain.contains("pdfaSchema:schema"));
    }

    #[test]
    fn xml_cannot_have_controls() {
        let xml = XmpMetadata { description: Some("a\u{1}b\tc".into()), ..Default::default() }.to_xml(None);
        assert!(xml.contains(">ab\tc<"));
    }

    #[test]
    fn levels() {
        assert_eq!(level("1b").part(), PdfAPart::Part1);
        assert_eq!(level("PDF/A-2U").conformance(), Some(PdfAConformance::U));
        assert_eq!(level("3a").to_string(), "PDF/A-3a");
        assert!(level("2a").needs_tags() && !level("2b").needs_tags());
        assert!("1u".parse::<PdfALevel>().is_err());
        assert!("4b".parse::<PdfALevel>().is_err());
        assert!("2bb".parse::<PdfALevel>().is_err());
        assert!("2".parse::<PdfALevel>().is_err());
        assert_eq!(PdfALevel::Pdfa2b.part(), PdfAPart::Part2);
        const _: () = assert!(matches!(PdfALevel::Pdfa3u.conformance(), Some(PdfAConformance::U)));
        // part 4: no conformance letter except the levels E and F of 4e and 4f
        assert_eq!(level("4").conformance(), None);
        assert_eq!(level("PDF/A-4").to_string(), "PDF/A-4");
        assert_eq!(level("4e").to_string(), "PDF/A-4e");
        assert_eq!(level("4f").to_string(), "PDF/A-4f");
        assert_eq!(level("4e").part(), PdfAPart::Part4e);
        assert_eq!(level("4f").part(), PdfAPart::Part4f);
        assert_eq!(level("4f").part().number(), 4);
        assert!("4a".parse::<PdfALevel>().is_err());
        assert!("4x".parse::<PdfALevel>().is_err());
    }
}
