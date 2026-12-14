//! Embedded files and associated files (ISO 32000-2, 7.11.3, 7.11.4 and 14.13).
//!
//! An *embedded file* is a stream (`EmbeddedFile`) whose dictionary says what kind of data it
//! holds (`/Subtype`, the MIME type). A *file specification* (`FileSpec`) gives a file its
//! names and refers to the embedded stream (`/EF`). A file specification with an
//! `/AFRelationship` is an *associated file*: it says how the file relates to the part of the
//! PDF that refers to it (the document, a structure element, ...), in `/AF` arrays.
//!
//! These are three separate things:
//!
//! - The embedded stream holds the bytes.
//! - A file specification names them, and, with a relationship, tells what they mean for the
//!   object that refers to it.
//! - `DocumentContext::register_embedded_file` puts a file specification in the `/Names
//!   /EmbeddedFiles` name tree of the document, so that a viewer lists the file as a document
//!   attachment. A file that is associated with a structure element is not a document
//!   attachment unless it is registered there as well.
//!
//! PDF 2.0 has associated files. PDF/A-3 has `/AF` and `/AFRelationship` too (ISO 19005-3,
//! Annex E) although it is a PDF 1.7 file, when every embedded file is associated; PDF/A-4f
//! has them without that condition. The writer checks the version and the standard before it
//! writes an `EmbeddedFile`, a `FileSpec` with `/AFRelationship` or an `/AF` array.

use std::io::Result;

use crate as lemon_pdf;
use lemon_pdf_derive::PdfFormat;

use crate::conformance::Feature;
use crate::object::{ByteString, Formatter, IndirectReference, Name, PdfFormat, TextString};
use crate::stream::Stream;

/// The reference to an embedded file stream.
pub type EmbeddedFileRef = IndirectReference<EmbeddedFile>;
/// The reference to a file specification.
pub type FileSpecRef = IndirectReference<FileSpec>;
/// The embedded file stream: an `EmbeddedFile`.
pub type EmbeddedFile = Stream<EmbeddedFileDict>;

/// The dictionary of an embedded file stream (ISO 32000-2, Table 44).
#[derive(Debug, Clone, Default, PartialEq, PdfFormat)]
#[rename("EmbeddedFile")]
#[requires(Feature::EmbeddedFiles)]
pub struct EmbeddedFileDict {
    /// The MIME type of the data (`/Subtype`), like `text/csv` or `application/mathml+xml`.
    /// The name of it is written by the name serializer, so `/` becomes `#2F`: give it
    /// unescaped. Required for an associated file.
    pub subtype: Option<Name>,
    /// The size, dates and checksum of the data.
    pub params: Option<EmbeddedFileParams>,
}

impl EmbeddedFileDict {
    /// A dictionary with the MIME type `media_type` and no parameters.
    pub fn new(media_type: impl Into<Name>) -> Self {
        EmbeddedFileDict {
            subtype: Some(media_type.into()),
            params: None,
        }
    }
}

/// The parameters of an embedded file (ISO 32000-2, Table 45).
#[derive(Debug, Clone, Default, PartialEq, PdfFormat)]
#[omit_type(true)]
pub struct EmbeddedFileParams {
    /// The size of the data in bytes, uncompressed (`/Size`).
    pub size: Option<i64>,
    /// The date when the file was last modified (`/ModDate`), a PDF date
    /// (`D:20140314124211+01'00'`). Required for an associated file.
    pub mod_date: Option<ByteString>,
    /// The date when the file was created (`/CreationDate`), a PDF date.
    pub creation_date: Option<ByteString>,
    /// The checksum of the data (`/CheckSum`): its MD5, as 16 bytes. See [`md5`].
    pub check_sum: Option<ByteString>,
}

/// The relationship of an associated file to the PDF object that refers to it
/// (`/AFRelationship`, ISO 32000-2, 7.11.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AfRelationship {
    /// The original source of the content.
    Source,
    /// Information from which the visual presentation was derived, like the data of a chart.
    Data,
    /// Another representation of the content, like a recording of the audio of a figure.
    Alternative,
    /// A representation of the source or data that is easier to use, like a MathML version of
    /// an equation.
    Supplement,
    /// An encrypted payload document (PDF 2.0; not in PDF/A-3).
    EncryptedPayload,
    /// The data of the interactive form of the document (PDF 2.0; not in PDF/A-3).
    FormData,
    /// A schema that defines the associated object, like the XML schema of a metadata stream
    /// (PDF 2.0; not in PDF/A-3).
    Schema,
    /// The relationship is not known or not one of the others.
    Unspecified,
}

