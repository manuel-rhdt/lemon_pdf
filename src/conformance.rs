//! The features of PDF that depend on the version of the file or on the standards that it claims
//! (PDF/A, PDF/UA, WTPDF, PDF/X), and the errors that writing them gives.
//!
//! The rules are in one place: [`Feature::min_version`] and [`Feature::standard_reason`]. The code that
//! writes a feature calls [`DocumentContext::require`] with it first (there is no magic: grep for
//! `require(`), and a feature that the document may not have is an error of the kind
//! [`ConformanceError`], so that no file is written with it. The check is on what is *written*:
//! rules about what a document *lacks* (the fonts have to be embedded, a document with device
//! colours has an output intent) are not checked by it.
//!
//! The errors are `std::io::Error`s of kind `InvalidInput`, like the others of the writer;
//! `io::Error::get_ref` and `downcast_ref::<ConformanceError>()` get the details. Writing stops at
//! the error, so the file is incomplete: write to a buffer if you want none in that case.

use std::fmt;

use crate::document::Version;
use crate::stream::FlateLevel;
use crate::DocumentContext;

/// A part of the PDF/A standard (ISO 19005) that a document is written for.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PdfAPart {
    /// ISO 19005-1: based on PDF 1.4, without transparency.
    Part1,
    /// ISO 19005-2: based on PDF 1.7.
    Part2,
    /// ISO 19005-3: like part 2, with embedded files.
    Part3,
    /// ISO 19005-4: based on PDF 2.0. Without embedded files unless it has level F.
    Part4,
    /// ISO 19005-4, level E: like part 4, with 3D, rich media and some other content of
    /// engineering documents.
    Part4e,
    /// ISO 19005-4, level F: like part 4, with embedded files.
    Part4f,
}

impl fmt::Display for PdfAPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PdfAPart::Part4e => write!(f, "PDF/A-4e"),
            PdfAPart::Part4f => write!(f, "PDF/A-4f"),
            part => write!(f, "PDF/A-{}", part.number()),
        }
    }
}

impl PdfAPart {
    /// The number of the part: 1, 2, 3 or 4 (also for the levels E and F of part 4).
    pub fn number(self) -> u8 {
        match self {
            PdfAPart::Part1 => 1,
            PdfAPart::Part2 => 2,
            PdfAPart::Part3 => 3,
            PdfAPart::Part4 | PdfAPart::Part4e | PdfAPart::Part4f => 4,
        }
    }

    /// Whether the part is PDF/A-4, which is based on PDF 2.0.
    pub fn is_pdf2(self) -> bool {
        matches!(self, PdfAPart::Part4 | PdfAPart::Part4e | PdfAPart::Part4f)
    }

}

/// The conformance level of a part of PDF/A: how much of the standard a file keeps to.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PdfAConformance {
    /// Level A: accessible, the file is a tagged PDF with the text in Unicode.
    A,
    /// Level B: the pages look the same wherever they are shown.
    B,
    /// Level U (parts 2 and 3): level B, and the text can be mapped to Unicode.
    U,
}

/// A part of PDF/A with a conformance level, like `PDF/A-2b`: the levels that the standard has, so
/// that no other combination can be made (part 1 has no level U). This is what the XMP metadata of
/// a file says (`pdfaid:part` and `pdfaid:conformance`).
///
/// Part 4 has no levels A, B and U: `Pdfa4` is PDF/A-4 (no conformance level), `Pdfa4e` and
/// `Pdfa4f` are its levels E and F (`pdfaid:rev` is 2020 for the three).
///
/// ```compile_fail
/// let _ = lemon_pdf::conformance::PdfALevel::Pdfa1u;
/// ```
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum PdfALevel {
    Pdfa1a,
    Pdfa1b,
    Pdfa2a,
    Pdfa2b,
    Pdfa2u,
    Pdfa3a,
    Pdfa3b,
    Pdfa3u,
    /// PDF/A-4 (ISO 19005-4), without the levels E and F.
    Pdfa4,
    /// PDF/A-4e: 3D, rich media and other content of engineering documents.
    Pdfa4e,
    /// PDF/A-4f: with embedded files of any kind.
    Pdfa4f,
}

impl fmt::Display for PdfAConformance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PdfAConformance::A => "A",
            PdfAConformance::B => "B",
            PdfAConformance::U => "U",
        })
    }
}

impl PdfALevel {
    pub const fn part(self) -> PdfAPart {
        match self {
            PdfALevel::Pdfa1a | PdfALevel::Pdfa1b => PdfAPart::Part1,
            PdfALevel::Pdfa2a | PdfALevel::Pdfa2b | PdfALevel::Pdfa2u => PdfAPart::Part2,
            PdfALevel::Pdfa3a | PdfALevel::Pdfa3b | PdfALevel::Pdfa3u => PdfAPart::Part3,
            PdfALevel::Pdfa4 => PdfAPart::Part4,
            PdfALevel::Pdfa4e => PdfAPart::Part4e,
            PdfALevel::Pdfa4f => PdfAPart::Part4f,
        }
    }

    /// The conformance level of parts 1 to 3; `None` for part 4, which has none (its levels E
    /// and F are parts of their own: `PdfAPart::Part4e` and `Part4f`).
    pub const fn conformance(self) -> Option<PdfAConformance> {
        match self {
            PdfALevel::Pdfa1a | PdfALevel::Pdfa2a | PdfALevel::Pdfa3a => Some(PdfAConformance::A),
            PdfALevel::Pdfa1b | PdfALevel::Pdfa2b | PdfALevel::Pdfa3b => Some(PdfAConformance::B),
            PdfALevel::Pdfa2u | PdfALevel::Pdfa3u => Some(PdfAConformance::U),
            PdfALevel::Pdfa4 | PdfALevel::Pdfa4e | PdfALevel::Pdfa4f => None,
        }
    }

    /// Whether the level needs a tagged PDF (level A). The writer does not check that the
    /// document has a structure tree.
    pub const fn needs_tags(self) -> bool {
        matches!(self.conformance(), Some(PdfAConformance::A))
    }
}

impl fmt::Display for PdfALevel {
    /// As the standard says it: `PDF/A-2b`, `PDF/A-4f`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.part())?;
        match self.conformance() {
            Some(conformance) => write!(f, "{}", conformance.to_string().to_ascii_lowercase()),
            None => Ok(()),
        }
    }
}

impl std::str::FromStr for PdfALevel {
    type Err = String;

