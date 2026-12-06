//! The features of PDF that depend on the version of the file or on the standard (PDF/A) that it
//! conforms to, and the errors that writing them gives.
//!
//! The rules are in one place: [`Feature::min_version`] and [`Feature::pdfa_reason`]. The code that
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
}

impl fmt::Display for PdfAPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PDF/A-{}", match self { PdfAPart::Part1 => 1, PdfAPart::Part2 => 2, PdfAPart::Part3 => 3 })
    }
}

impl PdfAPart {
    /// The number of the part: 1, 2 or 3.
    pub fn number(self) -> u8 {
        match self {
            PdfAPart::Part1 => 1,
            PdfAPart::Part2 => 2,
            PdfAPart::Part3 => 3,
        }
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
        }
    }

    pub const fn conformance(self) -> PdfAConformance {
        match self {
            PdfALevel::Pdfa1a | PdfALevel::Pdfa2a | PdfALevel::Pdfa3a => PdfAConformance::A,
            PdfALevel::Pdfa1b | PdfALevel::Pdfa2b | PdfALevel::Pdfa3b => PdfAConformance::B,
            PdfALevel::Pdfa2u | PdfALevel::Pdfa3u => PdfAConformance::U,
        }
    }

    /// Whether the level needs a tagged PDF (level A). The writer does not check that the
    /// document has a structure tree.
    pub const fn needs_tags(self) -> bool {
        matches!(self.conformance(), PdfAConformance::A)
    }
}

impl fmt::Display for PdfALevel {
    /// As the standard says it: `PDF/A-2b`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.part(), self.conformance().to_string().to_ascii_lowercase())
    }
}

impl std::str::FromStr for PdfALevel {
    type Err = String;

    /// `1b`, `2U`, `3a`; the case does not matter, and a leading `pdfa-` or `pdf/a-` is allowed.
    fn from_str(text: &str) -> Result<Self, String> {
        let lower = text.trim().to_ascii_lowercase();
        let digits = lower.strip_prefix("pdf/a-").or_else(|| lower.strip_prefix("pdfa-")).unwrap_or(&lower);
        let mut chars = digits.chars();
        let part = match chars.next() {
            Some('1') => PdfAPart::Part1,
            Some('2') => PdfAPart::Part2,
            Some('3') => PdfAPart::Part3,
            _ => return Err(format!("`{text}` is not a level of PDF/A (1a, 1b, 2a, 2b, 2u, 3a, 3b or 3u)")),
        };
        let conformance = match chars.next() {
            Some('a') => PdfAConformance::A,
            Some('b') => PdfAConformance::B,
            Some('u') => PdfAConformance::U,
            _ => return Err(format!("`{text}` is not a level of PDF/A (1a, 1b, 2a, 2b, 2u, 3a, 3b or 3u)")),
        };
        if chars.next().is_some() {
            return Err(format!("`{text}` is not a level of PDF/A (1a, 1b, 2a, 2b, 2u, 3a, 3b or 3u)"));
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
        })
    }
}

/// Something that a document can have that not every version or standard allows.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Feature {
    /// Constant opacity other than 1, a blend mode other than `Normal`, a soft mask,
    /// a transparency group or an image with an alpha channel.
    Transparency,
    /// Objects stored in object streams, with a cross-reference stream.
    ObjectStreams,
    /// A font whose program is not in the file (the 14 standard fonts of `BuiltInFont`).
    UnembeddedFont,
}

impl Feature {
    /// The name that the errors give.
    pub fn name(self) -> &'static str {
        match self {
            Feature::Transparency => "transparency",
            Feature::ObjectStreams => "object streams",
            Feature::UnembeddedFont => "a font that is not embedded",
        }
    }

    /// The first version of PDF that has the feature.
    pub fn min_version(self) -> Version {
        match self {
            Feature::Transparency => Version::Pdf1_4,
            Feature::ObjectStreams => Version::Pdf1_5,
            Feature::UnembeddedFont => Version::Pdf1_4,
        }
    }

    /// Why `part` does not allow the feature, or `None` if it does.
    pub fn pdfa_reason(self, part: PdfAPart) -> Option<&'static str> {
        match (self, part) {
            // ISO 19005-1, 6.4
            (Feature::Transparency, PdfAPart::Part1) => Some("ISO 19005-1, 6.4 forbids transparency"),
            // ISO 19005-1, 6.1.4
            (Feature::ObjectStreams, PdfAPart::Part1) => {
                Some("ISO 19005-1, 6.1.4 forbids object streams and cross-reference streams")
            }
            // ISO 19005-1, 6.3.4, and the same in the later parts
            (Feature::UnembeddedFont, _) => Some("all fonts have to be embedded (ISO 19005, 6.3.4 / 6.2.11.4.1)"),
            _ => None,
        }
    }
}