impl PdfFormat for AfRelationship {
    fn write(&self, f: &mut Formatter) -> Result<()> {
        let name = match self {
            AfRelationship::Source => "Source",
            AfRelationship::Data => "Data",
            AfRelationship::Alternative => "Alternative",
            AfRelationship::Supplement => "Supplement",
            AfRelationship::EncryptedPayload => {
                f.require(Feature::AfRelationshipPdf2)?;
                "EncryptedPayload"
            }
            AfRelationship::FormData => {
                f.require(Feature::AfRelationshipPdf2)?;
                "FormData"
            }
            AfRelationship::Schema => {
                f.require(Feature::AfRelationshipPdf2)?;
                "Schema"
            }
            AfRelationship::Unspecified => "Unspecified",
        };
        crate::object::write_name(f, name)
    }
}

/// The entries of `/EF`: the embedded data of a file specification (ISO 32000-2, Table 43),
/// under the names of the file specification's `F` and `UF`. Neither or both may be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmbeddedFileRefs {
    /// The stream of the DOS/name form of the file name (`/F`).
    pub f: Option<EmbeddedFileRef>,
    /// The stream of the Unicode form of the file name (`/UF`).
    pub uf: Option<EmbeddedFileRef>,
}

impl PdfFormat for EmbeddedFileRefs {
    fn write(&self, f: &mut Formatter) -> Result<()> {
        let mut dict = f.format_dictionary().has(Feature::EmbeddedFiles);
        if let Some(stream) = &self.f {
            dict = dict.key_value("F", stream);
        }
        if let Some(stream) = &self.uf {
            dict = dict.key_value("UF", stream);
        }
        dict.finish()
    }
}

/// A file specification (ISO 32000-2, Table 43): the names of a file and, for an embedded
/// file, its data. Make one with [`FileSpec::embedded`]; the fields are private so that `/F`,
/// `/UF` and `/EF` stay in agreement.
#[derive(Debug, Clone, PartialEq)]
pub struct FileSpec {
    /// The file name for systems that cannot show Unicode (`F`).
    f: ByteString,
    /// The file name in Unicode (`UF`).
    uf: TextString,
    /// A text that describes the file (`Desc`), shown by viewers.
    desc: Option<TextString>,
    /// The embedded data.
    ef: EmbeddedFileRefs,
    /// How the file relates to the object that refers to it, which makes it an associated file.
    af_relationship: Option<AfRelationship>,
}

impl FileSpec {
    /// A file specification for the embedded file `stream`, with the names `fallback_filename`
    /// (ASCII, for old readers) and `unicode_filename` (shown by readers that can).
    ///
    /// The same stream is referred to by `F` and `UF`. A MIME type is not set and may be given
    /// with [`EmbeddedFileDict::new`] and `DocumentContext::write_embedded_file`.
    pub fn embedded(
        fallback_filename: ByteString,
        unicode_filename: TextString,
        stream: EmbeddedFileRef,
    ) -> Self {
        FileSpec {
            f: fallback_filename,
            uf: unicode_filename,
            desc: None,
            ef: EmbeddedFileRefs {
                f: Some(stream),
                uf: Some(stream),
            },
            af_relationship: None,
        }
    }

    /// Adds the description of the file (`/Desc`).
    pub fn with_description(mut self, description: TextString) -> Self {
        self.desc = Some(description);
        self
    }

    /// Makes the file an associated file with the relationship `relationship`
    /// (`/AFRelationship`). The file is then written only in a file that allows associated
    /// files.
    pub fn with_relationship(mut self, relationship: AfRelationship) -> Self {
        self.af_relationship = Some(relationship);
        self
    }

    /// The file name for old readers.
    pub fn fallback_filename(&self) -> &ByteString {
        &self.f
    }

    /// The Unicode file name.
    pub fn unicode_filename(&self) -> &TextString {
        &self.uf
    }

    /// The description of the file.
    pub fn description(&self) -> Option<&TextString> {
        self.desc.as_ref()
    }

    /// The embedded data.
    pub fn embedded_file(&self) -> &EmbeddedFileRefs {
        &self.ef
    }

    /// How the file relates to the object that refers to it, if it is an associated file.
    pub fn relationship(&self) -> Option<AfRelationship> {
        self.af_relationship
    }
}