    /// `1b`, `2U`, `3a`, `4`, `4e`, `4f`; the case does not matter, and a leading `pdfa-` or
    /// `pdf/a-` is allowed.
    fn from_str(text: &str) -> Result<Self, String> {
        let lower = text.trim().to_ascii_lowercase();
        let digits = lower.strip_prefix("pdf/a-").or_else(|| lower.strip_prefix("pdfa-")).unwrap_or(&lower);
        let mut chars = digits.chars();
        let part = match chars.next() {
            Some('1') => PdfAPart::Part1,
            Some('2') => PdfAPart::Part2,
            Some('3') => PdfAPart::Part3,
            Some('4') => return parse_pdfa4(text, chars.as_str()),
            _ => return Err(format!("`{text}` is not a level of PDF/A (1a, 1b, 2a, 2b, 2u, 3a, 3b, 3u, 4, 4e or 4f)")),
        };
        let conformance = match chars.next() {
            Some('a') => PdfAConformance::A,
            Some('b') => PdfAConformance::B,
            Some('u') => PdfAConformance::U,
            _ => return Err(format!("`{text}` is not a level of PDF/A (1a, 1b, 2a, 2b, 2u, 3a, 3b, 3u, 4, 4e or 4f)")),
        };
        if chars.next().is_some() {
            return Err(format!("`{text}` is not a level of PDF/A (1a, 1b, 2a, 2b, 2u, 3a, 3b, 3u, 4, 4e or 4f)"));
        }
        Ok(match (part, conformance) {
            (PdfAPart::Part1, PdfAConformance::A) => PdfALevel::Pdfa1a,
            (PdfAPart::Part1, PdfAConformance::B) => PdfALevel::Pdfa1b,
            (PdfAPart::Part1, PdfAConformance::U) => return Err(format!("`{text}`: PDF/A-1 has no level U (1a or 1b)")),
            (PdfAPart::Part2, PdfAConformance::A) => PdfALevel::Pdfa2a,
            (PdfAPart::Part2, PdfAConformance::B) => PdfALevel::Pdfa2b,
            (PdfAPart::Part2, PdfAConformance::U) => PdfALevel::Pdfa2u,
            (PdfAPart::Part3, PdfAConformance::A) => PdfALevel::Pdfa3a,
            (PdfAPart::Part3, PdfAConformance::B) => PdfALevel::Pdfa3b,
            (PdfAPart::Part3, PdfAConformance::U) => PdfALevel::Pdfa3u,
            (PdfAPart::Part4 | PdfAPart::Part4e | PdfAPart::Part4f, _) => unreachable!(),
        })
    }
}

/// `4`, `4e` or `4f`, after the `4`.
fn parse_pdfa4(text: &str, rest: &str) -> Result<PdfALevel, String> {
    match rest {
        "" => Ok(PdfALevel::Pdfa4),
        "e" => Ok(PdfALevel::Pdfa4e),
        "f" => Ok(PdfALevel::Pdfa4f),
        _ => Err(format!("`{text}` is not a level of PDF/A (1a, 1b, 2a, 2b, 2u, 3a, 3b, 3u, 4, 4e or 4f)")),
    }
}

/// A part of PDF/UA (ISO 14289) that a file claims.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PdfUa {
    /// ISO 14289-1: PDF/UA-1, a standard of PDF 1.x.
    Part1,
    /// ISO 14289-2: PDF/UA-2, a standard of PDF 2.0.
    Part2,
}

impl fmt::Display for PdfUa {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PDF/UA-{}", self.number())
    }
}

impl PdfUa {
    /// The number of the part: 1 or 2.
    pub const fn number(self) -> u8 {
        match self {
            PdfUa::Part1 => 1,
            PdfUa::Part2 => 2,
        }
    }

    /// The revision that `pdfuaid:rev` states: 2024 for part 2; part 1 has no revision entry
    /// (ISO 14289-2, 5).
    pub const fn revision(self) -> Option<u16> {
        match self {
            PdfUa::Part1 => None,
            PdfUa::Part2 => Some(2024),
        }
    }
}

/// The conformance level of WTPDF 1.0 (Well-Tagged PDF: the profile of PDF 2.0 for accessibility
/// and reuse, of the PDF Association). A file identifies it with a PDF Declaration.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Wtpdf {
    /// The conformance level for accessibility.
    Accessibility,
    /// The conformance level for reuse.
    Reuse,
}

impl Wtpdf {
    /// The URI that the PDF Declaration of the level states (`pdfd:conformsTo`).
    pub const fn declaration(self) -> &'static str {
        match self {
            Wtpdf::Accessibility => "http://pdfa.org/declarations/wtpdf#accessibility1.0",
            Wtpdf::Reuse => "http://pdfa.org/declarations/wtpdf#reuse1.0",
        }
    }
}

impl fmt::Display for Wtpdf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Wtpdf::Accessibility => "WTPDF 1.0 accessibility",
            Wtpdf::Reuse => "WTPDF 1.0 reuse",
        })
    }
}

/// A part of PDF/X (ISO 15930), the standards for files that are given to a print shop, that a file claims.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum PdfX {
    /// PDF/X-4 (ISO 15930-7): a standard of PDF 1.6 with transparency, whose colours need not be those of
    /// the press.
    X4,
}

impl PdfX {
    /// What `pdfxid:GTS_PDFXVersion` states in the metadata.
    pub const fn identifier(self) -> &'static str {
        match self {
            PdfX::X4 => "PDF/X-4",
        }
    }
}

impl fmt::Display for PdfX {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.identifier())
    }
}

/// The standards that a file is written for: the claims of its profile, which are also its
/// identification in the XMP metadata. There is no type parameter: a `WriterConfig`, a
/// `DocumentContext` and a formatter carry them.
///
/// They are not alternatives: a file can conform to PDF/A-4f, PDF/UA-2 and WTPDF 1.0 at the same
/// time. `OutputProfile` takes one standard as a type ([`Standard`]); a program that needs a
/// combination implements it for a type of its own and sets the constants.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct Standards {
    /// The level of PDF/A, if the file is written for PDF/A.
    pub pdfa: Option<PdfALevel>,
    /// The part of PDF/UA, if the file claims PDF/UA.
    pub pdfua: Option<PdfUa>,
    /// The conformance level of WTPDF 1.0, if the file claims it.
    pub wtpdf: Option<Wtpdf>,
    /// The part of PDF/X, if the file is written for PDF/X.
    pub pdfx: Option<PdfX>,
}

impl Standards {
    /// The standards of the profile type `S`.
    pub fn of<S: Standard>() -> Self {
        Standards { pdfa: S::PDFA, pdfua: S::PDFUA, wtpdf: S::WTPDF, pdfx: S::PDFX }
    }

    /// The standards that the file claims, one at a time: PDF/A, then PDF/UA, then WTPDF, then PDF/X.
    pub fn claims(self) -> impl Iterator<Item = StandardClaim> {
        [
            self.pdfa.map(|level| StandardClaim::PdfA(level.part())),
            self.pdfua.map(StandardClaim::PdfUa),
            self.wtpdf.map(StandardClaim::Wtpdf),
            self.pdfx.map(StandardClaim::PdfX),
        ]
        .into_iter()
        .flatten()
    }
}

/// One standard that a file claims: a part of PDF/A, of PDF/UA or of PDF/X, a conformance level of WTPDF.
/// It names the standard that a [`ConformanceError`] says refused a feature.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum StandardClaim {
    /// A part of PDF/A.
    PdfA(PdfAPart),
    /// A part of PDF/UA.
    PdfUa(PdfUa),
    /// A conformance level of WTPDF 1.0.
    Wtpdf(Wtpdf),
    /// A part of PDF/X.
    PdfX(PdfX),
}

impl fmt::Display for StandardClaim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StandardClaim::PdfA(part) => part.fmt(f),
            StandardClaim::PdfUa(part) => part.fmt(f),
            StandardClaim::Wtpdf(level) => level.fmt(f),
            StandardClaim::PdfX(part) => part.fmt(f),
        }
    }
}