/// Why a feature may not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConformanceError {
    /// The version of the file is older than the one that has the feature.
    Version { feature: Feature, required: Version, actual: Version },
    /// The standard that the file is written for does not allow the feature.
    PdfA { feature: Feature, part: PdfAPart, reason: &'static str },
}

impl fmt::Display for ConformanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConformanceError::Version { feature, required, actual } => {
                write!(f, "{} needs PDF {}, the file is PDF {}", feature.name(), required, actual)
            }
            ConformanceError::PdfA { feature, part, reason } => {
                write!(f, "{} is not allowed in {}: {}", feature.name(), part, reason)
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
    /// Whether a file of `version`, written for `pdfa` (if it is), may have the feature.
    pub fn check(self, version: Version, pdfa: Option<PdfAPart>) -> Result<(), ConformanceError> {
        let required = self.min_version();
        if version < required {
            return Err(ConformanceError::Version { feature: self, required, actual: version });
        }
        if let Some(part) = pdfa {
            if let Some(reason) = self.pdfa_reason(part) {
                return Err(ConformanceError::PdfA { feature: self, part, reason });
            }
        }
        Ok(())
    }
}

/// What the profile of a document comes to, as the writer uses it.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct Resolved {
    pub ascii_only: bool,
    pub object_streams: bool,
    pub compress_streams: bool,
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
pub struct OutputConfig {
    version: Version,
    pdfa: Option<PdfALevel>,
    preferences: Preferences,
    resolved: Resolved,
}

impl OutputConfig {
    /// What the profile was asked to prefer.
    pub fn preferences(&self) -> Preferences {
        self.preferences
    }

    /// The version of the file.
    pub fn version(&self) -> Version {
        self.version
    }

    /// The level of PDF/A that the file is written for, if it is.
    pub fn pdfa_level(&self) -> Option<PdfALevel> {
        self.pdfa
    }

    /// Whether the file has only ASCII bytes.
    pub fn ascii_only(&self) -> bool {
        self.resolved.ascii_only
    }

    /// Whether the objects are stored in object streams (with a cross-reference stream): the
    /// preference, as far as the profile allows it.
    pub fn object_streams(&self) -> bool {
        self.resolved.object_streams
    }

    /// Whether the streams are compressed: the preference for their encoding.
    pub fn compress_streams(&self) -> bool {
        self.resolved.compress_streams
    }
}

impl<'a> DocumentContext<'a> {
    /// A document written to `writer` with the configuration `config`: the features that its
    /// version or its level of PDF/A do not allow are errors. This does not write anything (the
    /// XMP metadata and the output intent are the caller's: see `set_xmp` and
    /// `add_output_intent`).
    pub fn new<W: 'a + std::io::Write>(writer: W, config: OutputConfig) -> Self {
        let mut context = Self::from_writer(writer, config.version);
        context.resolved = config.resolved;
        context.preferences = config.preferences;
        context.pdfa = config.pdfa.map(PdfALevel::part);
        context.pdfa_level = config.pdfa;
        context
    }

    /// The level of PDF/A that the document is written for, if it is.
    pub fn pdfa_level(&self) -> Option<PdfALevel> {
        self.pdfa_level
    }

    /// What the configuration of the document was asked to prefer.
    pub fn preferences(&self) -> Preferences {
        self.preferences
    }

    /// The part of PDF/A that the document is written for, if it is.
    pub fn pdfa(&self) -> Option<PdfAPart> {
        self.pdfa
    }

    /// Whether the file has only ASCII bytes.
    pub fn ascii_only(&self) -> bool {
        self.resolved.ascii_only
    }

    /// Whether the objects are stored in object streams (with a cross-reference stream).
    pub fn object_streams(&self) -> bool {
        self.resolved.object_streams
    }

    /// The filter that the streams of the document are written with: what the streams do not have
    /// a reason to be written differently get (`None` is without compression).
    pub fn stream_filter(&self) -> Option<crate::stream::StreamFilter> {
        self.resolved.compress_streams.then_some(crate::stream::StreamFilter::Deflate)
    }

    /// A stream of `bytes`, compressed if the document compresses its streams.
    pub fn encoded_stream<D>(&self, dict: D, bytes: &[u8]) -> std::io::Result<crate::stream::Stream<D>> {
        match self.stream_filter() {
            Some(_) => crate::stream::Stream::deflated(dict, bytes),
            None => Ok(crate::stream::Stream::new(dict, bytes.to_vec())),
        }
    }

    /// Fails if the version of the file or the PDF/A part of the document does not allow `feature`.
    /// Call it before writing anything that has the feature.
    pub fn require(&self, feature: Feature) -> std::io::Result<()> {
        Ok(feature.check(self.version, self.pdfa)?)
    }

    /// Whether the version of the file and the PDF/A part of the document allow `feature`: the
    /// question to ask before choosing how to draw something, where `require` is what fails.
    pub fn allows(&self, feature: Feature) -> bool {
        feature.check(self.version, self.pdfa).is_ok()
    }
}

