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
    /// Another choice that was made excludes the feature.
    Conflict { feature: Feature, reason: &'static str },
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
            ConformanceError::Conflict { feature, reason } => {
                write!(f, "{} cannot be used with {}", feature.name(), reason)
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

/// A choice about how the file is written, as the caller states it.
///
/// `Auto` lets the writer pick: it takes the feature when the version and the standard of the
/// document allow it. `On` and `Off` are decisions: `On` for a feature that is not allowed is an
/// error (see [`WriteOptions`]), `Off` never is.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Hash)]
pub enum Choice {
    #[default]
    Auto,
    On,
    Off,
}

/// The choices about how a document is written that do not change what it says.
///
/// The options are what the caller asked for; what is written follows from them and from the
/// version and the PDF/A part of the document (the `DocumentContext::object_streams` and so on
/// give the result). A combination that cannot be written is an error when it is set, not when
/// the file is written: `set_options` and `set_pdfa` both fail and leave the document as it was.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct WriteOptions {
    /// Store small objects in object streams and write a cross-reference stream.
    pub object_streams: Choice,
    /// Write a file that has only ASCII bytes, which can be sent through channels that are not
    /// binary safe: every stream is encoded in base 85 (after the other encoding, if it has one),
    /// the header has no binary marker, and the objects are not stored in object streams and the
    /// cross-reference stream is a table (both are binary). `Auto` is off. Forcing object streams
    /// on at the same time is an error.
    pub ascii_only: Choice,
    /// Compress the streams (content streams, images, ICC profiles, object streams, ...) with Flate.
    /// `Auto` does. Data that is given already encoded (the data of a JPEG or PNG file) is copied
    /// as it is, whatever this says.
    pub compress_streams: Choice,
}

impl Choice {
    /// What the choice comes to for `feature`.
    fn resolve(self, feature: Feature, version: Version, pdfa: Option<PdfAPart>) -> Result<bool, ConformanceError> {
        match self {
            Choice::Off => Ok(false),
            Choice::On => feature.check(version, pdfa).map(|()| true),
            Choice::Auto => Ok(feature.check(version, pdfa).is_ok()),
        }
    }
}

/// What the options come to for a document.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct Resolved {
    pub ascii_only: bool,
    pub object_streams: bool,
    pub compress_streams: bool,
}

impl WriteOptions {
    /// Sets whether objects are stored in object streams.
    pub fn with_object_streams(mut self, choice: Choice) -> Self {
        self.object_streams = choice;
        self
    }

    /// Sets whether the file has only ASCII bytes.
    pub fn with_ascii_only(mut self, choice: Choice) -> Self {
        self.ascii_only = choice;
        self
    }

    /// Sets whether the streams are compressed.
    pub fn with_compression(mut self, choice: Choice) -> Self {
        self.compress_streams = choice;
        self
    }

    pub(crate) fn resolve(&self, version: Version, pdfa: Option<PdfAPart>) -> Result<Resolved, ConformanceError> {
        let ascii_only = self.ascii_only == Choice::On;
        let object_streams = if ascii_only {
            if self.object_streams == Choice::On {
                return Err(ConformanceError::Conflict {
                    feature: Feature::ObjectStreams,
                    reason: "ASCII-only output (object streams and the cross-reference stream are binary)",
                });
            }
            false
        } else {
            self.object_streams.resolve(Feature::ObjectStreams, version, pdfa)?
        };
        Ok(Resolved {
            ascii_only,
            object_streams,
            // nothing that is supported forbids it
            compress_streams: self.compress_streams != Choice::Off,
        })
    }
}

