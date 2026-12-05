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
    pub object_streams: bool,
}

impl WriteOptions {
    /// Sets whether objects are stored in object streams.
    pub fn with_object_streams(mut self, choice: Choice) -> Self {
        self.object_streams = choice;
        self
    }

    pub(crate) fn resolve(&self, version: Version, pdfa: Option<PdfAPart>) -> Result<Resolved, ConformanceError> {
        Ok(Resolved { object_streams: self.object_streams.resolve(Feature::ObjectStreams, version, pdfa)? })
    }
}

impl<'a> DocumentContext<'a> {
    /// Declares that the document is written for `part` of PDF/A: from now on the features that
    /// the part does not allow are errors, and the choices that are `Auto` are made as the part
    /// allows (object streams are off for part 1).
    ///
    /// Fails, and changes nothing, if an option has been set to a value that the part does not
    /// allow. This does not write anything (the XMP metadata and the output intent are the
    /// caller's: see `set_metadata` and `add_output_intent`) and does not check what is already
    /// written.
    pub fn set_pdfa(&mut self, part: PdfAPart) -> std::io::Result<()> {
        let resolved = self.options.resolve(self.version, Some(part))?;
        self.pdfa = Some(part);
        self.resolved = resolved;
        Ok(())
    }

    /// The part of PDF/A that the document is written for, if it is.
    pub fn pdfa(&self) -> Option<PdfAPart> {
        self.pdfa
    }

    /// Sets the options. Fails, and changes nothing, if they ask for something that the version
    /// or the PDF/A part of the document does not allow.
    pub fn set_options(&mut self, options: WriteOptions) -> std::io::Result<()> {
        self.resolved = options.resolve(self.version, self.pdfa)?;
        self.options = options;
        Ok(())
    }

    /// The options as they were set.
    pub fn options(&self) -> WriteOptions {
        self.options
    }

    /// Whether the objects are stored in object streams (with a cross-reference stream).
    pub fn object_streams(&self) -> bool {
        self.resolved.object_streams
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

/// A profile that a document is written for, known at compile time: a version of PDF, and
/// perhaps a part of PDF/A. See [`DocumentBuilder`].
pub trait Profile {
    /// The version of the file.
    const VERSION: Version;
    /// The part of PDF/A that the file conforms to, if it does.
    const PDFA: Option<PdfAPart>;
}

/// The profiles that [`DocumentBuilder`] knows. The PDF/A ones write the header of PDF 1.7, which
/// every part allows.
macro_rules! profiles {
    ($($(#[$doc:meta])* $name:ident($version:ident, $pdfa:expr);)*) => {$(
        $(#[$doc])*
        #[derive(Debug, Copy, Clone)]
        pub enum $name {}
        impl Profile for $name {
            const VERSION: Version = Version::$version;
            const PDFA: Option<PdfAPart> = $pdfa;
        }
    )*};
}

profiles! {
    /// PDF 1.4.
    Pdf14(Pdf1_4, None);
    /// PDF 1.5.
    Pdf15(Pdf1_5, None);
    /// PDF 1.6.
    Pdf16(Pdf1_6, None);
    /// PDF 1.7.
    Pdf17(Pdf1_7, None);
    /// PDF/A-1 (ISO 19005-1).
    PdfA1(Pdf1_7, Some(PdfAPart::Part1));
    /// PDF/A-2 (ISO 19005-2).
    PdfA2(Pdf1_7, Some(PdfAPart::Part2));
    /// PDF/A-3 (ISO 19005-3).
    PdfA3(Pdf1_7, Some(PdfAPart::Part3));
}

/// The profiles that may have object streams.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not allow object streams",
    label = "object streams cannot be forced on in this profile",
    note = "leave it to the default (`Choice::Auto` picks no object streams here) or call `without_object_streams`"
)]
pub trait AllowsObjectStreams: Profile {}

impl AllowsObjectStreams for Pdf15 {}
impl AllowsObjectStreams for Pdf16 {}
impl AllowsObjectStreams for Pdf17 {}
impl AllowsObjectStreams for PdfA2 {}
impl AllowsObjectStreams for PdfA3 {}

/// Makes a [`DocumentContext`] for a profile that is known at compile time. A choice that the
/// profile does not allow is a type error, because the method that forces it is only there for
/// the profiles that allow it:
///
/// ```
/// use lemon_pdf::conformance::{DocumentBuilder, PdfA2};
/// let context = DocumentBuilder::<PdfA2>::new().force_object_streams().build(Vec::new()).unwrap();
/// assert!(context.object_streams());
/// ```
///
/// ```compile_fail
/// use lemon_pdf::conformance::{DocumentBuilder, PdfA1};
/// // PDF/A-1 has no object streams
/// let _ = DocumentBuilder::<PdfA1>::new().force_object_streams();
/// ```
///
/// When the profile is only known when the program runs, use `DocumentContext::set_pdfa` and
/// `set_options`, which check the same rules at runtime.
#[derive(Debug)]
pub struct DocumentBuilder<P: Profile> {
    options: WriteOptions,
    profile: std::marker::PhantomData<P>,
}

impl<P: Profile> Default for DocumentBuilder<P> {
    fn default() -> Self {
        DocumentBuilder { options: WriteOptions::default(), profile: std::marker::PhantomData }
    }
}

impl<P: Profile> DocumentBuilder<P> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Never uses object streams, whatever the profile allows.
    pub fn without_object_streams(mut self) -> Self {
        self.options.object_streams = Choice::Off;
        self
    }

    /// Writes the document to `writer`.
    pub fn build<'a, W: std::io::Write + 'a>(self, writer: W) -> std::io::Result<DocumentContext<'a>> {
        let mut context = DocumentContext::with_writer(writer, P::VERSION)?;
        if let Some(part) = P::PDFA {
            context.set_pdfa(part)?;
        }
        // the options of a builder are allowed by the profile, so this does not fail
        context.set_options(self.options)?;
        Ok(context)
    }
}