// The entries are written in the order of the table of ISO 32000-2: the name, the type, the
// names, the description, the embedded file and the relationship.
impl PdfFormat for FileSpec {
    fn write(&self, f: &mut Formatter) -> Result<()> {
        let mut dict = f
            .format_dictionary()
            .has(Feature::EmbeddedFiles)
            .key_value("Type", &Name::from_static("Filespec"));
        dict = dict.key_value("F", &self.f).key_value("UF", &self.uf);
        if let Some(desc) = &self.desc {
            dict = dict.key_value("Desc", desc);
        }
        dict = dict.key_value("EF", &self.ef);
        if let Some(relationship) = &self.af_relationship {
            dict = dict
                .has(Feature::AssociatedFiles)
                .key_value("AFRelationship", relationship);
        }
        dict.finish()
    }
}

/// The options of [`DocumentContext::write_associated_file`](crate::DocumentContext::write_associated_file).
#[derive(Debug, Clone, PartialEq)]
pub struct AssociatedFileOptions {
    /// The file name, in Unicode. The fallback name of an ASCII one is the name itself; see
    /// [`fallback_filename`](Self::fallback_filename) for others.
    pub filename: TextString,
    /// The file name for old readers, which cannot show Unicode (`/F`). Without one, the name
    /// is used if it is ASCII, and every character that is not in printable ASCII is `_`.
    pub fallback_filename: Option<ByteString>,
    /// The MIME type (`/Subtype` of the stream), which callers give unescaped, like
    /// `application/mathml+xml`.
    pub media_type: Name,
    /// How the file relates to the object that it is associated with.
    pub relationship: AfRelationship,
    /// A description of the file (`/Desc`).
    pub description: Option<TextString>,
    /// The date when the file was last modified (`/ModDate` of its parameters). PDF 2.0 asks
    /// for it on associated files; the writer takes the times that the caller gives and does
    /// not invent one.
    pub mod_date: Option<ByteString>,
}

impl AssociatedFileOptions {
    /// The options of an associated file with the Unicode name `filename`, the type
    /// `media_type` and the relationship `relationship`, without a description or a date.
    pub fn new(
        filename: impl Into<String>,
        media_type: impl Into<Name>,
        relationship: AfRelationship,
    ) -> Self {
        AssociatedFileOptions {
            filename: TextString(filename.into()),
            fallback_filename: None,
            media_type: media_type.into(),
            relationship,
            description: None,
            mod_date: None,
        }
    }

    /// Sets the fallback file name for old readers (`/F`).
    pub fn with_fallback_filename(mut self, name: ByteString) -> Self {
        self.fallback_filename = Some(name);
        self
    }

    /// Sets the description of the file (`/Desc`).
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(TextString(description.into()));
        self
    }

    /// Sets the modification date of the file (`/ModDate`), a PDF date string like
    /// `D:20240305143007Z`.
    pub fn with_mod_date(mut self, date: ByteString) -> Self {
        self.mod_date = Some(date);
        self
    }

    /// The `/F` entry of the file specification: the name that was given, or the result of
    /// [`fallback_of`].
    pub fn fallback(&self) -> ByteString {
        self.fallback_filename.clone().unwrap_or_else(|| fallback_of(&self.filename.0))
    }
}

/// The fallback file name (`/F`) of a Unicode file name: the name itself if it is in printable
/// ASCII, and otherwise with every other character replaced by `_`.
pub fn fallback_of(filename: &str) -> ByteString {
    let ascii = filename
        .chars()
        .map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '_' })
        .collect::<String>();
    ByteString(ascii.into_bytes())
}

/// A checked handle to an associated file: a file specification that has a relationship
/// (`/AFRelationship`), which only the document writes (see
/// [`DocumentContext::write_associated_file`](crate::DocumentContext::write_associated_file) and
/// [`DocumentContext::write_associated_file_spec`](crate::DocumentContext::write_associated_file_spec)). It is written as its reference and goes
/// into the `/AF` arrays of structure elements and of the document catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AssociatedFileRef(FileSpecRef);

impl AssociatedFileRef {
    /// The file specification that is associated.
    pub fn file_spec(self) -> FileSpecRef {
        self.0
    }

    /// The handle of a file specification that is known to have a relationship; private, so
    /// that only the writer's checks make one (a caller cannot turn an arbitrary file
    /// specification into an associated file).
    pub(crate) fn new(file_spec: FileSpecRef) -> Self {
        AssociatedFileRef(file_spec)
    }
}

impl PdfFormat for AssociatedFileRef {
    fn write(&self, f: &mut Formatter) -> Result<()> {
        PdfFormat::write(&self.0, f)
    }
}