impl<'a> DocumentContext<'a> {
    /// A document written to `writer` with `options`, for the level `pdfa` of PDF/A if there is
    /// one: the features that the level does not allow are errors, and the choices that are `Auto`
    /// are made as the level allows (object streams are off for part 1).
    ///
    /// Fails if an option has been set to a value that the version or the level does not allow.
    /// The options and the level are fixed from here on, so no file is written with other ones
    /// than the ones that were checked. This does not write anything (the XMP metadata and the
    /// output intent are the caller's: see `set_xmp` and `add_output_intent`).
    pub fn with_options<W: 'a + std::io::Write>(
        writer: W,
        version: Version,
        options: WriteOptions,
        pdfa: Option<PdfALevel>,
    ) -> std::io::Result<Self> {
        let part = pdfa.map(PdfALevel::part);
        let resolved = options.resolve(version, part)?;
        let mut context = Self::with_writer(writer, version)?;
        context.resolved = resolved;
        context.options = options;
        context.pdfa = part;
        context.pdfa_level = pdfa;
        Ok(context)
    }

    /// Whether the streams that are written from now on are compressed (`Auto` is as the
    /// document's options say). Compression is the one option that may change while the
    /// document is written: it is allowed by every version and standard.
    pub fn set_compression(&mut self, choice: Choice) {
        self.options.compress_streams = choice;
        self.resolved.compress_streams = choice != Choice::Off;
    }

    #[cfg(test)]
    fn set_pdfa(&mut self, part: PdfAPart) -> std::io::Result<()> {
        let resolved = self.options.resolve(self.version, Some(part))?;
        self.pdfa = Some(part);
        self.pdfa_level = self.pdfa_level.filter(|level| level.part() == part);
        self.resolved = resolved;
        Ok(())
    }

    #[cfg(test)]
    fn set_options(&mut self, options: WriteOptions) -> std::io::Result<()> {
        let resolved = options.resolve(self.version, self.pdfa)?;
        self.resolved = resolved;
        self.options = options;
        Ok(())
    }

    /// The level of PDF/A that the document is written for, if it was given one.
    pub fn pdfa_level(&self) -> Option<PdfALevel> {
        self.pdfa_level
    }

    /// The part of PDF/A that the document is written for, if it is.
    pub fn pdfa(&self) -> Option<PdfAPart> {
        self.pdfa
    }

    /// Whether the file has only ASCII bytes.
    pub fn ascii_only(&self) -> bool {
        self.resolved.ascii_only
    }

    /// The options as they were set.
    pub fn options(&self) -> WriteOptions {
        self.options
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
}

/// A standard that a document conforms to, as a type, for [`OutputProfile`].
pub trait Standard {
    /// The part of PDF/A, if it is one.
    const PDFA: Option<PdfAPart>;
}

/// No standard: only the version limits what the document may have.
#[derive(Debug, Copy, Clone)]
pub enum NoStandard {}
/// PDF/A-1 (ISO 19005-1).
#[derive(Debug, Copy, Clone)]
pub enum PdfA1 {}
/// PDF/A-2 (ISO 19005-2).
#[derive(Debug, Copy, Clone)]
pub enum PdfA2 {}
/// PDF/A-3 (ISO 19005-3).
#[derive(Debug, Copy, Clone)]
pub enum PdfA3 {}

impl Standard for NoStandard {
    const PDFA: Option<PdfAPart> = None;
}
impl Standard for PdfA1 {
    const PDFA: Option<PdfAPart> = Some(PdfAPart::Part1);
}
impl Standard for PdfA2 {
    const PDFA: Option<PdfAPart> = Some(PdfAPart::Part2);
}
impl Standard for PdfA3 {
    const PDFA: Option<PdfAPart> = Some(PdfAPart::Part3);
}

/// The standards that allow object streams (the version has to as well: `AtLeast15`).
pub trait AllowsObjectStreams: Standard {}
impl AllowsObjectStreams for NoStandard {}
impl AllowsObjectStreams for PdfA2 {}
impl AllowsObjectStreams for PdfA3 {}

/// How the bytes of the file may look, as a type, for [`OutputProfile`].
pub trait Encoding {
    /// Whether the file may only have ASCII bytes.
    const ASCII: bool;
}

/// The file may have any bytes (the default).
#[derive(Debug, Copy, Clone)]
pub enum Binary {}
/// The file has only ASCII bytes (see `WriteOptions::ascii_only`).
#[derive(Debug, Copy, Clone)]
pub enum AsciiOnly {}

impl Encoding for Binary {
    const ASCII: bool = false;
}
impl Encoding for AsciiOnly {
    const ASCII: bool = true;
}

/// The encodings that may have binary data, like object streams.
pub trait AllowsBinary: Encoding {}
impl AllowsBinary for Binary {}

