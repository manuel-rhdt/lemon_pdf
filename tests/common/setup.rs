//! Every profile that a document can be written with, chosen at run time: the typed
//! `OutputProfile` cannot be built from values, so this is the one place that goes through the
//! combinations of version, standard and encoding, and enables the features that the types allow.

use lemon_pdf::conformance::standard::*;
use lemon_pdf::conformance::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    V14,
    V15,
    V16,
    V17,
    V20,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Std {
    None,
    A1a,
    A1b,
    A2a,
    A2b,
    A2u,
    A3a,
    A3b,
    A3u,
    A4,
    A4e,
    A4f,
    Ua1,
    Ua2,
    WtpdfAccessibility,
    WtpdfReuse,
    A4fUa2,
    A4fWtpdfAccessibility,
    A3bUa1,
}

impl Std {
    pub const ALL: [Std; 19] = [
        Std::None, Std::A1a, Std::A1b, Std::A2a, Std::A2b, Std::A2u, Std::A3a, Std::A3b, Std::A3u, Std::A4, Std::A4e, Std::A4f,
        Std::Ua1, Std::Ua2, Std::WtpdfAccessibility, Std::WtpdfReuse, Std::A4fUa2, Std::A4fWtpdfAccessibility, Std::A3bUa1,
    ];

    /// The flavour that veraPDF validates the standard with.
    pub fn flavour(self) -> Option<&'static str> {
        match self {
            Std::None => None,
            Std::A1a => Some("1a"),
            Std::A1b => Some("1b"),
            Std::A2a => Some("2a"),
            Std::A2b => Some("2b"),
            Std::A2u => Some("2u"),
            Std::A3a => Some("3a"),
            Std::A3b => Some("3b"),
            Std::A3u => Some("3u"),
            Std::A4 => Some("4"),
            Std::A4e => Some("4e"),
            Std::A4f => Some("4f"),
            Std::Ua1 => Some("ua1"),
            Std::Ua2 => Some("ua2"),
            Std::WtpdfAccessibility => Some("wt1a"),
            Std::WtpdfReuse => Some("wt1r"),
            // the two flavours of the combinations, the accessibility one here (the PDF/A one is
            // the same as that of `A4f`)
            Std::A4fUa2 => Some("ua2"),
            Std::A4fWtpdfAccessibility => Some("wt1a"),
            Std::A3bUa1 => Some("ua1"),
        }
    }

    /// Whether the standard needs a tagged PDF.
    pub fn needs_tags(self) -> bool {
        matches!(
            self,
            Std::A1a
                | Std::A2a
                | Std::A3a
                | Std::Ua1
                | Std::Ua2
                | Std::WtpdfAccessibility
                | Std::WtpdfReuse
                | Std::A4fUa2
                | Std::A4fWtpdfAccessibility
                | Std::A3bUa1
        )
    }

    /// Whether the standard is PDF/A-4, which needs PDF 2.0 (and the version of the setup
    /// must say V20).
    pub fn is_pdf2(self) -> bool {
        matches!(self, Std::A4 | Std::A4e | Std::A4f)
    }
}

/// PDF/A-4f with PDF/UA-2: two standards that the crate's standard types do not compose, so the
/// tests have a type of their own that implements `Standard`, as a program would.
#[derive(Debug, Copy, Clone)]
pub enum A4fUa2 {}
impl Standard for A4fUa2 {
    const PDFA: Option<PdfALevel> = Some(PdfALevel::Pdfa4f);
    const PDFUA: Option<PdfUa> = Some(PdfUa::Part2);
}
impl StandardFor<V20> for A4fUa2 {}
impl AllowsXrefStreams for A4fUa2 {}
impl AllowsObjectStreams for A4fUa2 {}

/// PDF/A-4f with WTPDF 1.0 accessibility.
#[derive(Debug, Copy, Clone)]
pub enum A4fWtpdfAccessibility {}
impl Standard for A4fWtpdfAccessibility {
    const PDFA: Option<PdfALevel> = Some(PdfALevel::Pdfa4f);
    const WTPDF: Option<Wtpdf> = Some(Wtpdf::Accessibility);
}
impl StandardFor<V20> for A4fWtpdfAccessibility {}
impl AllowsXrefStreams for A4fWtpdfAccessibility {}
impl AllowsObjectStreams for A4fWtpdfAccessibility {}

/// PDF/A-3b with PDF/UA-1.
#[derive(Debug, Copy, Clone)]
pub enum A3bUa1 {}
impl Standard for A3bUa1 {
    const PDFA: Option<PdfALevel> = Some(PdfALevel::Pdfa3b);
    const PDFUA: Option<PdfUa> = Some(PdfUa::Part1);
}
impl StandardFor<V17> for A3bUa1 {}
impl AllowsXrefStreams for A3bUa1 {}
impl AllowsObjectStreams for A3bUa1 {}