impl<P: AllowsObjectStreams> DocumentBuilder<P> {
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
        context.set_options(WriteOptions { object_streams: Choice::Off }).unwrap();
        assert!(!context.object_streams());
        // an explicit `On` that the part does not allow is refused, and nothing changes
        context.set_options(WriteOptions { object_streams: Choice::On }).unwrap();
        let before = context.options();
        assert!(context.set_pdfa(PdfAPart::Part1).is_err());
        assert_eq!(context.pdfa(), None);
        assert_eq!(context.options(), before);
        assert!(context.object_streams());
        // the same in the other order
        let mut context = self::context(Version::Pdf1_7);
        context.set_pdfa(PdfAPart::Part1).unwrap();
        assert!(matches!(
            error(context.set_options(WriteOptions { object_streams: Choice::On })),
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

    /// The traits of the profiles say what `Feature::check` says.
    #[test]
    fn the_capability_traits_follow_the_rules() {
        fn allows<P: AllowsObjectStreams>() {
            assert!(Feature::ObjectStreams.check(P::VERSION, P::PDFA).is_ok());
        }
        fn forbids<P: Profile>() {
            assert!(Feature::ObjectStreams.check(P::VERSION, P::PDFA).is_err());
        }
        // every profile is in one of the two lists
        allows::<Pdf15>();
        allows::<Pdf16>();
        allows::<Pdf17>();
        allows::<PdfA2>();
        allows::<PdfA3>();
        forbids::<Pdf14>();
        forbids::<PdfA1>();
    }

    #[test]
    fn a_builder_makes_the_document_of_its_profile() {
        let context = DocumentBuilder::<PdfA1>::new().build(Vec::new()).unwrap();
        assert_eq!(context.pdfa(), Some(PdfAPart::Part1));
        assert!(!context.object_streams());
        let context = DocumentBuilder::<Pdf17>::new().without_object_streams().build(Vec::new()).unwrap();
        assert!(!context.object_streams());
        let context = DocumentBuilder::<Pdf17>::new().build(Vec::new()).unwrap();
        assert!(context.object_streams());
    }
}