/// Something that a document can have that not every version or standard allows.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Feature {
    /// Constant opacity other than 1, a blend mode other than `Normal`, a soft mask,
    /// a transparency group or an image with an alpha channel.
    Transparency,
    /// Objects stored in object streams (which need a cross-reference stream).
    ObjectStreams,
    /// A cross-reference stream instead of a cross-reference table.
    XrefStreams,
    /// Image samples of 16 bits.
    SixteenBitImages,
    /// An ICC profile of version 4 (ICC.1:2001-12 and later).
    IccProfileV4,
    /// The `PrintScaling` entry of the viewer preferences.
    ViewerPrintScaling,
    /// The viewer preferences `Duplex`, `PickTrayByPDFSize`, `PrintPageRange` and `NumCopies`.
    ViewerPrintOptions,
    /// A font whose program is not in the file (the 14 standard fonts of `BuiltInFont`).
    UnembeddedFont,
    /// An embedded file (`/EF` of a file specification and `/Names /EmbeddedFiles`).
    EmbeddedFiles,
    /// An associated file: a file specification with an `/AFRelationship` entry, referred to
    /// from an `/AF` array (PDF 2.0, or PDF/A-3, which wants it for every embedded file, and
    /// PDF/A-4f).
    AssociatedFiles,
    /// A namespace dictionary and the `/NS` entries of structure elements and attribute objects,
    /// and `/RoleMapNS` (PDF 2.0).
    StructureNamespaces,
    /// The structure types of PDF 2.0 (`Title`, `Aside`, `DocumentFragment`, `FENote`, `Sub`,
    /// `Em`, `Strong`, `Artifact`, `Hn` above `H6`).
    StructureTypes2,
    /// Structure element references: the `/Ref` entry of a structure element (PDF 2.0).
    StructureReferences,
    /// Destinations that lead to a structure element: the `/SD` entry of an action or of a named
    /// destination (PDF 2.0).
    StructureDestinations,
    /// The `/AFRelationship` values that PDF 2.0 adds to the ones of PDF/A-3: `EncryptedPayload`,
    /// `FormData` and `Schema`.
    AfRelationshipPdf2,
    /// An annotation of a page. The writer has only links, which are actions too.
    Annotations,
}

impl Feature {
    /// The name that the errors give.
    pub fn name(self) -> &'static str {
        match self {
            Feature::Transparency => "transparency",
            Feature::ObjectStreams => "object streams",
            Feature::XrefStreams => "a cross-reference stream",
            Feature::SixteenBitImages => "an image with 16 bits per component",
            Feature::IccProfileV4 => "an ICC profile of version 4",
            Feature::ViewerPrintScaling => "the viewer preference PrintScaling",
            Feature::ViewerPrintOptions => "the viewer preferences Duplex, PickTrayByPDFSize, PrintPageRange and NumCopies",
            Feature::UnembeddedFont => "a font that is not embedded",
            Feature::EmbeddedFiles => "an embedded file",
            Feature::AssociatedFiles => "an associated file",
            Feature::StructureNamespaces => "a structure namespace",
            Feature::StructureTypes2 => "a structure type of PDF 2.0",
            Feature::StructureReferences => "structure element references",
            Feature::StructureDestinations => "a structure destination",
            Feature::AfRelationshipPdf2 => "the associated file relationship EncryptedPayload, FormData or Schema",
            Feature::Annotations => "an annotation",
        }
    }

    /// The first version of PDF that has the feature.
    pub fn min_version(self) -> Version {
        match self {
            Feature::Transparency => Version::Pdf1_4,
            Feature::ObjectStreams | Feature::XrefStreams | Feature::SixteenBitImages | Feature::IccProfileV4 => {
                Version::Pdf1_5
            }
            Feature::ViewerPrintScaling => Version::Pdf1_6,
            Feature::ViewerPrintOptions => Version::Pdf1_7,
            Feature::UnembeddedFont => Version::Pdf1_4,
            Feature::EmbeddedFiles => Version::Pdf1_4,
            Feature::Annotations => Version::Pdf1_4,
            Feature::AssociatedFiles
            | Feature::StructureNamespaces
            | Feature::StructureTypes2
            | Feature::StructureReferences
            | Feature::StructureDestinations
            | Feature::AfRelationshipPdf2 => Version::Pdf2_0,
        }
    }

    /// Why `part` does not allow the feature, or `None` if it does.
    pub fn pdfa_reason(self, part: PdfAPart) -> Option<&'static str> {
        match (self, part) {
            // ISO 19005-1, 6.4
            (Feature::Transparency, PdfAPart::Part1) => Some("ISO 19005-1, 6.4 forbids transparency"),
            // ISO 19005-1, 6.1.4
            (Feature::ObjectStreams | Feature::XrefStreams, PdfAPart::Part1) => {
                Some("ISO 19005-1, 6.1.4 forbids object streams and cross-reference streams")
            }
            (Feature::SixteenBitImages, PdfAPart::Part1) => Some("ISO 19005-1, 6.2.4 only allows 1, 2, 4 or 8 bits per component"),
            (Feature::IccProfileV4, PdfAPart::Part1) => Some("ISO 19005-1 only allows ICC profiles of version 2"),
            // ISO 19005-1, 6.3.4, and the same in the later parts
            (Feature::UnembeddedFont, _) => Some("all fonts have to be embedded (ISO 19005, 6.3.4 / 6.2.11.4.1)"),
            // ISO 19005-1, 6.8 and ISO 19005-2, 6.8: a file of part 1 or 2 has no embedded files
            (Feature::EmbeddedFiles, PdfAPart::Part1 | PdfAPart::Part2) => {
                Some("ISO 19005-1 and -2, 6.8 forbid embedded files")
            }
            // ISO 19005-4, 6.9: PDF/A-4 has no file specifications; only level F has embedded files
            (Feature::EmbeddedFiles, PdfAPart::Part4 | PdfAPart::Part4e) => {
                Some("PDF/A-4 has no embedded files unless it has level F (ISO 19005-4, 6.9 and Annex A)")
            }
            // ISO 19005-3, 6.8: every embedded file of PDF/A-3 is an associated file. The other
            // parts have no associated files either (ISO 19005-4, 6.9: PDF/A-4f has them).
            (Feature::AssociatedFiles, PdfAPart::Part1 | PdfAPart::Part2 | PdfAPart::Part4 | PdfAPart::Part4e) => {
                Some("only PDF/A-3 and PDF/A-4f have associated files (ISO 19005-3, 6.8; ISO 19005-4, 6.9)")
            }
            // ISO 19005-3, Annex E: PDF/A-3 knows five relationships
            (Feature::AfRelationshipPdf2, PdfAPart::Part1 | PdfAPart::Part2 | PdfAPart::Part3) => {
                Some("ISO 19005-3, Annex E allows only Source, Data, Alternative, Supplement and Unspecified")
            }
            _ => None,
        }
    }
}

impl Feature {
    /// Why `standard` does not allow the feature, or `None` if it does.
    pub fn standard_reason(self, standard: StandardClaim) -> Option<&'static str> {
        match standard {
            StandardClaim::PdfA(part) => self.pdfa_reason(part),
            // ISO 14289-1, 7.21.4.2 and ISO 14289-2, 8.4.5.5.1: fonts have to be embedded; WTPDF
            // 1.0, 8.4.5.5.1 says the same.
            StandardClaim::PdfUa(_) | StandardClaim::Wtpdf(_) => match self {
                Feature::UnembeddedFont => Some("all fonts have to be embedded (ISO 14289, 7.21.4.2 and 8.4.5.5.1; WTPDF 1.0, 8.4.5.5.1)"),
                _ => None,
            },
            // (the text of ISO 15930-7 was not at hand: these are the rules that the makers of tools for it state)
            StandardClaim::PdfX(PdfX::X4) => match self {
                Feature::UnembeddedFont => Some("all fonts have to be embedded (ISO 15930-7)"),
                Feature::Annotations => Some("there are no actions, and annotations only outside of the bleed box (ISO 15930-7)"),
                Feature::EmbeddedFiles => Some("a file for print has no embedded files (ISO 15930-7)"),
                _ => None,
            },
        }
    }

    /// Whether a file of `standards` decides about the feature itself, although its
    /// [`min_version`](Self::min_version) is newer than the version of the file: PDF/A-3 is
    /// PDF 1.7 and makes every embedded file an associated file, with PDF 2.0's
    /// `/AFRelationship` and `/AF` entries (ISO 19005-3, 6.8 and Annex E), of which it has five
    /// relationships. Its rules ([`pdfa_reason`](Self::pdfa_reason)) are what refuse or allow
    /// them, not the version. The other features whose minimum version is PDF 2.0 are not in a
    /// file of an older version under PDF/A-3: the namespaces and structure types of PDF 2.0
    /// are not PDF 1.7.
    pub fn allowed_by_standard(self, standards: Standards) -> bool {
        matches!(self, Feature::AssociatedFiles | Feature::AfRelationshipPdf2)
            && standards.pdfa.map(PdfALevel::part) == Some(PdfAPart::Part3)
    }
}