/// Whether `setup` is a combination that a profile exists for: PDF/A-4 with PDF 2.0, PDF/A-3
/// with PDF 1.7, PDF/A-2 with PDF 1.5 or later (of 1.x), PDF/A-1 with any 1.x, anything with
/// PDF 2.0 that has no standard.
pub fn valid(setup: &Setup) -> bool {
    match (setup.version, setup.standard) {
        (_, Std::None) => true,
        (Version::V14, Std::A1a | Std::A1b) => true,
        (Version::V14, Std::A2a | Std::A2b | Std::A2u | Std::A3a | Std::A3b | Std::A3u | Std::A4 | Std::A4e | Std::A4f) => false,
        (Version::V15 | Version::V16, Std::A1a | Std::A1b | Std::A2a | Std::A2b | Std::A2u) => true,
        (Version::V15 | Version::V16, Std::A3a | Std::A3b | Std::A3u | Std::A4 | Std::A4e | Std::A4f) => false,
        (Version::V17, Std::A1a | Std::A1b | Std::A2a | Std::A2b | Std::A2u | Std::A3a | Std::A3b | Std::A3u) => true,
        (Version::V17, Std::A4 | Std::A4e | Std::A4f) => false,
        (Version::V20, Std::A4 | Std::A4e | Std::A4f) => true,
        (Version::V14 | Version::V15 | Version::V16 | Version::V17, Std::Ua1) => true,
        (Version::V20, Std::Ua2 | Std::WtpdfAccessibility | Std::WtpdfReuse) => true,
        (Version::V20, Std::A4fUa2 | Std::A4fWtpdfAccessibility) => true,
        (Version::V17, Std::A3bUa1) => true,
        (
            Version::V14 | Version::V15 | Version::V16 | Version::V17,
            Std::Ua2 | Std::WtpdfAccessibility | Std::WtpdfReuse | Std::A4fUa2 | Std::A4fWtpdfAccessibility,
        ) => false,
        (Version::V14 | Version::V15 | Version::V16 | Version::V20, Std::A3bUa1) => false,
        (Version::V20, Std::A1a | Std::A1b | Std::A2a | Std::A2b | Std::A2u | Std::A3a | Std::A3b | Std::A3u | Std::Ua1) => false,
    }
}

/// The choices that make a profile; what the types do not allow is left out when the profile is
/// made (a request for object streams in PDF/A-1 is not an error here: the profile just has none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    pub version: Version,
    pub standard: Std,
    /// Only for the setups without a standard (PDF/A has no file of only ASCII bytes).
    pub ascii_only: bool,
    pub compress: bool,
    pub xref_streams: bool,
    pub object_streams: bool,
}

impl Setup {
    pub fn new(version: Version, standard: Std) -> Self {
        Setup { version, standard, ascii_only: false, compress: false, xref_streams: false, object_streams: false }
    }
}

fn plain<V: PdfVersion, S: StandardFor<V>, E: Encoding>(profile: OutputProfile<V, S, E>, setup: &Setup) -> WriterConfig {
    let profile = if setup.compress { profile.enable_compression() } else { profile };
    profile.config()
}

fn compact<V: AtLeast15, S: AllowsObjectStreams + StandardFor<V>>(profile: OutputProfile<V, S>, setup: &Setup) -> WriterConfig {
    let profile = if setup.compress { profile.enable_compression() } else { profile };
    let profile = if setup.object_streams {
        profile.enable_object_streams()
    } else if setup.xref_streams {
        profile.enable_xref_streams()
    } else {
        profile
    };
    profile.config()
}

/// A standard that has no `AsciiOnly` file (the types do not make one), and no object streams.
macro_rules! without_streams {
    ($setup:expr, $v:ty, $s:ty) => {
        plain(OutputProfile::<$v, $s>::new(), $setup)
    };
}

/// A version before 1.5 or a standard without object streams, in a file with only ASCII or not.
macro_rules! ascii_or_not {
    ($setup:expr, $v:ty, $s:ty) => {
        if $setup.ascii_only {
            plain(OutputProfile::<$v, $s, AsciiOnly>::new(), $setup)
        } else {
            plain(OutputProfile::<$v, $s>::new(), $setup)
        }
    };
}

/// A standard that allows object streams (and no file of only ASCII), in a version of 1.5 or later.
macro_rules! with_streams {
    ($setup:expr, $v:ty, $s:ty) => {
        compact(OutputProfile::<$v, $s>::new(), $setup)
    };
}

/// No standard, a version of 1.5 or later: a file of only ASCII or one with object streams.
macro_rules! ascii_or_compact {
    ($setup:expr, $v:ty, $s:ty) => {
        if $setup.ascii_only {
            plain(OutputProfile::<$v, $s, AsciiOnly>::new(), $setup)
        } else {
            compact(OutputProfile::<$v, $s>::new(), $setup)
        }
    };
}