/// The settings of a document that decide what it may have, as types, and the choices that are
/// made within them. A choice that the version and standard do not allow is a type error, because
/// the method that forces it is only there when they allow it:
///
/// ```
/// use lemon_pdf::conformance::{OutputProfile, PdfA2, V17};
/// let context = OutputProfile::<V17, PdfA2>::new().force_object_streams().build(Vec::new()).unwrap();
/// assert!(context.object_streams());
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{OutputProfile, PdfA1, V17};
/// // PDF/A-1 has no object streams
/// let _ = OutputProfile::<V17, PdfA1>::new().force_object_streams();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{AsciiOnly, OutputProfile, PdfA2, V17};
/// // object streams are binary
/// let _ = OutputProfile::<V17, PdfA2, AsciiOnly>::new().force_object_streams();
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{OutputProfile, V14};
/// // object streams are a feature of PDF 1.5
/// let _ = OutputProfile::<V14>::new().force_object_streams();
/// ```
///
/// Only what decides validity is in the type; the choices that are always allowed are values
/// ([`WriteOptions`]). `build` returns the ordinary [`DocumentContext`], so the types do not
/// spread through the rest of the API. When the profile is only known when the program runs, use
/// `DocumentContext::set_pdfa` and `set_options`, which check the same rules at runtime.
///
/// The PDF/A parts have rules that are not about the features that are checked here (the XMP
/// metadata, the output intent); the profile does not write those.
#[derive(Debug)]
pub struct OutputProfile<V: PdfVersion, S: Standard = NoStandard, E: Encoding = Binary> {
    options: WriteOptions,
    profile: std::marker::PhantomData<(V, S, E)>,
}

impl<V: PdfVersion, S: Standard, E: Encoding> Default for OutputProfile<V, S, E> {
    fn default() -> Self {
        OutputProfile { options: WriteOptions::default(), profile: std::marker::PhantomData }
    }
}

impl<V: PdfVersion, S: Standard, E: Encoding> OutputProfile<V, S, E> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Never uses object streams, whatever the profile allows.
    pub fn without_object_streams(mut self) -> Self {
        self.options.object_streams = Choice::Off;
        self
    }

    /// Does not compress the streams, which makes the file readable in a text editor and bigger.
    pub fn without_compression(mut self) -> Self {
        self.options.compress_streams = Choice::Off;
        self
    }

    /// Writes the document to `writer`.
    pub fn build<'a, W: std::io::Write + 'a>(self, writer: W) -> std::io::Result<DocumentContext<'a>> {
        let mut options = self.options;
        if E::ASCII {
            options.ascii_only = Choice::On;
        }
        // the options of a profile are allowed by its types, so this does not fail
        // the profile does not say more than the part, so the file is of its level B (the rules
        // of the writer are those of the part; for the level A or U use `with_options`)
        let level = S::PDFA.map(|part| match part {
            PdfAPart::Part1 => PdfALevel::Pdfa1b,
            PdfAPart::Part2 => PdfALevel::Pdfa2b,
            PdfAPart::Part3 => PdfALevel::Pdfa3b,
        });
        DocumentContext::with_options(writer, V::VERSION, options, level)
    }
}

impl<V: AtLeast15, S: AllowsObjectStreams, E: AllowsBinary> OutputProfile<V, S, E> {
    /// Always uses object streams (the default is to use them where the profile allows).
    pub fn force_object_streams(mut self) -> Self {
        self.options.object_streams = Choice::On;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(version: Version) -> DocumentContext<'static> {
        DocumentContext::with_writer(Vec::new(), version).unwrap()
    }

    fn error(result: std::io::Result<()>) -> ConformanceError {
        result.unwrap_err().get_ref().unwrap().downcast_ref::<ConformanceError>().unwrap().clone()
    }

    #[test]
    fn nothing_is_required_of_a_plain_pdf_17() {
        let context = context(Version::Pdf1_7);
        context.require(Feature::Transparency).unwrap();
        context.require(Feature::ObjectStreams).unwrap();
        context.require(Feature::UnembeddedFont).unwrap();
    }

    #[test]
    fn the_version_gates_the_features() {
        let context = context(Version::Pdf1_4);
        context.require(Feature::Transparency).unwrap();
        assert!(matches!(error(context.require(Feature::ObjectStreams)), ConformanceError::Version { .. }));
        assert!(!context.object_streams(), "object streams are off before PDF 1.5");
    }