/// The MD5 digest of `bytes` (RFC 1321), the checksum of an embedded file (`/CheckSum`, ISO
/// 32000-2, Table 45). It is a checksum for readers to notice a change of the data, not a
/// cryptographic guarantee.
pub fn md5(bytes: &[u8]) -> [u8; 16] {
    const SHIFT: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6,
        10, 15, 21, 6, 10, 15, 21,
    ];
    // K[i] = floor(2^32 * abs(sin(i + 1)))
    const TABLE: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501, 0x698098d8,
        0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340,
        0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87,
        0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c,
        0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039,
        0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92,
        0xffeff47d, 0x85845dd1, 0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    // the message, padded with 0x80, zeros and the length in bits (little endian), in blocks of 64
    let bit_length = (bytes.len() as u64).wrapping_mul(8);
    let mut message = bytes.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_le_bytes());

    for block in message.chunks_exact(64) {
        let mut words = [0u32; 16];
        for (word, bytes) in words.iter_mut().zip(block.chunks_exact(4)) {
            *word = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(TABLE[i]).wrapping_add(words[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(SHIFT[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut digest = [0u8; 16];
    digest[0..4].copy_from_slice(&a0.to_le_bytes());
    digest[4..8].copy_from_slice(&b0.to_le_bytes());
    digest[8..12].copy_from_slice(&c0.to_le_bytes());
    digest[12..16].copy_from_slice(&d0.to_le_bytes());
    digest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(object: &impl PdfFormat) -> String {
        let mut buffer = Vec::new();
        object.write(&mut Formatter::new(&mut buffer)).unwrap();
        String::from_utf8(buffer).unwrap()
    }

    #[test]
    fn md5_matches_the_reference_vectors() {
        // RFC 1321, A.5
        let hex = |digest: [u8; 16]| digest.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(md5(b"a")), "0cc175b9c0f1b6a831c399e269772661");
        assert_eq!(hex(md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(hex(md5(b"message digest")), "f96b697d7cb7938d525a2f31aaf161d0");
        assert_eq!(hex(md5(b"abcdefghijklmnopqrstuvwxyz")), "c3fcd3d76192e4007dfb496cca67e13b");
        assert_eq!(
            hex(md5(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789")),
            "d174ab98d277d9f5a5611c2c9f419d9f"
        );
        assert_eq!(
            hex(md5(b"12345678901234567890123456789012345678901234567890123456789012345678901234567890")),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    #[test]
    fn fallback_names_are_ascii() {
        assert_eq!(fallback_of("formula-001.mml"), ByteString(b"formula-001.mml".to_vec()));
        assert_eq!(fallback_of("a b.mml"), ByteString(b"a b.mml".to_vec()));
        assert_eq!(fallback_of("fórmula.mml"), ByteString(b"f_rmula.mml".to_vec()));
        assert_eq!(fallback_of("図.mml"), ByteString(b"_.mml".to_vec()));
    }

    #[test]
    fn embedded_files_are_written() {
        let mut dict = EmbeddedFileDict::new("application/mathml+xml");
        dict.params = Some(EmbeddedFileParams {
            size: Some(3),
            mod_date: None,
            creation_date: None,
            check_sum: Some(ByteString(md5(b"abc").to_vec())),
        });
        // the checksum is the digest of "abc" as the bytes of a literal string
        let digest = md5(b"abc");
        let escaped: String = digest
            .iter()
            .map(|&byte| match byte {
                0x08 => "\\b".to_owned(),
                0x09 => "\\t".to_owned(),
                0x0a => "\\n".to_owned(),
                0x0c => "\\f".to_owned(),
                0x0d => "\\r".to_owned(),
                b'(' => "\\(".to_owned(),
                b')' => "\\)".to_owned(),
                b'\\' => "\\\\".to_owned(),
                b if b.is_ascii_graphic() || b == b' ' => (b as char).to_string(),
                b => format!("\\{b:03o}"),
            })
            .collect();
        assert_eq!(
            written(&dict),
            format!(
                "<< /Type /EmbeddedFile\n/Subtype /application#2Fmathml+xml\n/Params << /Size 3\n/CheckSum ({escaped})\n>>\n>>"
            )
        );
    }

    #[test]
    fn file_specs_are_written() {
        let stream = IndirectReference::new(3, 0);
        let spec = FileSpec::embedded(
            ByteString(b"formula.mml".to_vec()),
            TextString("fórmula.mml".to_owned()),
            stream,
        )
        .with_relationship(AfRelationship::Supplement)
        .with_description(TextString("The MathML of the formula".to_owned()));
        assert_eq!(
            written(&spec),
            "<< /Type /Filespec\n/F (formula.mml)\n/UF <FEFF006600F30072006D0075006C0061002E006D006D006C>\n\
             /Desc (The MathML of the formula)\n/EF << /F 3 0 R\n/UF 3 0 R\n>>\n/AFRelationship /Supplement\n>>"
        );
    }
}