/// A version of PDF as a type, for [`OutputProfile`].
pub trait PdfVersion {
    /// The version.
    const VERSION: Version;
}

macro_rules! versions {
    ($($(#[$doc:meta])* $name:ident = $version:ident;)*) => {$(
        $(#[$doc])*
        #[derive(Debug, Copy, Clone)]
        pub enum $name {}
        impl PdfVersion for $name {
            const VERSION: Version = Version::$version;
        }
    )*};
}

versions! {
    /// PDF 1.4.
    V14 = Pdf1_4;
    /// PDF 1.5.
    V15 = Pdf1_5;
    /// PDF 1.6.
    V16 = Pdf1_6;
    /// PDF 1.7.
    V17 = Pdf1_7;
}

/// A standard that a document conforms to, as a type, for [`OutputProfile`].
pub trait Standard {
    /// The level of PDF/A, if it is one.
    const PDFA: Option<PdfALevel>;
}

/// No standard: only the version limits what the document may have.
#[derive(Debug, Copy, Clone)]
pub enum NoStandard {}

impl Standard for NoStandard {
    const PDFA: Option<PdfALevel> = None;
}

/// The levels of PDF/A as types, for [`OutputProfile`]: `standard::Pdfa2b` is the type of
/// `PdfALevel::Pdfa2b`.
pub mod standard {
    use super::{PdfALevel, Standard};

    macro_rules! levels {
        ($($(#[$doc:meta])* $name:ident;)*) => {$(
            $(#[$doc])*
            #[derive(Debug, Copy, Clone)]
            pub enum $name {}
            impl Standard for $name {
                const PDFA: Option<PdfALevel> = Some(PdfALevel::$name);
            }
        )*};
    }

    levels! {
        /// PDF/A-1a (ISO 19005-1): tagged.
        Pdfa1a;
        /// PDF/A-1b (ISO 19005-1).
        Pdfa1b;
        /// PDF/A-2a (ISO 19005-2): tagged.
        Pdfa2a;
        /// PDF/A-2b (ISO 19005-2).
        Pdfa2b;
        /// PDF/A-2u (ISO 19005-2): text in Unicode.
        Pdfa2u;
        /// PDF/A-3a (ISO 19005-3): tagged.
        Pdfa3a;
        /// PDF/A-3b (ISO 19005-3).
        Pdfa3b;
        /// PDF/A-3u (ISO 19005-3): text in Unicode.
        Pdfa3u;
    }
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

/// The settings of a document that decide what it may have, as types, and the preferences that
/// are made within them. This is the only way to make an [`OutputConfig`], so a document is
/// always written with a configuration that is valid.
///
/// The writer uses what the profile allows: object streams (PDF 1.5 and later, not in PDF/A-1,
/// not in an ASCII-only file) are used when the types allow them, and the streams are compressed.
/// The preferences ask for less, which is always valid:
///
/// ```
/// use lemon_pdf::conformance::{standard::Pdfa2b, ObjectStreamPreference, OutputProfile, V17};
/// let context = OutputProfile::<V17, Pdfa2b>::new().build(Vec::new());
/// assert!(context.object_streams());
/// let profile = OutputProfile::<V17, Pdfa2b>::new().prefer_object_streams(ObjectStreamPreference::Never);
/// let context = profile.build(Vec::new());
/// assert!(!context.object_streams());
/// ```
///
/// [`config`](Self::config) has no type parameters, so the types do not spread through the rest
/// of the API.
///
/// The PDF/A levels have rules that are not about the features that are checked here (the XMP
/// metadata, the output intent); the profile does not write those.
#[derive(Debug)]
pub struct OutputProfile<V: PdfVersion, S: Standard = NoStandard, E: Encoding = Binary> {
    preferences: Preferences,
    profile: std::marker::PhantomData<(V, S, E)>,
}

/// Whether to store objects in object streams (with a cross-reference stream).
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Hash)]
pub enum ObjectStreamPreference {
    /// Use them where the version, the standard and the encoding of the profile allow them.
    #[default]
    WhenAllowed,
    /// Never: the file has a cross-reference table, which is readable and a little bigger.
    Never,
}

/// How to encode the streams of the file.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Hash)]
pub enum StreamEncodingPreference {
    /// Compress them with Flate. Data that is given already encoded (the data of a JPEG or a PNG
    /// file) is copied as it is.
    #[default]
    Compressed,
    /// Write them as they are, which makes the file readable in a text editor and bigger. (An
    /// ASCII-only file still encodes them in base 85.)
    Uncompressed,
}

/// What the program prefers about how the file is written, as far as the profile allows it.
/// A preference is always valid, because it asks for less than the types allow or for what they
/// do; it is kept in the [`OutputConfig`], next to what the profile comes to
/// (`OutputConfig::object_streams` and the like).
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Preferences {
    pub object_streams: ObjectStreamPreference,
    pub stream_encoding: StreamEncodingPreference,
}

impl<V: PdfVersion, S: Standard, E: Encoding> Default for OutputProfile<V, S, E> {
    fn default() -> Self {
        OutputProfile { preferences: Preferences::default(), profile: std::marker::PhantomData }
    }
}

impl<V: PdfVersion, S: Standard, E: Encoding> OutputProfile<V, S, E> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the preference for object streams.
    pub fn prefer_object_streams(mut self, preference: ObjectStreamPreference) -> Self {
        self.preferences.object_streams = preference;
        self
    }

    /// Sets the preference for the encoding of the streams.
    pub fn prefer_stream_encoding(mut self, preference: StreamEncodingPreference) -> Self {
        self.preferences.stream_encoding = preference;
        self
    }

    /// The configuration of the profile, for `DocumentContext::new`.
    pub fn config(self) -> OutputConfig {
        let ascii_only = E::ASCII;
        let object_streams = !ascii_only
            && match self.preferences.object_streams {
                ObjectStreamPreference::Never => false,
                ObjectStreamPreference::WhenAllowed => {
                    Feature::ObjectStreams.check(V::VERSION, S::PDFA.map(PdfALevel::part)).is_ok()
                }
            };
        let compress_streams = self.preferences.stream_encoding == StreamEncodingPreference::Compressed;
        OutputConfig {
            version: V::VERSION,
            pdfa: S::PDFA,
            preferences: self.preferences,
            resolved: Resolved { ascii_only, object_streams, compress_streams },
        }
    }

    /// A document written to `writer` with the configuration of the profile.
    pub fn build<'a, W: std::io::Write + 'a>(self, writer: W) -> DocumentContext<'a> {
        DocumentContext::new(writer, self.config())
    }
}

#[cfg(test)]
mod tests {
    use super::standard::*;
    use super::*;

    fn context<V: PdfVersion, S: Standard>() -> DocumentContext<'static> {
        OutputProfile::<V, S>::new().build(Vec::new())
    }

    fn error(result: std::io::Result<()>) -> ConformanceError {
        result.unwrap_err().get_ref().unwrap().downcast_ref::<ConformanceError>().unwrap().clone()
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
        assert!(!context.object_streams(), "object streams are off before PDF 1.5");
    }

    #[test]
    fn pdfa1_forbids_transparency_and_object_streams() {
        let context = context::<V17, Pdfa1b>();
        assert!(!context.object_streams());
        assert!(matches!(error(context.require(Feature::Transparency)), ConformanceError::PdfA { part: PdfAPart::Part1, .. }));
        assert!(context.require(Feature::ObjectStreams).is_err());
        assert_eq!(context.pdfa_level(), Some(PdfALevel::Pdfa1b));
    }

    #[test]
    fn pdfa2_allows_transparency() {
        let context = context::<V17, Pdfa2b>();
        assert!(context.object_streams());
        context.require(Feature::Transparency).unwrap();
        context.require(Feature::ObjectStreams).unwrap();
    }

    #[test]
    fn every_pdfa_level_forbids_unembedded_fonts() {
        assert!(context::<V17, Pdfa1a>().require(Feature::UnembeddedFont).is_err());
        assert!(context::<V17, Pdfa2u>().require(Feature::UnembeddedFont).is_err());
        assert!(context::<V17, Pdfa3b>().require(Feature::UnembeddedFont).is_err());
    }

    /// The configuration uses object streams exactly when the rules allow them and the encoding is
    /// binary, for every version, standard and encoding.
    #[test]
    fn object_streams_follow_the_rules() {
        fn check<V: PdfVersion, S: Standard, E: Encoding>() {
            let allowed = Feature::ObjectStreams.check(V::VERSION, S::PDFA.map(PdfALevel::part)).is_ok() && !E::ASCII;
            assert_eq!(OutputProfile::<V, S, E>::new().config().object_streams(), allowed);
            assert!(!OutputProfile::<V, S, E>::new().prefer_object_streams(ObjectStreamPreference::Never).config().object_streams());
        }
        fn each_standard<V: PdfVersion, E: Encoding>() {
            check::<V, NoStandard, E>();
            check::<V, Pdfa1a, E>();
            check::<V, Pdfa1b, E>();
            check::<V, Pdfa2a, E>();
            check::<V, Pdfa2b, E>();
            check::<V, Pdfa2u, E>();
            check::<V, Pdfa3a, E>();
            check::<V, Pdfa3b, E>();
            check::<V, Pdfa3u, E>();
        }
        fn each_encoding<V: PdfVersion>() {
            each_standard::<V, Binary>();
            each_standard::<V, AsciiOnly>();
        }
        each_encoding::<V14>();
        each_encoding::<V15>();
        each_encoding::<V16>();
        each_encoding::<V17>();
        assert_eq!(V15::VERSION, Version::Pdf1_5);
        assert_eq!(V17::VERSION, Version::Pdf1_7);
    }

    #[test]
    fn a_profile_makes_the_configuration_of_its_types() {
        let config = OutputProfile::<V17, Pdfa1b>::new().config();
        assert_eq!(config.pdfa_level(), Some(PdfALevel::Pdfa1b));
        assert!(!config.object_streams());
        assert!(OutputProfile::<V17>::new().config().object_streams());
        assert!(!OutputProfile::<V17>::new().prefer_object_streams(ObjectStreamPreference::Never).config().object_streams());
        assert!(!OutputProfile::<V14>::new().config().object_streams());
        assert!(OutputProfile::<V15, Pdfa3b>::new().config().object_streams());
        assert!(OutputProfile::<V17, NoStandard, AsciiOnly>::new().config().ascii_only());
        assert!(!OutputProfile::<V17, NoStandard, AsciiOnly>::new().config().object_streams());
        assert!(OutputProfile::<V17>::new().config().compress_streams());
        let config = OutputProfile::<V17>::new()
            .prefer_stream_encoding(StreamEncodingPreference::Uncompressed)
            .prefer_object_streams(ObjectStreamPreference::Never)
            .config();
        assert!(!config.compress_streams() && !config.object_streams());
        // the preferences are kept, whatever the profile comes to
        assert_eq!(config.preferences().stream_encoding, StreamEncodingPreference::Uncompressed);
        assert_eq!(config.preferences().object_streams, ObjectStreamPreference::Never);
        let ascii = OutputProfile::<V17, NoStandard, AsciiOnly>::new().config();
        assert_eq!(ascii.preferences().object_streams, ObjectStreamPreference::WhenAllowed);
        assert!(!ascii.object_streams());
    }
}