    #[test]
    fn pdfa1_forbids_transparency_and_object_streams() {
        let mut context = context(Version::Pdf1_7);
        context.set_pdfa(PdfAPart::Part1).unwrap();
        assert!(!context.object_streams());
        assert!(matches!(error(context.require(Feature::Transparency)), ConformanceError::PdfA { part: PdfAPart::Part1, .. }));
        assert!(context.require(Feature::ObjectStreams).is_err());
    }

    #[test]
    fn pdfa2_allows_transparency() {
        let mut context = context(Version::Pdf1_7);
        context.set_pdfa(PdfAPart::Part2).unwrap();
        assert!(context.object_streams());
        context.require(Feature::Transparency).unwrap();
        context.require(Feature::ObjectStreams).unwrap();
    }

    #[test]
    fn every_pdfa_part_forbids_unembedded_fonts() {
        for part in [PdfAPart::Part1, PdfAPart::Part2, PdfAPart::Part3] {
            let mut context = context(Version::Pdf1_7);
            context.set_pdfa(part).unwrap();
            assert!(context.require(Feature::UnembeddedFont).is_err(), "{part}");
        }
    }

    #[test]
    fn auto_follows_the_document_and_explicit_choices_are_checked() {
        let mut context = context(Version::Pdf1_7);
        assert!(context.object_streams());
        context.set_options(WriteOptions::default().with_object_streams(Choice::Off)).unwrap();
        assert!(!context.object_streams());
        // an explicit `On` that the part does not allow is refused, and nothing changes
        context.set_options(WriteOptions::default().with_object_streams(Choice::On)).unwrap();
        let before = context.options();
        assert!(context.set_pdfa(PdfAPart::Part1).is_err());
        assert_eq!(context.pdfa(), None);
        assert_eq!(context.options(), before);
        assert!(context.object_streams());
        // the same in the other order
        let mut context = self::context(Version::Pdf1_7);
        context.set_pdfa(PdfAPart::Part1).unwrap();
        assert!(matches!(
            error(context.set_options(WriteOptions::default().with_object_streams(Choice::On))),
            ConformanceError::PdfA { feature: Feature::ObjectStreams, .. }
        ));
        assert!(!context.object_streams());
    }

    #[test]
    fn the_pdfa_part_can_be_changed_and_auto_follows() {
        let mut context = context(Version::Pdf1_7);
        context.set_pdfa(PdfAPart::Part1).unwrap();
        assert!(!context.object_streams());
        context.set_pdfa(PdfAPart::Part2).unwrap();
        assert!(context.object_streams());
    }

    /// The traits say what `Feature::check` says, for every version and standard.
    #[test]
    fn the_capability_traits_follow_the_rules() {
        fn allowed<V: PdfVersion, S: Standard>() -> bool {
            Feature::ObjectStreams.check(V::VERSION, S::PDFA).is_ok()
        }
        fn version_allows<V: AtLeast15>() {
            assert!(Feature::ObjectStreams.min_version() <= V::VERSION);
        }
        fn standard_allows<S: AllowsObjectStreams>() {
            assert!(allowed::<V17, S>());
        }
        // every version and standard is in one of the two lists
        version_allows::<V15>();
        version_allows::<V16>();
        version_allows::<V17>();
        assert!(Feature::ObjectStreams.min_version() > V14::VERSION);
        standard_allows::<NoStandard>();
        standard_allows::<PdfA2>();
        standard_allows::<PdfA3>();
        assert!(!allowed::<V17, PdfA1>());
        // a rung of the ladder is the version it is named for
        assert_eq!(V15::VERSION, Version::Pdf1_5);
        assert_eq!(V17::VERSION, Version::Pdf1_7);
    }

    #[test]
    fn a_profile_makes_the_document_of_its_types() {
        let context = OutputProfile::<V17, PdfA1>::new().build(Vec::new()).unwrap();
        assert_eq!(context.pdfa(), Some(PdfAPart::Part1));
        assert!(!context.object_streams());
        let context = OutputProfile::<V17>::new().without_object_streams().build(Vec::new()).unwrap();
        assert!(!context.object_streams());
        assert!(OutputProfile::<V17>::new().build(Vec::new()).unwrap().object_streams());
        assert!(!OutputProfile::<V14>::new().build(Vec::new()).unwrap().object_streams());
        assert!(OutputProfile::<V15, PdfA3>::new().force_object_streams().build(Vec::new()).unwrap().object_streams());
    }
}