/// The configuration that the types give for `setup`.
pub fn config(setup: &Setup) -> WriterConfig {
    // every combination is spelled out, so that a new version or standard is a compile error here
    match (setup.version, setup.standard) {
        (Version::V14, Std::None) => ascii_or_not!(setup, V14, NoStandard),
        (Version::V14, Std::A1a) => without_streams!(setup, V14, Pdfa1a),
        (Version::V14, Std::A1b) => without_streams!(setup, V14, Pdfa1b),
        (Version::V15, Std::None) => ascii_or_compact!(setup, V15, NoStandard),
        (Version::V15, Std::A1a) => without_streams!(setup, V15, Pdfa1a),
        (Version::V15, Std::A1b) => without_streams!(setup, V15, Pdfa1b),
        (Version::V15, Std::A2a) => with_streams!(setup, V15, Pdfa2a),
        (Version::V15, Std::A2b) => with_streams!(setup, V15, Pdfa2b),
        (Version::V15, Std::A2u) => with_streams!(setup, V15, Pdfa2u),
        (Version::V16, Std::None) => ascii_or_compact!(setup, V16, NoStandard),
        (Version::V16, Std::A1a) => without_streams!(setup, V16, Pdfa1a),
        (Version::V16, Std::A1b) => without_streams!(setup, V16, Pdfa1b),
        (Version::V16, Std::A2a) => with_streams!(setup, V16, Pdfa2a),
        (Version::V16, Std::A2b) => with_streams!(setup, V16, Pdfa2b),
        (Version::V16, Std::A2u) => with_streams!(setup, V16, Pdfa2u),
        (Version::V17, Std::None) => ascii_or_compact!(setup, V17, NoStandard),
        (Version::V17, Std::A1a) => without_streams!(setup, V17, Pdfa1a),
        (Version::V17, Std::A1b) => without_streams!(setup, V17, Pdfa1b),
        (Version::V17, Std::A2a) => with_streams!(setup, V17, Pdfa2a),
        (Version::V17, Std::A2b) => with_streams!(setup, V17, Pdfa2b),
        (Version::V17, Std::A2u) => with_streams!(setup, V17, Pdfa2u),
        (Version::V17, Std::A3a) => with_streams!(setup, V17, Pdfa3a),
        (Version::V17, Std::A3b) => with_streams!(setup, V17, Pdfa3b),
        (Version::V17, Std::A3u) => with_streams!(setup, V17, Pdfa3u),
        (Version::V14, Std::Ua1) => ascii_or_not!(setup, V14, Pdfua1),
        (Version::V15, Std::Ua1) => ascii_or_compact!(setup, V15, Pdfua1),
        (Version::V16, Std::Ua1) => ascii_or_compact!(setup, V16, Pdfua1),
        (Version::V17, Std::Ua1) => ascii_or_compact!(setup, V17, Pdfua1),
        (Version::V20, Std::None) => ascii_or_compact!(setup, V20, NoStandard),
        (Version::V20, Std::A4) => with_streams!(setup, V20, Pdfa4),
        (Version::V20, Std::A4e) => with_streams!(setup, V20, Pdfa4e),
        (Version::V20, Std::A4f) => with_streams!(setup, V20, Pdfa4f),
        (Version::V20, Std::Ua2) => ascii_or_compact!(setup, V20, Pdfua2),
        (Version::V20, Std::WtpdfAccessibility) => ascii_or_compact!(setup, V20, WtpdfAccessibility),
        (Version::V20, Std::WtpdfReuse) => ascii_or_compact!(setup, V20, WtpdfReuse),
        (Version::V20, Std::A4fUa2) => with_streams!(setup, V20, A4fUa2),
        (Version::V20, Std::A4fWtpdfAccessibility) => with_streams!(setup, V20, A4fWtpdfAccessibility),
        (Version::V17, Std::A3bUa1) => with_streams!(setup, V17, A3bUa1),
        // combinations that no profile can be (the strategy does not make them; `config` is
        // total for the value types)
        (Version::V14, Std::A2a | Std::A2b | Std::A2u | Std::A3a | Std::A3b | Std::A3u | Std::A4 | Std::A4e | Std::A4f
            | Std::Ua2 | Std::WtpdfAccessibility | Std::WtpdfReuse | Std::A4fUa2 | Std::A4fWtpdfAccessibility | Std::A3bUa1)
        | (Version::V15 | Version::V16, Std::A3a | Std::A3b | Std::A3u | Std::A4 | Std::A4e | Std::A4f
            | Std::Ua2 | Std::WtpdfAccessibility | Std::WtpdfReuse | Std::A4fUa2 | Std::A4fWtpdfAccessibility | Std::A3bUa1)
        | (Version::V17, Std::A4 | Std::A4e | Std::A4f | Std::Ua2 | Std::WtpdfAccessibility | Std::WtpdfReuse
            | Std::A4fUa2 | Std::A4fWtpdfAccessibility)
        | (Version::V20, Std::A1a | Std::A1b | Std::A2a | Std::A2b | Std::A2u | Std::A3a | Std::A3b | Std::A3u | Std::Ua1 | Std::A3bUa1) => {
            panic!("no profile: {:?} with {:?}", setup.version, setup.standard)
        }
    }
}