/// Why a feature may not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConformanceError {
    /// The version of the file is older than the one that has the feature.
    Version { feature: Feature, required: Version, actual: Version },
    /// The standard that the file is written for does not allow the feature.
    Standard { feature: Feature, standard: StandardClaim, reason: &'static str },
}

impl fmt::Display for ConformanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConformanceError::Version { feature, required, actual } => {
                write!(f, "{} needs PDF {}, the file is PDF {}", feature.name(), required, actual)
            }
            ConformanceError::Standard { feature, standard, reason } => {
                write!(f, "{} is not allowed in {}: {}", feature.name(), standard, reason)
            }
        }
    }
}

impl std::error::Error for ConformanceError {}

impl From<ConformanceError> for std::io::Error {
    fn from(error: ConformanceError) -> Self {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, error)
    }
}

impl Feature {
    /// Whether a file of `version`, written for `standards`, may have the feature.
    pub fn check(self, version: Version, standards: Standards) -> Result<(), ConformanceError> {
        let required = self.min_version();
        if version < required && !self.allowed_by_standard(standards) {
            return Err(ConformanceError::Version { feature: self, required, actual: version });
        }
        for standard in standards.claims() {
            if let Some(reason) = self.standard_reason(standard) {
                return Err(ConformanceError::Standard { feature: self, standard, reason });
            }
        }
        Ok(())
    }
}

/// What the profile of a document comes to, as the writer uses it.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct Resolved {
    pub ascii_only: bool,
    /// Objects are stored in object streams, which implies `xref_streams`.
    pub object_streams: bool,
    /// The cross-reference information is a stream.
    pub xref_streams: bool,
    pub compression: Option<FlateLevel>,
}

impl Resolved {
    /// The profile features of no configuration at all, for a `Formatter` outside a document.
    pub(crate) const UNCHECKED: Resolved = Resolved {
        ascii_only: false,
        object_streams: false,
        xref_streams: false,
        compression: None,
    };
}

/// The configuration of a document: the version of the file, the level of PDF/A, and what is
/// written because of them. It has no type parameters, so a program can pass it around, and it
/// can only be made by [`OutputProfile::config`]: every configuration has been checked by the
/// compiler, and there is no combination that the writer would have to refuse.
///
/// A program that learns the profile when it runs (a command-line option, say) has to say what
/// it does for every case: a `match` that makes the profile of each level, which the compiler
/// checks to be complete.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct WriterConfig {
    version: Version,
    standards: Standards,
    resolved: Resolved,
}

impl WriterConfig {
    /// The version of the file.
    pub fn version(&self) -> Version {
        self.version
    }

    /// The standards that the file claims.
    pub fn standards(&self) -> Standards {
        self.standards
    }

    /// The level of PDF/A that the file is written for, if it is.
    pub fn pdfa_level(&self) -> Option<PdfALevel> {
        self.standards.pdfa
    }

    /// The part of PDF/UA that the file claims, if it does.
    pub fn pdfua(&self) -> Option<PdfUa> {
        self.standards.pdfua
    }

    /// The conformance level of WTPDF 1.0 that the file claims, if it does.
    pub fn wtpdf(&self) -> Option<Wtpdf> {
        self.standards.wtpdf
    }

    /// The part of PDF/X that the file is written for, if it is.
    pub fn pdfx(&self) -> Option<PdfX> {
        self.standards.pdfx
    }

    /// Whether the file has only ASCII bytes.
    pub fn ascii_only(&self) -> bool {
        self.resolved.ascii_only
    }

    /// Whether the objects are stored in object streams (which come with a cross-reference
    /// stream).
    pub fn object_streams(&self) -> bool {
        self.resolved.object_streams
    }

    /// Whether the cross-reference information is a stream (it is if there are object streams).
    pub fn xref_streams(&self) -> bool {
        self.resolved.xref_streams
    }

    /// The level that the streams are compressed with, if they are.
    pub fn compression(&self) -> Option<FlateLevel> {
        self.resolved.compression
    }
}

impl<'a> DocumentContext<'a> {
    /// A document written to `writer` with the configuration `config`: the features that its
    /// version or its level of PDF/A do not allow are errors. This does not write anything (the
    /// XMP metadata and the output intent are the caller's: see `set_xmp` and
    /// `add_output_intent`).
    pub fn new<W: 'a + std::io::Write>(writer: W, config: WriterConfig) -> Self {
        let mut context = Self::from_writer(writer, config.version);
        context.resolved = config.resolved;
        context.standards = config.standards;
        context
    }

    /// The standards that the document claims.
    pub fn standards(&self) -> Standards {
        self.standards
    }

    /// The level of PDF/A that the document is written for, if it is.
    pub fn pdfa_level(&self) -> Option<PdfALevel> {
        self.standards.pdfa
    }

    /// The part of PDF/A that the document is written for, if it is.
    pub fn pdfa(&self) -> Option<PdfAPart> {
        self.standards.pdfa.map(PdfALevel::part)
    }

    /// The part of PDF/UA that the document claims, if it does.
    pub fn pdfua(&self) -> Option<PdfUa> {
        self.standards.pdfua
    }

    /// The conformance level of WTPDF 1.0 that the document claims, if it does.
    pub fn wtpdf(&self) -> Option<Wtpdf> {
        self.standards.wtpdf
    }

    /// The part of PDF/X that the document is written for, if it is.
    pub fn pdfx(&self) -> Option<PdfX> {
        self.standards.pdfx
    }

    /// Whether the file has only ASCII bytes.
    pub fn ascii_only(&self) -> bool {
        self.resolved.ascii_only
    }

    /// Whether the objects are stored in object streams (with a cross-reference stream).
    pub fn object_streams(&self) -> bool {
        self.resolved.object_streams
    }

    /// Whether the cross-reference information is a stream.
    pub fn xref_streams(&self) -> bool {
        self.resolved.xref_streams
    }

    /// The filter that the streams of the document are written with: what the streams do not have
    /// a reason to be written differently get (`None` is without compression).
    pub fn stream_filter(&self) -> Option<crate::stream::StreamFilter> {
        self.resolved.compression.map(crate::stream::StreamFilter::Deflate)
    }

    /// A stream of `bytes`, compressed if the document compresses its streams.
    pub fn encoded_stream<D>(&self, dict: D, bytes: &[u8]) -> std::io::Result<crate::stream::Stream<D>> {
        match self.resolved.compression {
            Some(level) => crate::stream::Stream::deflated_with(dict, bytes, level),
            None => Ok(crate::stream::Stream::new(dict, bytes.to_vec())),
        }
    }

    /// Fails if the version of the file or the PDF/A part of the document does not allow `feature`.
    /// Call it before writing anything that has the feature.
    pub fn require(&self, feature: Feature) -> std::io::Result<()> {
        Ok(feature.check(self.version, self.standards)?)
    }

    /// Whether the version of the file and the PDF/A part of the document allow `feature`: the
    /// question to ask before choosing how to draw something, where `require` is what fails.
    pub fn allows(&self, feature: Feature) -> bool {
        feature.check(self.version, self.standards).is_ok()
    }
}

