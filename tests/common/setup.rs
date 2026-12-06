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
}

impl Std {
    pub const ALL: [Std; 9] = [Std::None, Std::A1a, Std::A1b, Std::A2a, Std::A2b, Std::A2u, Std::A3a, Std::A3b, Std::A3u];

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
        }
    }

    /// Whether the level needs a tagged PDF.
    pub fn needs_tags(self) -> bool {
        matches!(self, Std::A1a | Std::A2a | Std::A3a)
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

fn plain<V: PdfVersion, S: Standard, E: Encoding>(profile: OutputProfile<V, S, E>, setup: &Setup) -> WriterConfig {
    let profile = if setup.compress { profile.enable_compression() } else { profile };
    profile.config()
}

fn compact<V: AtLeast15, S: AllowsObjectStreams>(profile: OutputProfile<V, S>, setup: &Setup) -> WriterConfig {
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
        (Version::V14, Std::A2a) => without_streams!(setup, V14, Pdfa2a),
        (Version::V14, Std::A2b) => without_streams!(setup, V14, Pdfa2b),
        (Version::V14, Std::A2u) => without_streams!(setup, V14, Pdfa2u),
        (Version::V14, Std::A3a) => without_streams!(setup, V14, Pdfa3a),
        (Version::V14, Std::A3b) => without_streams!(setup, V14, Pdfa3b),
        (Version::V14, Std::A3u) => without_streams!(setup, V14, Pdfa3u),
        (Version::V15, Std::None) => ascii_or_compact!(setup, V15, NoStandard),
        (Version::V15, Std::A1a) => without_streams!(setup, V15, Pdfa1a),
        (Version::V15, Std::A1b) => without_streams!(setup, V15, Pdfa1b),
        (Version::V15, Std::A2a) => with_streams!(setup, V15, Pdfa2a),
        (Version::V15, Std::A2b) => with_streams!(setup, V15, Pdfa2b),
        (Version::V15, Std::A2u) => with_streams!(setup, V15, Pdfa2u),
        (Version::V15, Std::A3a) => with_streams!(setup, V15, Pdfa3a),
        (Version::V15, Std::A3b) => with_streams!(setup, V15, Pdfa3b),
        (Version::V15, Std::A3u) => with_streams!(setup, V15, Pdfa3u),
        (Version::V16, Std::None) => ascii_or_compact!(setup, V16, NoStandard),
        (Version::V16, Std::A1a) => without_streams!(setup, V16, Pdfa1a),
        (Version::V16, Std::A1b) => without_streams!(setup, V16, Pdfa1b),
        (Version::V16, Std::A2a) => with_streams!(setup, V16, Pdfa2a),
        (Version::V16, Std::A2b) => with_streams!(setup, V16, Pdfa2b),
        (Version::V16, Std::A2u) => with_streams!(setup, V16, Pdfa2u),
        (Version::V16, Std::A3a) => with_streams!(setup, V16, Pdfa3a),
        (Version::V16, Std::A3b) => with_streams!(setup, V16, Pdfa3b),
        (Version::V16, Std::A3u) => with_streams!(setup, V16, Pdfa3u),
        (Version::V17, Std::None) => ascii_or_compact!(setup, V17, NoStandard),
        (Version::V17, Std::A1a) => without_streams!(setup, V17, Pdfa1a),
        (Version::V17, Std::A1b) => without_streams!(setup, V17, Pdfa1b),
        (Version::V17, Std::A2a) => with_streams!(setup, V17, Pdfa2a),
        (Version::V17, Std::A2b) => with_streams!(setup, V17, Pdfa2b),
        (Version::V17, Std::A2u) => with_streams!(setup, V17, Pdfa2u),
        (Version::V17, Std::A3a) => with_streams!(setup, V17, Pdfa3a),
        (Version::V17, Std::A3b) => with_streams!(setup, V17, Pdfa3b),
        (Version::V17, Std::A3u) => with_streams!(setup, V17, Pdfa3u),
    }
}