/// A version of PDF as a type, for [`OutputProfile`]. The versions form a ladder: a feature that
/// PDF 1.5 introduced needs `AtLeast15`, which every later version implements as well.
pub trait PdfVersion {
    /// The version.
    const VERSION: Version;
}

/// Every version that is supported is at least this one.
pub trait AtLeast14: PdfVersion {}
/// PDF 1.5 or later.
pub trait AtLeast15: AtLeast14 {}
/// PDF 1.6 or later.
pub trait AtLeast16: AtLeast15 {}
/// PDF 1.7 or later.
pub trait AtLeast17: AtLeast16 {}
/// PDF 2.0 or later.
pub trait AtLeast20: AtLeast17 {}

macro_rules! ladder {
    ($($(#[$doc:meta])* $name:ident = $version:ident: $($rung:ident),*;)*) => {$(
        $(#[$doc])*
        #[derive(Debug, Copy, Clone)]
        pub enum $name {}
        impl PdfVersion for $name {
            const VERSION: Version = Version::$version;
        }
        $(impl $rung for $name {})*
    )*};
}

ladder! {
    /// PDF 1.4.
    V14 = Pdf1_4: AtLeast14;
    /// PDF 1.5.
    V15 = Pdf1_5: AtLeast14, AtLeast15;
    /// PDF 1.6.
    V16 = Pdf1_6: AtLeast14, AtLeast15, AtLeast16;
    /// PDF 1.7.
    V17 = Pdf1_7: AtLeast14, AtLeast15, AtLeast16, AtLeast17;
    /// PDF 2.0.
    V20 = Pdf2_0: AtLeast14, AtLeast15, AtLeast16, AtLeast17, AtLeast20;
}

/// A standard that a document conforms to, as a type, for [`OutputProfile`].
///
/// The standards of the crate are the levels of PDF/A, PDF/UA-1 and PDF/UA-2, the conformance
/// levels of WTPDF 1.0 and PDF/X-4. A document that claims several of them at once (PDF/A-4f with PDF/UA-2,
/// for example) has a profile type of its own that sets the constants of all of them.
pub trait Standard {
    /// The level of PDF/A, if the standard is one.
    const PDFA: Option<PdfALevel> = None;
    /// The part of PDF/UA, if the standard is one.
    const PDFUA: Option<PdfUa> = None;
    /// The conformance level of WTPDF 1.0, if the standard is one.
    const WTPDF: Option<Wtpdf> = None;
    /// The part of PDF/X, if the standard is one.
    const PDFX: Option<PdfX> = None;
}

/// No standard: only the version limits what the document may have.
#[derive(Debug, Copy, Clone)]
pub enum NoStandard {}

impl Standard for NoStandard {}

/// The standards that allow cross-reference streams (the version has to as well: `AtLeast15`).
pub trait AllowsXrefStreams: Standard {}
impl AllowsXrefStreams for NoStandard {}

/// The standards that allow object streams, which need cross-reference streams.
pub trait AllowsObjectStreams: AllowsXrefStreams {}
impl AllowsObjectStreams for NoStandard {}

/// The levels of PDF/A as types, for [`OutputProfile`]: `standard::Pdfa2b` is the type of
/// `PdfALevel::Pdfa2b`.
pub mod standard {
    use super::{AllowsObjectStreams, AllowsXrefStreams, PdfALevel, PdfUa, PdfX, Standard, Wtpdf};

    macro_rules! levels {
        ($($(#[$doc:meta])* $name:ident: $object_streams:tt;)*) => {$(
            $(#[$doc])*
            #[derive(Debug, Copy, Clone)]
            pub enum $name {}
            impl Standard for $name {
                const PDFA: Option<PdfALevel> = Some(PdfALevel::$name);
            }
            levels!(@streams $name $object_streams);
        )*};
        (@streams $name:ident yes) => {
            impl AllowsXrefStreams for $name {}
            impl AllowsObjectStreams for $name {}
        };
        (@streams $name:ident no) => {};
    }

    levels! {
        /// PDF/A-1a (ISO 19005-1): tagged.
        Pdfa1a: no;
        /// PDF/A-1b (ISO 19005-1).
        Pdfa1b: no;
        /// PDF/A-2a (ISO 19005-2): tagged.
        Pdfa2a: yes;
        /// PDF/A-2b (ISO 19005-2).
        Pdfa2b: yes;
        /// PDF/A-2u (ISO 19005-2): text in Unicode.
        Pdfa2u: yes;
        /// PDF/A-3a (ISO 19005-3): tagged.
        Pdfa3a: yes;
        /// PDF/A-3b (ISO 19005-3).
        Pdfa3b: yes;
        /// PDF/A-3u (ISO 19005-3): text in Unicode.
        Pdfa3u: yes;
        /// PDF/A-4 (ISO 19005-4): PDF 2.0.
        Pdfa4: yes;
        /// PDF/A-4e (ISO 19005-4, Annex B): 3D, rich media and more.
        Pdfa4e: yes;
        /// PDF/A-4f (ISO 19005-4, Annex A): with embedded files.
        Pdfa4f: yes;
    }

    /// PDF/UA-1 (ISO 14289-1), with PDF 1.7.
    #[derive(Debug, Copy, Clone)]
    pub enum Pdfua1 {}
    impl Standard for Pdfua1 {
        const PDFUA: Option<PdfUa> = Some(PdfUa::Part1);
    }
    impl AllowsXrefStreams for Pdfua1 {}
    impl AllowsObjectStreams for Pdfua1 {}

    /// PDF/UA-2 (ISO 14289-2), with PDF 2.0.
    #[derive(Debug, Copy, Clone)]
    pub enum Pdfua2 {}
    impl Standard for Pdfua2 {
        const PDFUA: Option<PdfUa> = Some(PdfUa::Part2);
    }
    impl AllowsXrefStreams for Pdfua2 {}
    impl AllowsObjectStreams for Pdfua2 {}

    /// WTPDF 1.0, conformance level for accessibility.
    #[derive(Debug, Copy, Clone)]
    pub enum WtpdfAccessibility {}
    impl Standard for WtpdfAccessibility {
        const WTPDF: Option<Wtpdf> = Some(Wtpdf::Accessibility);
    }
    impl AllowsXrefStreams for WtpdfAccessibility {}
    impl AllowsObjectStreams for WtpdfAccessibility {}

    /// WTPDF 1.0, conformance level for reuse.
    #[derive(Debug, Copy, Clone)]
    pub enum WtpdfReuse {}
    impl Standard for WtpdfReuse {
        const WTPDF: Option<Wtpdf> = Some(Wtpdf::Reuse);
    }
    impl AllowsXrefStreams for WtpdfReuse {}
    impl AllowsObjectStreams for WtpdfReuse {}

    /// PDF/X-4 (ISO 15930-7), with PDF 1.6.
    ///
    /// The writer identifies the file and refuses links, embedded files and fonts that are not embedded. That there is
    /// an output intent (`OutputIntentSubtype::PdfX`), a title, the dates of the file and a trim box on every
    /// page is up to the caller, and so is that every device colour is one of the output intent or has a default
    /// colour space.
    #[derive(Debug, Copy, Clone)]
    pub enum Pdfx4 {}
    impl Standard for Pdfx4 {
        const PDFX: Option<PdfX> = Some(PdfX::X4);
    }
    impl AllowsXrefStreams for Pdfx4 {}
    impl AllowsObjectStreams for Pdfx4 {}
}

/// How the bytes of the file may look, as a type, for [`OutputProfile`].
pub trait Encoding {
    /// Whether the file may only have ASCII bytes.
    const ASCII: bool;
}

/// The file may have any bytes (the default).
#[derive(Debug, Copy, Clone)]
pub enum Binary {}
/// The file has only ASCII bytes (every stream in base 85, no binary marker, no object or cross-reference streams).
#[derive(Debug, Copy, Clone)]
pub enum AsciiOnly {}

impl Encoding for Binary {
    const ASCII: bool = false;
}
impl Encoding for AsciiOnly {
    const ASCII: bool = true;
}

/// The standards that a file of the encoding `E` can conform to. PDF/A wants the binary comment
/// after the header (ISO 19005-1, 6.1.2; the later parts say the same), which a file with only
/// ASCII bytes cannot have, so `AsciiOnly` is only for a profile without a standard.
pub trait AllowsEncoding<E: Encoding>: Standard {}
impl<S: Standard> AllowsEncoding<Binary> for S {}
impl AllowsEncoding<AsciiOnly> for NoStandard {}
impl AllowsEncoding<AsciiOnly> for standard::Pdfua1 {}
impl AllowsEncoding<AsciiOnly> for standard::Pdfua2 {}
impl AllowsEncoding<AsciiOnly> for standard::WtpdfAccessibility {}
impl AllowsEncoding<AsciiOnly> for standard::WtpdfReuse {}

/// The encodings that may have binary data, like object streams.
pub trait AllowsBinary: Encoding {}
impl AllowsBinary for Binary {}

/// The settings of a document that decide what it may have, as types, and the features that are
/// switched on within them. This is the only way to make a [`WriterConfig`], so a document is
/// always written with a configuration that is valid.
///
/// A new profile has no optional feature on ([`recommended`](Self::recommended) has the ones that
/// its types allow). A feature is enabled with a method that only exists
/// for the profiles that support it, so asking for what the version, the standard or the encoding
/// do not allow does not compile:
///
/// ```
/// use lemon_pdf::conformance::{standard::Pdfa2b, OutputProfile, V17};
/// let context = OutputProfile::<V17, Pdfa2b>::new().enable_compression().enable_object_streams().build(Vec::new());
/// assert!(context.object_streams());
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{standard::Pdfa1b, OutputProfile, V17};
/// // PDF/A-1 has no object streams
/// let _ = OutputProfile::<V17, Pdfa1b>::new().enable_object_streams();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{standard::Pdfa1b, OutputProfile, V17};
/// // and no cross-reference streams
/// let _ = OutputProfile::<V17, Pdfa1b>::new().enable_xref_streams();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{AsciiOnly, OutputProfile, V17};
/// // object streams are binary
/// let _ = OutputProfile::<V17, lemon_pdf::conformance::NoStandard, AsciiOnly>::new().enable_object_streams();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{standard::Pdfa2b, AsciiOnly, OutputProfile, V17};
/// // PDF/A wants the binary comment after the header
/// let _ = OutputProfile::<V17, Pdfa2b, AsciiOnly>::new();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{OutputProfile, V14};
/// // object streams are a feature of PDF 1.5
/// let _ = OutputProfile::<V14>::new().enable_object_streams();
/// ```
///
/// [`config`](Self::config) has no type parameters, so the types do not spread through the rest
/// of the API; it says which features are on (`WriterConfig::object_streams` and the like).
///
/// The profile is what can be guaranteed while objects are written: it refuses what the version
/// and the standards of the file do not allow, and it gives the version and the standards to the
/// document context, which writes the identification into the XMP metadata with `set_xmp`. It is
/// not a validator: the rules of the standards that are about the document that is authored (the
/// reading order, the roles of the structure tree, labels and alternate texts, the destination of
/// a link) are not checked, and a file written with a profile is no claim of conformance to the
/// standard. `tests/verapdf.rs` validates what the writer makes with veraPDF.
///
/// Some rules of PDF/A are not about the features that are checked here either (the output
/// intent); the profile does not write that.
#[derive(Debug)]
pub struct OutputProfile<V: PdfVersion, S: Standard = NoStandard, E: Encoding = Binary> {
    object_streams: bool,
    xref_streams: bool,
    compression: Option<FlateLevel>,
    profile: std::marker::PhantomData<(V, S, E)>,
}

impl<V: PdfVersion, S: StandardFor<V> + AllowsEncoding<E>, E: Encoding> Default for OutputProfile<V, S, E> {
    fn default() -> Self {
        OutputProfile { object_streams: false, xref_streams: false, compression: None, profile: std::marker::PhantomData }
    }
}

impl<V: PdfVersion, S: StandardFor<V> + AllowsEncoding<E>, E: Encoding> OutputProfile<V, S, E> {
    pub fn new() -> Self {
        Self::default()
    }

    /// The recommended profile: compressed streams, and object streams (with the cross-reference
    /// stream they need) where the version, the standard and the encoding allow them. It is what
    /// most programs want; the features that it switches on can grow with the crate, so use `new`
    /// and the `enable_` methods for a file whose bytes must not change with an update.
    pub fn recommended() -> Self {
        let standards = Standards::of::<S>();
        let compact = !E::ASCII
            && Feature::ObjectStreams.check(V::VERSION, standards).is_ok()
            && Feature::XrefStreams.check(V::VERSION, standards).is_ok();
        OutputProfile {
            object_streams: compact,
            xref_streams: compact,
            compression: Some(FlateLevel::Default),
            profile: std::marker::PhantomData,
        }
    }
}

impl<V: PdfVersion, S: StandardFor<V>, E: Encoding> OutputProfile<V, S, E> {
    /// Compresses the streams with Flate at its default level (every version, standard and
    /// encoding allows it; in an ASCII-only file the compressed data is written in base 85). Data
    /// that is given already encoded (the data of a JPEG or a PNG file) is copied as it is.
    pub fn enable_compression(self) -> Self {
        self.enable_compression_with(FlateLevel::Default)
    }

    /// Compresses the streams with Flate at `level`: a bigger effort is slower for a smaller file.
    pub fn enable_compression_with(mut self, level: FlateLevel) -> Self {
        self.compression = Some(level);
        self
    }

    /// The configuration of the profile, for `DocumentContext::new`.
    pub fn config(self) -> WriterConfig {
        WriterConfig {
            version: V::VERSION,
            standards: Standards::of::<S>(),
            resolved: Resolved {
                ascii_only: E::ASCII,
                object_streams: self.object_streams,
                // object streams need the cross-reference stream
                xref_streams: self.xref_streams || self.object_streams,
                compression: self.compression,
            },
        }
    }

    /// A document written to `writer` with the configuration of the profile.
    pub fn build<'a, W: std::io::Write + 'a>(self, writer: W) -> DocumentContext<'a> {
        DocumentContext::new(writer, self.config())
    }
}

impl<V: AtLeast15, S: AllowsXrefStreams, E: AllowsBinary> OutputProfile<V, S, E> {
    /// Writes the cross-reference information as a stream instead of a table, which is smaller
    /// (and is binary). PDF 1.5 and later, not PDF/A-1, not in an ASCII-only file.
    pub fn enable_xref_streams(mut self) -> Self {
        self.xref_streams = true;
        self
    }
}

impl<V: AtLeast15, S: AllowsObjectStreams, E: AllowsBinary> OutputProfile<V, S, E> {
    /// Stores small objects in object streams, which makes the file smaller; this writes a
    /// cross-reference stream as well, as the object streams need it. (PDF 1.5 and later, not
    /// PDF/A-1, not in an ASCII-only file.)
    pub fn enable_object_streams(mut self) -> Self {
        self.object_streams = true;
        self
    }
}

/// A standard as a type parameter of [`OutputProfile`] has to be one that the version of the
/// profile can conform to: PDF/A-1 to -3 are based on PDF 1.4 or 1.7, PDF/A-4 on PDF 2.0.
///
/// ```compile_fail
/// use lemon_pdf::conformance::{standard::Pdfa2b, OutputProfile, V20};
/// // PDF/A-2 is not a profile of a PDF 2.0 file
/// let _ = OutputProfile::<V20, Pdfa2b>::new();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{standard::Pdfa4f, OutputProfile, V17};
/// // and PDF/A-4 is not one of a PDF 1.7 file
/// let _ = OutputProfile::<V17, Pdfa4f>::new();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{standard::Pdfa3a, OutputProfile, V14};
/// // PDF/A-3 is PDF 1.7, not 1.4
/// let _ = OutputProfile::<V14, Pdfa3a>::new();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{standard::Pdfua2, OutputProfile, V17};
/// // PDF/UA-2 is a standard of PDF 2.0
/// let _ = OutputProfile::<V17, Pdfua2>::new();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{standard::WtpdfReuse, OutputProfile, V17};
/// // and WTPDF 1.0 is one of PDF 2.0
/// let _ = OutputProfile::<V17, WtpdfReuse>::new();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{standard::Pdfua1, OutputProfile, V20};
/// // PDF/UA-1 is a standard of PDF 1.x
/// let _ = OutputProfile::<V20, Pdfua1>::new();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{standard::Pdfx4, OutputProfile, V17};
/// // PDF/X-4 is a standard of PDF 1.6
/// let _ = OutputProfile::<V17, Pdfx4>::new();
/// ```
pub trait StandardFor<V: PdfVersion>: Standard {}

macro_rules! standard_versions {
    ($($standard:ident: $($version:ident),+;)*) => {$(
        $(impl StandardFor<$version> for standard::$standard {})*
    )*};
}

standard_versions! {
    Pdfa1a: V14, V15, V16, V17;
    Pdfa1b: V14, V15, V16, V17;
    Pdfa2a: V15, V16, V17;
    Pdfa2b: V15, V16, V17;
    Pdfa2u: V15, V16, V17;
    Pdfa3a: V17;
    Pdfa3b: V17;
    Pdfa3u: V17;
    Pdfa4: V20;
    Pdfa4e: V20;
    Pdfa4f: V20;
    Pdfua1: V14, V15, V16, V17;
    Pdfua2: V20;
    WtpdfAccessibility: V20;
    WtpdfReuse: V20;
    Pdfx4: V16;
}

impl<V: AtLeast14> StandardFor<V> for NoStandard {}

#[cfg(test)]
mod tests {
    use super::standard::*;
    use super::*;

    fn context<V: PdfVersion, S: StandardFor<V>>() -> DocumentContext<'static> {
        OutputProfile::<V, S>::new().build(Vec::new())
    }

    fn error(result: std::io::Result<()>) -> ConformanceError {
        result.unwrap_err().get_ref().unwrap().downcast_ref::<ConformanceError>().unwrap().clone()
    }

    #[test]
    fn the_newer_features_need_their_version() {
        use crate::viewer_preferences::{Duplex, PrintScaling, ViewerPreferences};
        let scaling = ViewerPreferences { print_scaling: Some(PrintScaling::None), ..Default::default() };
        let duplex = ViewerPreferences { duplex: Some(Duplex::Simplex), ..Default::default() };
        let old = ViewerPreferences { fit_window: Some(true), ..Default::default() };
        let mut v14 = context::<V14, NoStandard>();
        v14.set_viewer_preferences(old.clone()).unwrap();
        assert!(v14.set_viewer_preferences(scaling.clone()).is_err());
        assert!(v14.require(Feature::SixteenBitImages).is_err());
        assert!(v14.require(Feature::IccProfileV4).is_err());
        let mut v16 = context::<V16, NoStandard>();
        v16.set_viewer_preferences(scaling).unwrap();
        assert!(v16.set_viewer_preferences(duplex.clone()).is_err());
        v16.require(Feature::SixteenBitImages).unwrap();
        v16.require(Feature::IccProfileV4).unwrap();
        context::<V17, NoStandard>().set_viewer_preferences(duplex).unwrap();
        // PDF/A-1 does not allow an ICC profile of version 4 or 16-bit images
        let pdfa1 = context::<V17, Pdfa1b>();
        assert!(matches!(
            error(pdfa1.require(Feature::IccProfileV4)),
            ConformanceError::Standard { standard: StandardClaim::PdfA(PdfAPart::Part1), .. }
        ));
        assert!(matches!(
            error(pdfa1.require(Feature::SixteenBitImages)),
            ConformanceError::Standard { standard: StandardClaim::PdfA(PdfAPart::Part1), .. }
        ));
        context::<V17, Pdfa2b>().require(Feature::SixteenBitImages).unwrap();
        context::<V17, Pdfa2b>().require(Feature::IccProfileV4).unwrap();
    }

    #[test]
    fn nothing_is_required_of_a_plain_pdf_17() {
        let context = context::<V17, NoStandard>();
        context.require(Feature::Transparency).unwrap();
        context.require(Feature::ObjectStreams).unwrap();
        context.require(Feature::UnembeddedFont).unwrap();
    }

    #[test]
    fn the_version_gates_the_features() {
        let context = context::<V14, NoStandard>();
        context.require(Feature::Transparency).unwrap();
        assert!(matches!(error(context.require(Feature::ObjectStreams)), ConformanceError::Version { .. }));
    }

    #[test]
    fn pdfa1_forbids_transparency_and_object_streams() {
        let context = context::<V17, Pdfa1b>();
        assert!(!context.object_streams());
        assert!(matches!(
            error(context.require(Feature::Transparency)),
            ConformanceError::Standard { standard: StandardClaim::PdfA(PdfAPart::Part1), .. }
        ));
        assert!(context.require(Feature::ObjectStreams).is_err());
        assert_eq!(context.pdfa_level(), Some(PdfALevel::Pdfa1b));
    }

    #[test]
    fn pdfa2_allows_transparency() {
        let context = context::<V17, Pdfa2b>();
        context.require(Feature::Transparency).unwrap();
        context.require(Feature::ObjectStreams).unwrap();
    }

    #[test]
    fn every_pdfa_level_forbids_unembedded_fonts() {
        assert!(context::<V17, Pdfa1a>().require(Feature::UnembeddedFont).is_err());
        assert!(context::<V17, Pdfa2u>().require(Feature::UnembeddedFont).is_err());
        assert!(context::<V17, Pdfa3b>().require(Feature::UnembeddedFont).is_err());
    }

    /// The traits say what `Feature::check` says, for every version, standard and encoding.
    #[test]
    fn the_capability_traits_follow_the_rules() {
        fn allowed<V: PdfVersion, S: Standard>() -> bool {
            Feature::ObjectStreams.check(V::VERSION, Standards::of::<S>()).is_ok()
        }
        fn version_allows<V: AtLeast15>() {
            assert!(Feature::ObjectStreams.min_version() <= V::VERSION);
        }
        fn standard_allows<S: AllowsObjectStreams>() {
            assert!(allowed::<V17, S>());
            assert!(Feature::XrefStreams.check(V17::VERSION, Standards::of::<S>()).is_ok());
        }
        fn standard_forbids<S: Standard>() {
            assert!(!allowed::<V17, S>());
            assert!(Feature::XrefStreams.check(V17::VERSION, Standards::of::<S>()).is_err());
        }
        version_allows::<V15>();
        version_allows::<V16>();
        version_allows::<V17>();
        assert!(Feature::ObjectStreams.min_version() > V14::VERSION);
        standard_allows::<NoStandard>();
        standard_allows::<Pdfa2a>();
        standard_allows::<Pdfa2b>();
        standard_allows::<Pdfa2u>();
        standard_allows::<Pdfa3a>();
        standard_allows::<Pdfa3b>();
        standard_allows::<Pdfa3u>();
        standard_forbids::<Pdfa1a>();
        standard_forbids::<Pdfa1b>();
        assert_eq!(V15::VERSION, Version::Pdf1_5);
        assert_eq!(V17::VERSION, Version::Pdf1_7);
    }

    /// `recommended` enables object streams exactly where the method that enables them exists.
    #[test]
    fn the_recommended_profile_is_what_the_types_allow() {
        fn recommended<V: PdfVersion, S: StandardFor<V> + AllowsEncoding<E>, E: Encoding>() -> WriterConfig {
            let config = OutputProfile::<V, S, E>::recommended().config();
            assert!(config.compression().is_some());
            config
        }
        fn supported<V: AtLeast15, S: AllowsObjectStreams + AllowsEncoding<E> + StandardFor<V>, E: AllowsBinary>() {
            let enabled = OutputProfile::<V, S, E>::new().enable_object_streams().enable_compression().config();
            assert_eq!(recommended::<V, S, E>(), enabled);
        }
        fn unsupported<V: PdfVersion, S: StandardFor<V> + AllowsEncoding<E>, E: Encoding>() {
            assert!(!recommended::<V, S, E>().object_streams());
        }
        supported::<V15, NoStandard, Binary>();
        supported::<V17, Pdfa2b, Binary>();
        supported::<V17, Pdfa3u, Binary>();
        unsupported::<V14, NoStandard, Binary>();
        unsupported::<V17, Pdfa1b, Binary>();
        unsupported::<V17, Pdfa1a, Binary>();
        unsupported::<V17, NoStandard, AsciiOnly>();
    }

    #[test]
    fn a_new_profile_has_no_optional_feature() {
        let config = OutputProfile::<V17>::new().config();
        assert!(!config.object_streams() && !config.xref_streams() && config.compression().is_none() && !config.ascii_only());
        assert_eq!(config.version(), Version::Pdf1_7);
        assert_eq!(config.pdfa_level(), None);
    }

    #[test]
    fn enabled_features_are_in_the_configuration() {
        let config = OutputProfile::<V17, Pdfa3b>::new().enable_object_streams().enable_compression().config();
        assert!(config.object_streams() && config.xref_streams() && config.compression().is_some());
        assert_eq!(config.pdfa_level(), Some(PdfALevel::Pdfa3b));
        let config = OutputProfile::<V17, NoStandard, AsciiOnly>::new().enable_compression().config();
        assert!(config.ascii_only() && config.compression().is_some() && !config.object_streams());
        assert!(!OutputProfile::<V17, Pdfa1b>::new().enable_compression().config().object_streams());
    }

    /// Whatever a profile enables, its configuration passes the rules.
    #[test]
    fn the_configuration_of_a_profile_is_always_allowed() {
        fn check<V: AtLeast15, S: AllowsObjectStreams + StandardFor<V>>() {
            let config = OutputProfile::<V, S>::new().enable_object_streams().config();
            Feature::ObjectStreams.check(config.version(), config.standards()).unwrap();
            assert!(config.object_streams());
        }
        check::<V15, NoStandard>();
        check::<V17, Pdfa2b>();
        check::<V17, Pdfa3u>();
    }

    #[test]
    fn xref_streams_can_be_on_without_object_streams() {
        let config = OutputProfile::<V15>::new().enable_xref_streams().config();
        assert!(config.xref_streams() && !config.object_streams());
        // object streams bring the cross-reference stream with them
        let config = OutputProfile::<V15>::new().enable_object_streams().config();
        assert!(config.xref_streams() && config.object_streams());
        assert!(!OutputProfile::<V17>::new().config().xref_streams());
        assert!(!OutputProfile::<V17, Pdfa1b>::recommended().config().xref_streams());
        assert!(!OutputProfile::<V17, NoStandard, AsciiOnly>::recommended().config().xref_streams());
        assert!(!OutputProfile::<V14>::recommended().config().xref_streams());
        assert!(OutputProfile::<V17>::recommended().config().xref_streams());
    }

    #[test]
    fn pdfua_and_wtpdf_forbid_unembedded_fonts_only() {
        let pdfua2 = context::<V20, Pdfua2>();
        assert_eq!(pdfua2.pdfa_level(), None);
        assert_eq!(pdfua2.standards().pdfua, Some(PdfUa::Part2));
        assert!(matches!(
            error(pdfua2.require(Feature::UnembeddedFont)),
            ConformanceError::Standard { standard: StandardClaim::PdfUa(PdfUa::Part2), .. }
        ));
        pdfua2.require(Feature::Transparency).unwrap();
        pdfua2.require(Feature::ObjectStreams).unwrap();
        pdfua2.require(Feature::AssociatedFiles).unwrap();
        // PDF/UA-1 is the standard of PDF 1.x
        assert!(matches!(
            error(context::<V17, Pdfua1>().require(Feature::UnembeddedFont)),
            ConformanceError::Standard { standard: StandardClaim::PdfUa(PdfUa::Part1), .. }
        ));
        context::<V17, Pdfua1>().require(Feature::StructureNamespaces).ok();
        assert!(context::<V17, Pdfua1>().require(Feature::StructureNamespaces).is_err());
        assert_eq!(context::<V20, WtpdfAccessibility>().standards().wtpdf, Some(Wtpdf::Accessibility));
        let reuse = context::<V20, WtpdfReuse>();
        assert_eq!(reuse.standards().wtpdf, Some(Wtpdf::Reuse));
        assert!(matches!(
            error(reuse.require(Feature::UnembeddedFont)),
            ConformanceError::Standard { standard: StandardClaim::Wtpdf(Wtpdf::Reuse), .. }
        ));
        assert_eq!(PdfUa::Part2.revision(), Some(2024));
        assert_eq!(PdfUa::Part1.revision(), None);
        assert_eq!(PdfUa::Part2.to_string(), "PDF/UA-2");
        assert_eq!(Wtpdf::Accessibility.declaration(), "http://pdfa.org/declarations/wtpdf#accessibility1.0");
        // the claims in the order that the errors check them: PDF/A, PDF/UA, WTPDF, PDF/X
        let claims: Vec<String> = Standards {
            pdfa: Some(PdfALevel::Pdfa4f),
            pdfua: Some(PdfUa::Part2),
            wtpdf: Some(Wtpdf::Accessibility),
            pdfx: Some(PdfX::X4),
        }
        .claims()
        .map(|claim| claim.to_string())
        .collect();
        assert_eq!(claims, ["PDF/A-4f", "PDF/UA-2", "WTPDF 1.0 accessibility", "PDF/X-4"]);
    }

    #[test]
    fn the_compression_level_is_in_the_configuration() {
        use crate::stream::StreamFilter;
        assert_eq!(OutputProfile::<V17>::new().enable_compression().config().compression(), Some(FlateLevel::Default));
        let context = OutputProfile::<V17>::new().enable_compression_with(FlateLevel::Best).build(Vec::new());
        assert_eq!(context.stream_filter(), Some(StreamFilter::Deflate(FlateLevel::Best)));
        assert_eq!(OutputProfile::<V17>::recommended().config().compression(), Some(FlateLevel::Default));
    }
}
