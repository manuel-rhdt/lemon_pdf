//    Copyright 2018 Manuel Reinhardt
//
//    Licensed under the Apache License, Version 2.0 (the "License");
//    you may not use this file except in compliance with the License.
//    You may obtain a copy of the License at
//
//        http://www.apache.org/licenses/LICENSE-2.0
//
//    Unless required by applicable law or agreed to in writing, software
//    distributed under the License is distributed on an "AS IS" BASIS,
//    WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
//    See the License for the specific language governing permissions and
//    limitations under the License.

use std::collections::{BTreeMap, HashSet};
use std::io::prelude::*;
use std::io::Error;

use lemon_pdf_derive::{PdfDictionary, PdfFormat};
use crate as lemon_pdf;

use crate::annotation::GoToAction;
use crate::crossref::CrossRef;
use crate::file_spec::{
    AssociatedFileOptions, AssociatedFileRef, EmbeddedFileDict, EmbeddedFileParams, EmbeddedFileRef, FileSpec,
    FileSpecRef,
};
use crate::object::{Formatter, IndirectObject, IndirectReference, Name, RawIndirectReference, SerializationProfile, TextString};
use crate::names::{DestinationTree, EmbeddedFilesTree, Names};
use crate::page_labels::{PageLabel, PageLabelStyle};
use crate::viewer_preferences::ViewerPreferences;
use crate::image::ColorSpace;
use crate::output_intent::{IccProfileDict, OutputIntent, OutputIntentDesc};
use crate::outline::{OutlineEntry, OutlineItem, Outlines};
use crate::pagetree::{Page, Pages};
use crate::stream::Stream;
use crate::{structure_tree::{NumberTree, StructTreeRoot}, trailer::Trailer};
use log::error;

/// The document information dictionary, like `Title`, `Author` or `Subject`.
pub type DocumentInfo = BTreeMap<String, TextString>;

/// The information dictionary with the entry that is no text.
#[derive(Debug, PdfFormat)]
#[omit_type(true)]
struct InfoDictionary {
    #[flatten]
    entries: DocumentInfo,
    trapped: Option<Name>,
}

/// The version of PDF that a file is written as. The versions are ordered: a later one has
/// everything that the earlier ones have.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Version {
    Pdf1_4,
    Pdf1_5,
    Pdf1_6,
    Pdf1_7,
    /// PDF 2.0 (ISO 32000-2).
    Pdf2_0,
}

impl Version {
    fn header(self) -> &'static str {
        match self {
            Version::Pdf1_4 => "%PDF-1.4",
            Version::Pdf1_5 => "%PDF-1.5",
            Version::Pdf1_6 => "%PDF-1.6",
            Version::Pdf1_7 => "%PDF-1.7",
            Version::Pdf2_0 => "%PDF-2.0",
        }
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.header()["%PDF-".len()..])
    }
}

/// The XML text with every character that is not ASCII written as a character reference, for an
/// ASCII-only file. Characters can only be written so in the text and in the values of attributes:
/// in a name, a comment, a CDATA section or a processing instruction there is no way, which is an
/// error (except the byte order mark in the `begin` of `<?xpacket`, which is left out: the text
/// is UTF-8 and ASCII is, too).
fn ascii_xml(text: &str) -> Result<String, Error> {
    let bad = |what: &str| {
        Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("the XMP packet has a character that is not ASCII in {what}, which an ASCII-only file cannot have"),
        )
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    'markup: while !rest.is_empty() {
        for (start, end, what) in [
            ("<?", "?>", "a processing instruction"),
            ("<!--", "-->", "a comment"),
            ("<![CDATA[", "]]>", "a CDATA section"),
        ] {
            if rest.starts_with(start) {
                let len = rest.find(end).map_or(rest.len(), |i| i + end.len());
                let (markup, tail) = rest.split_at(len);
                let markup = if start == "<?" && markup.starts_with("<?xpacket") {
                    std::borrow::Cow::Owned(markup.replace('\u{FEFF}', ""))
                } else {
                    std::borrow::Cow::Borrowed(markup)
                };
                if !markup.is_ascii() {
                    return Err(bad(what));
                }
                out.push_str(&markup);
                rest = tail;
                continue 'markup;
            }
        }
        if rest.starts_with('<') {
            // a tag: the values of the attributes can have references, the names cannot
            let mut quote = None;
            let mut len = rest.len();
            for (index, c) in rest.char_indices() {
                match (quote, c) {
                    (None, '"' | '\'') => quote = Some(c),
                    (Some(open), c) if c == open => quote = None,
                    (None, '>') => {
                        out.push('>');
                        len = index + 1;
                        break;
                    }
                    (None, c) if !c.is_ascii() => return Err(bad("the name of an element or attribute")),
                    _ => {}
                }
                push_ascii(&mut out, c);
            }
            rest = &rest[len..];
        } else {
            let c = rest.chars().next().expect("the text is not empty");
            push_ascii(&mut out, c);
            rest = &rest[c.len_utf8()..];
        }
    }
    Ok(out)
}

fn push_ascii(out: &mut String, c: char) {
    if c.is_ascii() {
        out.push(c);
    } else {
        out.push_str(&format!("&#x{:X};", u32::from(c)));
    }
}

#[derive(Debug)]
pub(crate) struct OffsetTrackingWriter<T> {
    offset: u64,
    /// The FNV-1a hash of everything that was written, for the file identifier.
    hash: u128,
    inner: T,
}

impl<T> OffsetTrackingWriter<T> {
    pub fn new(writer: T) -> Self {
        OffsetTrackingWriter {
            inner: writer,
            offset: 0,
            hash: crate::trailer::FNV_OFFSET_BASIS,
        }
    }

    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// The hash of the bytes that were written so far.
    pub fn hash(&self) -> u128 {
        self.hash
    }

    #[allow(unused)]
    pub fn into_inner(self) -> T {
        self.inner
    }
}

impl<T> Write for OffsetTrackingWriter<T>
where
    T: Write,
{
    fn write(&mut self, buf: &[u8]) -> Result<usize, Error> {
        match self.inner.write(buf) {
            Ok(size) => {
                self.offset += size as u64;
                self.hash = crate::trailer::fnv1a_128_extend(self.hash, &buf[..size]);
                Ok(size)
            }
            Err(err) => Err(err),
        }
    }

    fn flush(&mut self) -> Result<(), Error> {
        self.inner.flush()
    }

    fn write_all(&mut self, buf: &[u8]) -> Result<(), Error> {
        self.inner.write_all(buf).map(|_| {
            self.offset += buf.len() as u64;
            self.hash = crate::trailer::fnv1a_128_extend(self.hash, buf);
        })
    }
}

#[derive(Debug, PdfFormat)]
#[rename("Catalog")]
pub(crate) struct DocumentCatalog {
    pages: IndirectReference<Pages>,
    struct_tree_root: Option<IndirectReference<StructTreeRoot>>,
    mark_info: Option<MarkInfo>,
    lang: Option<TextString>,
    viewer_preferences: Option<ViewerPreferences>,
    metadata: Option<IndirectReference<Stream<MetadataDict>>>,
    outlines: Option<IndirectReference<Outlines>>,
    page_mode: Option<PageMode>,
    names: Option<Names>,
    page_labels: Option<NumberTree<PageLabel>>,
    #[skip_if("Vec::is_empty")]
    output_intents: Vec<IndirectReference<OutputIntent>>,
    /// The files that are associated with the document as a whole (`/AF`, PDF 2.0).
    #[rename("AF")]
    #[skip_if("Vec::is_empty")]
    #[requires(crate::conformance::Feature::AssociatedFiles)]
    af: Vec<AssociatedFileRef>,
}

/// How a viewer shows the document when it is opened (`/PageMode` of the catalog, ISO 32000-1,
/// 7.7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PdfFormat)]
pub enum PageMode {
    /// Neither the outline nor the thumbnails are shown (the default of viewers).
    UseNone,
    /// The outline (bookmarks) panel is open.
    UseOutlines,
    /// The panel of page thumbnails is open.
    UseThumbs,
    /// Full-screen mode.
    FullScreen,
    /// The panel of optional content groups (layers) is open.
    #[rename("UseOC")]
    UseOc,
    /// The panel of attachments is open.
    UseAttachments,
}

/// The dictionary of a metadata stream (ISO 32000-1, 14.3.2), whose data is an XMP packet.
#[derive(Debug, Default, Clone, PartialEq, PdfFormat)]
#[rename("Metadata")]
#[constant(Subtype = "XML")]
pub struct MetadataDict {}

/// The dictionary of an object stream (ISO 32000-1, 7.5.7).
#[derive(Debug, PdfDictionary)]
#[rename("ObjStm")]
struct ObjectStreamDict {
    /// The number of objects in the stream.
    n: usize,
    /// The offset of the first object in the decoded data.
    first: usize,
}

/// Whether the document is a tagged PDF.
#[derive(Debug, PdfFormat, Default)]
#[omit_type(true)]
struct MarkInfo {
    marked: bool,
}


pub struct DocumentContext<'a> {
    pub(crate) output: OffsetTrackingWriter<Box<dyn Write + 'a>>,
    pub version: Version,
    pub(crate) crossref: CrossRef,
    document_catalog: Option<DocumentCatalog>,
    /// The root of the page tree. It is written when the document is finished, to the reference
    /// in the document catalog.
    page_tree: Pages,
    /// The typed metadata, which is written when the document is finished.
    typed_metadata: Option<crate::metadata::DocumentMetadata>,
    dangling_references: HashSet<RawIndirectReference>,
    /// The device colour space and the ICC profile of the first output intent, and where it is written.
    output_profile: Option<(ColorSpace, Vec<u8>, IndirectReference<Stream<IccProfileDict>>)>,
    /// The ICC profiles that were written, by the key that `icc_color_space` was given.
    icc_profiles: std::collections::HashMap<String, IndirectReference<Stream<IccProfileDict>>>,
    /// Whether the header is written, which fixes how the file is encoded.
    pub(crate) header_written: bool,
    /// What the options and the document (version, PDF/A part) come to.
    pub(crate) resolved: crate::conformance::Resolved,
    /// The standards that the document claims (see `DocumentContext::new`): the level of PDF/A,
    /// the part of PDF/UA and the conformance level of WTPDF.
    pub(crate) standards: crate::conformance::Standards,
    /// Objects (number, serialized bytes) waiting to be written into an object stream.
    pending_objects: Vec<(u32, Vec<u8>)>,
    pending_bytes: usize,
}

/// Flush an object stream once it holds this many objects or bytes.
const OBJECT_STREAM_MAX_OBJECTS: usize = 200;
const OBJECT_STREAM_MAX_BYTES: usize = 256 * 1024;

impl<'a> std::fmt::Debug for DocumentContext<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentContext")
            .field("version", &self.version)
            .field("crossref", &self.crossref)
            .field("document_catalog", &self.document_catalog)
            .field("page_tree", &self.page_tree)
            .field("typed_metadata", &self.typed_metadata)
            .finish()
    }
}

impl<'a> DocumentContext<'a> {
    pub(crate) fn from_writer<W: 'a + Write>(writer: W, version: Version) -> Self {
        let mut context = DocumentContext {
            output: OffsetTrackingWriter::new(Box::new(writer)),
            version,
            crossref: Default::default(),
            document_catalog: None,
            page_tree: Pages::new(),
            typed_metadata: None,
            dangling_references: Default::default(),
            output_profile: None,
            icc_profiles: Default::default(),
            header_written: false,
            // what `OutputProfile` makes of the version, unless `new` says otherwise
            resolved: crate::conformance::Resolved { ascii_only: false, object_streams: false, xref_streams: false, compression: None },
            standards: crate::conformance::Standards { pdfa: None, pdfua: None, wtpdf: None, pdfx: None },
            pending_objects: Vec::new(),
            pending_bytes: 0,
        };
        context.document_catalog = Some(DocumentCatalog {
            pages: context.create_reference(),
            struct_tree_root: None,
            mark_info: None,
            lang: None,
            viewer_preferences: None,
            metadata: None,
            outlines: None,
            page_mode: None,
            names: None,
            page_labels: None,
            output_intents: Vec::new(),
            af: Vec::new(),
        });
        context
    }

    /// Writes the header before the first object. (It is not written when the document is made,
    /// so that the options that decide how it looks can be set first.)
    fn start_pdf(&mut self) -> Result<(), Error> {
        if self.header_written {
            return Ok(());
        }
        self.header_written = true;
        writeln!(self.output, "{}", self.version.header())?;
        if !self.resolved.ascii_only {
            // the comment with bytes above 127 tells tools that the file is binary
            self.output.write_all(b"%\xff\xff\xff\xff\n")?;
        }
        Ok(())
    }

    /// Creates a reference for an object that is written later with `write_reserved_object`, so
    /// that other objects can refer to it before it exists.
    pub fn create_reference<T>(&mut self) -> IndirectReference<T> {
        let num = self.crossref.add_entry(0, 0);
        let reference = IndirectReference::new(i64::from(num), 0);
        self.dangling_references.insert(reference.raw());
        reference
    }

    /// Write an indirect object to the context and return an indirect reference to it.
    pub fn write_object<T: IndirectObject>(
        &mut self,
        object: T,
    ) -> Result<IndirectReference<T>, Error> {
        self.write_object_fn(|_, _| Ok(object))
    }

    pub fn write_object_fn<T: IndirectObject>(
        &mut self,
        fun: impl FnOnce(&mut Self, IndirectReference<T>) -> Result<T, Error>,
    ) -> Result<IndirectReference<T>, Error> {
        // add placeholder entry to crossref
        let num = self.crossref.add_entry(0, 0);
        let reference = IndirectReference::new(i64::from(num), 0);
        let object = fun(self, reference)?;

        self.write_indirect_object(object, reference.raw())?;
        Ok(reference)
    }

    fn write_indirect_object<T: IndirectObject>(
        &mut self,
        object: T,
        reference: RawIndirectReference,
    ) -> Result<(), Error> {
        self.start_pdf()?;
        let mut bytes = Vec::new();
        object.write_indirect(&mut Formatter::new(&mut bytes).with_serialization(self.serialization_profile()))?;

        if self.resolved.object_streams && reference.1 == 0 && !T::IS_STREAM {
            self.pending_bytes += bytes.len();
            self.pending_objects.push((reference.0 as u32, bytes));
            if self.pending_objects.len() >= OBJECT_STREAM_MAX_OBJECTS
                || self.pending_bytes >= OBJECT_STREAM_MAX_BYTES
            {
                self.flush_object_stream()?;
            }
            return Ok(());
        }

        // update placeholder entry in crossref
        self.crossref.get_entry_mut(reference.0 as u32).0 = self.output.offset();
        writeln!(self.output, "{} {} obj", reference.0, reference.1)?;
        self.output.write_all(&bytes)?;
        write!(self.output, "\nendobj\n")?;
        Ok(())
    }

    /// Writes all pending objects into one compressed object stream.
    fn flush_object_stream(&mut self) -> Result<(), Error> {
        if self.pending_objects.is_empty() {
            return Ok(());
        }
        let objects = std::mem::take(&mut self.pending_objects);
        self.pending_bytes = 0;

        let mut header = String::new();
        let mut body = Vec::new();
        for (num, bytes) in &objects {
            header.push_str(&format!("{} {} ", num, body.len()));
            body.extend_from_slice(bytes);
            body.push(b'\n');
        }
        let dict = ObjectStreamDict {
            n: objects.len(),
            first: header.len(),
        };
        let mut data = header.into_bytes();
        data.extend_from_slice(&body);
        let stream = self.encoded_stream(dict, &data)?;

        let stream_ref = self.write_object(stream)?;
        for (index, (num, _)) in objects.iter().enumerate() {
            self.crossref
                .set_compressed(*num, stream_ref.number() as u32, index as u32);
        }
        Ok(())
    }

    /// Writes a page and adds it to the page tree of the document.
    pub fn add_page(&mut self, page: Page) -> Result<IndirectReference<Page>, Error> {
        let reference = self.create_reference();
        self.add_reserved_page(reference, page)?;
        Ok(reference)
    }

    /// Like `add_page`, but writes the page to a reference from `create_reference`, for when
    /// other objects have to refer to the page before it is finished.
    pub fn add_reserved_page(
        &mut self,
        reference: IndirectReference<Page>,
        mut page: Page,
    ) -> Result<(), Error> {
        if page.group.is_some() {
            self.require(crate::conformance::Feature::Transparency)?;
        }
        page.set_parent(self.page_tree_reference());
        self.write_reserved_object(reference, page)?;
        self.page_tree.kids.push(reference.into());
        self.page_tree.count += 1;
        Ok(())
    }

    fn page_tree_reference(&self) -> IndirectReference<Pages> {
        self.document_catalog
            .as_ref()
            .expect("No document catalog")
            .pages
    }

    /// Writes an object to a reference obtained from `create_reference`.
    pub fn write_reserved_object<T: IndirectObject>(
        &mut self,
        reference: IndirectReference<T>,
        object: T,
    ) -> Result<(), Error> {
        self.dangling_references.remove(&reference.raw());
        self.write_indirect_object(object, reference.raw())
    }

    /// Sets the root of the structure tree (`/StructTreeRoot`) of the document catalog.
    pub fn set_struct_tree_root(&mut self, root: IndirectReference<StructTreeRoot>) {
        if let Some(catalog) = self.document_catalog.as_mut() {
            catalog.struct_tree_root = Some(root);
        }
    }

    /// Sets whether the document is a tagged PDF (`/MarkInfo << /Marked true >>`).
    pub fn set_marked(&mut self, marked: bool) {
        if let Some(catalog) = self.document_catalog.as_mut() {
            catalog.mark_info = Some(MarkInfo { marked });
        }
    }

    /// Sets the natural language of the document (`/Lang`), a BCP 47 language tag.
    pub fn set_lang(&mut self, lang: &str) {
        if let Some(catalog) = self.document_catalog.as_mut() {
            catalog.lang = Some(TextString(lang.to_owned()));
        }
    }

    /// Sets the metadata of the document (`/Metadata` of the catalog, ISO 32000-1, 14.3.2) to
    /// the XMP packet `xmp`. The stream is not compressed, so that tools that do not parse PDF can
    /// find the metadata (as XMP recommends).
    ///
    /// The packet is written as it is: that it identifies the standards of the document
    /// is up to the caller. The document information dictionary has nothing of it. A document that has
    /// the metadata of `set_document_metadata` cannot have a packet of the caller (an error).
    pub fn set_metadata(&mut self, xmp: &str) -> Result<(), Error> {
        if self.typed_metadata.is_some() {
            return Err(crate::metadata::MetadataError::TwoPackets.into());
        }
        self.write_metadata(xmp)
    }

    fn write_metadata(&mut self, xmp: &str) -> Result<(), Error> {
        // the packet has to be readable as it is, so it is not filtered, and in an ASCII-only file
        // its characters are written as references
        let data = if self.resolved.ascii_only { ascii_xml(xmp)? } else { xmp.to_owned() };
        let stream = Stream::new(MetadataDict {}, data.into_bytes()).keep_unfiltered();
        let reference = self.write_object(stream)?;
        if let Some(catalog) = self.document_catalog.as_mut() {
            catalog.metadata = Some(reference);
        }
        Ok(())
    }

    /// Sets the metadata of the document from `metadata` (see `set_metadata`). The packet
    /// identifies the file as the standards that the document is written for
    /// (`DocumentContext::new`): PDF/A, PDF/UA and WTPDF, with the level or part of each.
    #[deprecated(since = "0.3.0", note = "use `set_document_metadata` with `DocumentMetadata::try_from(&metadata)?`, which also writes the document information dictionary")]
    pub fn set_xmp(&mut self, metadata: &crate::xmp::XmpMetadata) -> Result<(), Error> {
        self.set_metadata(&metadata.to_xml(self.standards))
    }

    /// Sets the metadata of the document. The XMP packet has all of it and identifies the standards
    /// that the document is written for; the document information dictionary has the entries that
    /// the version and the standards allow (see `DocumentMetadata::to_info`).
    ///
    /// Both are written when the document is finished, and a second call replaces the metadata of
    /// the first. The metadata cannot be combined with a packet of `set_metadata` or `set_xmp`.
    ///
    /// The dictionary has no custom entries: a custom property is an extension of the XMP packet
    /// (`DocumentMetadata::extensions`).
    pub fn set_document_metadata(&mut self, metadata: &crate::metadata::DocumentMetadata) -> Result<(), Error> {
        let has_packet = self.document_catalog.as_ref().is_some_and(|catalog| catalog.metadata.is_some());
        if has_packet {
            return Err(crate::metadata::MetadataError::TwoPackets.into());
        }
        // (what cannot be written is an error here, and not at the end)
        metadata.to_xml(self.standards)?;
        self.typed_metadata = Some(metadata.clone());
        Ok(())
    }

    /// Sets the document outline (bookmarks): the tree of `items` becomes the `/Outlines` entry of
    /// the document catalog. The pages that the destinations refer to may not be written yet.
    pub fn set_outlines(&mut self, items: &[OutlineItem]) -> Result<(), Error> {
        if items.is_empty() {
            return Ok(());
        }
        let root: IndirectReference<Outlines> = self.create_reference();
        let root_entry: IndirectReference<OutlineEntry> = IndirectReference::new(root.raw().0, root.raw().1);
        let (first, last, count) = self.write_outline_level(items, root_entry)?;
        self.write_reserved_object(
            root,
            Outlines {
                first,
                last,
                count,
            },
        )?;
        if let Some(catalog) = self.document_catalog.as_mut() {
            catalog.outlines = Some(root);
        }
        Ok(())
    }

    /// Writes the siblings `items` below `parent`. Returns the first and the last of them and
    /// the number of items that are visible at this level and below.
    fn write_outline_level(
        &mut self,
        items: &[OutlineItem],
        parent: IndirectReference<OutlineEntry>,
    ) -> Result<(Option<IndirectReference<OutlineEntry>>, Option<IndirectReference<OutlineEntry>>, i64), Error> {
        let references: Vec<IndirectReference<OutlineEntry>> =
            items.iter().map(|_| self.create_reference()).collect();
        let mut visible = 0;
        for (index, item) in items.iter().enumerate() {
            let (first, last, descendants) = self.write_outline_level(&item.children, references[index])?;
            visible += 1 + if item.open { descendants } else { 0 };
            // only an action has both the page and the structure element
            let destination = item.destination.clone();
            let (dest, action) = if destination.structure.is_some() {
                (None, Some(GoToAction { destination }))
            } else {
                (Some(destination), None)
            };
            let entry = OutlineEntry {
                title: TextString(item.title.clone()),
                parent,
                prev: index.checked_sub(1).map(|i| references[i]),
                next: references.get(index + 1).copied(),
                first,
                last,
                count: (descendants > 0).then(|| if item.open { descendants } else { -descendants }),
                dest,
                a: action,
            };
            self.write_reserved_object(references[index], entry)?;
        }
        Ok((references.first().copied(), references.last().copied(), visible))
    }

    /// Writes an embedded file stream (`EmbeddedFile`) with the data `bytes` and the dictionary
    /// `dict` (the MIME type and the parameters), compressed if the document compresses its
    /// streams, and returns the reference to it.
    ///
    /// The writer does not add where the file is associated or registered: see
    /// [`write_file_spec`](Self::write_file_spec), [`write_associated_file`](Self::write_associated_file)
    /// and [`register_embedded_file`](Self::register_embedded_file).
    ///
    /// The type of the compression depends on the profile (the document's), which is why this
    /// is not `write_object`: it checks that the file allows embedded files.
    pub fn write_embedded_file(&mut self, dict: EmbeddedFileDict, bytes: &[u8]) -> Result<EmbeddedFileRef, Error> {
        self.require(crate::conformance::Feature::EmbeddedFiles)?;
        let stream = self.encoded_stream(dict, bytes)?;
        self.write_object(stream)
    }

    /// Writes a file specification (`FileSpec`) and returns the reference to it. A file
    /// specification with `/AFRelationship` needs a file that allows associated files.
    pub fn write_file_spec(&mut self, spec: FileSpec) -> Result<FileSpecRef, Error> {
        self.require(crate::conformance::Feature::EmbeddedFiles)?;
        if spec.relationship().is_some() {
            self.require(crate::conformance::Feature::AssociatedFiles)?;
        }
        self.write_object(spec)
    }

    /// Writes an associated file: the data `bytes` as an embedded file stream with the type and
    /// the metadata of `options`, and the file specification that refers to it with the
    /// relationship of `options`. This is the one call for the common case; nothing is
    /// attached to the document or put into a name tree by it: use
    /// [`add_associated_file`](Self::add_associated_file) and
    /// [`register_embedded_file`](Self::register_embedded_file) as the standard and the
    /// document need them.
    ///
    /// The size of the parameters is the number of bytes of `bytes`, and the checksum its MD5
    /// ([`md5`](crate::file_spec::md5)); the modification date is `options.mod_date`, and none
    /// is invented.
    pub fn write_associated_file(
        &mut self,
        bytes: &[u8],
        options: AssociatedFileOptions,
    ) -> Result<AssociatedFileRef, Error> {
        self.require(crate::conformance::Feature::EmbeddedFiles)?;
        self.require(crate::conformance::Feature::AssociatedFiles)?;
        let size = i64::try_from(bytes.len()).map_err(|_| {
            Error::new(std::io::ErrorKind::InvalidInput, "the embedded file is too large for the size parameter")
        })?;
        let params = EmbeddedFileParams {
            size: Some(size),
            mod_date: options.mod_date.clone(),
            creation_date: None,
            check_sum: Some(crate::object::ByteString(crate::file_spec::md5(bytes).to_vec())),
        };
        let mut dict = EmbeddedFileDict::new(options.media_type.clone());
        dict.params = Some(params);
        let stream = self.write_embedded_file(dict, bytes)?;
        let mut spec = FileSpec::embedded(options.fallback(), options.filename.clone(), stream)
            .with_relationship(options.relationship);
        if let Some(description) = options.description.clone() {
            spec = spec.with_description(description);
        }
        self.write_associated_file_spec(spec)
    }

    /// Writes the file specification `spec` as an associated file and returns the handle to it,
    /// for a file specification that was built already (a shared stream, or a stream of its
    /// own). Fails if the specification has no relationship: an `/AF` array may only hold
    /// file specifications with one.
    pub fn write_associated_file_spec(&mut self, spec: FileSpec) -> Result<AssociatedFileRef, Error> {
        if spec.relationship().is_none() {
            return Err(Error::new(
                std::io::ErrorKind::InvalidInput,
                "an associated file needs a relationship (`FileSpec::with_relationship`)",
            ));
        }
        Ok(AssociatedFileRef::new(self.write_file_spec(spec)?))
    }

    /// Associates the file `file` with the document as a whole (`/AF` of the catalog). It is
    /// not a document attachment that viewers list: for that, see
    /// [`register_embedded_file`](Self::register_embedded_file).
    pub fn add_associated_file(&mut self, file: AssociatedFileRef) -> Result<(), Error> {
        self.require(crate::conformance::Feature::AssociatedFiles)?;
        if let Some(catalog) = self.document_catalog.as_mut() {
            catalog.af.push(file);
        }
        Ok(())
    }

    /// Puts the file specification `file` into the `/Names /EmbeddedFiles` name tree of the
    /// document, so that viewers list it as an attachment. The destinations that are set are
    /// kept (and the embedded files when the destinations are set).
    ///
    /// A key that is already in the tree with another file specification is an error: the
    /// older file is kept rather than silently replaced. The same file specification under the
    /// same key again is fine.
    pub fn register_embedded_file(&mut self, key: crate::object::ByteString, file: FileSpecRef) -> Result<(), Error> {
        self.require(crate::conformance::Feature::EmbeddedFiles)?;
        if let Some(catalog) = self.document_catalog.as_mut() {
            let tree = catalog
                .names
                .get_or_insert_with(Names::default)
                .embedded_files
                .get_or_insert_with(EmbeddedFilesTree::default);
            if let Some(existing) = tree.names.get(&key.0) {
                if *existing != file {
                    return Err(Error::new(
                        std::io::ErrorKind::InvalidInput,
                        format!(
                            "the embedded files tree already has `{}` for another file specification",
                            String::from_utf8_lossy(&key.0)
                        ),
                    ));
                }
                return Ok(());
            }
            tree.names.insert(key.0, file);
        }
        Ok(())
    }

    /// Writes a namespace dictionary (`/Type /Namespace`, PDF 2.0) and returns the reference to
    /// it, for the `ns` of structure elements and attribute objects and for the `namespaces`
    /// of the structure tree root (which has to list every namespace that is used).
    pub fn write_namespace(&mut self, namespace: crate::structure_tree::Namespace) -> Result<crate::structure_tree::NamespaceRef, Error> {
        self.require(crate::conformance::Feature::StructureNamespaces)?;
        self.write_object(namespace)
    }

    /// Sets the named destinations of the document (`/Names /Dests` of the catalog): a viewer
    /// that opens `document.pdf#name` jumps to the destination called `name`. The names are byte
    /// strings; if one is given more than once, the last destination counts. The pages that the
    /// destinations refer to may not be written yet, and neither the structure elements. Structure
    /// destinations need PDF 2.0, which is checked when the document is finished.
    pub fn set_named_destinations(
        &mut self,
        destinations: impl IntoIterator<Item = (Vec<u8>, crate::annotation::Destination)>,
    ) {
        let names: std::collections::BTreeMap<_, _> = destinations.into_iter().collect();
        if names.is_empty() {
            return;
        }
        if let Some(catalog) = self.document_catalog.as_mut() {
            catalog
                .names
                .get_or_insert_with(Names::default)
                .dests = Some(DestinationTree { names });
        }
    }

    /// Writes an ICC profile as a stream and returns the reference, to make a colour space of it
    /// (`IccBasedColorSpace`) or an output intent. `components` is the number of colour
    /// components of the profile (3 for RGB). It is compressed if the document compresses streams.
    pub fn write_icc_profile(
        &mut self,
        profile: Vec<u8>,
        components: i64,
    ) -> Result<IndirectReference<Stream<IccProfileDict>>, Error> {
        // a profile that cannot be read is the caller's to judge: only a version that is known to
        // be 3 or later (version 3 does not exist as a profile version; it is treated like 4) is
        // refused where the file does not allow it
        if crate::icc::inspect_profile(&profile).is_ok_and(|info| info.major_version >= 3) {
            self.require(crate::conformance::Feature::IccProfileV4)?;
        }
        let dict = IccProfileDict { n: components };
        let stream = self.encoded_stream(dict, &profile)?;
        self.write_object(stream)
    }

    /// The colour space of an ICC profile that the document writes once, whatever the number of
    /// pages that use it: the first call with a `key` writes the profile that `profile` makes, the
    /// next ones give the same space. `components` is as for `write_icc_profile`.
    pub fn icc_color_space(
        &mut self,
        key: &str,
        profile: impl FnOnce() -> Vec<u8>,
        components: i64,
    ) -> Result<crate::color_space::IccBasedColorSpace, Error> {
        if let Some(reference) = self.icc_profiles.get(key) {
            return Ok(crate::color_space::IccBasedColorSpace(*reference));
        }
        let reference = self.write_icc_profile(profile(), components)?;
        self.icc_profiles.insert(key.to_owned(), reference);
        Ok(crate::color_space::IccBasedColorSpace(reference))
    }

    /// Adds an output intent (`/OutputIntents` of the catalog) with an embedded ICC profile.
    ///
    /// An intent with the profile of the first one refers to the same stream.
    ///
    /// Fails if the profile does not have 1, 3 or 4 components.
    pub fn add_output_intent(
        &mut self,
        intent: OutputIntentDesc,
    ) -> Result<(), Error> {
        let color_space = match intent.components {
            1 => ColorSpace::DeviceGray,
            3 => ColorSpace::DeviceRGB,
            4 => ColorSpace::DeviceCMYK,
            other => {
                return Err(Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("the profile of an output intent has {other} components, not 1, 3 or 4"),
                ))
            }
        };
        // the intents of a file that is for several standards refer to one profile (ISO 19005-2, 6.2.3)
        let profile = match &self.output_profile {
            Some((space, bytes, written)) if *space == color_space && *bytes == intent.profile => *written,
            _ => {
                let bytes = intent.profile.clone();
                let written = self.write_icc_profile(intent.profile, intent.components)?;
                self.output_profile.get_or_insert((color_space, bytes, written));
                written
            }
        };
        let output_intent = self.write_object(OutputIntent {
            subtype: intent.subtype,
            output_condition_identifier: TextString(intent.output_condition_identifier),
            registry_name: None,
            info: intent.info.map(TextString),
            dest_output_profile: Some(profile),
        })?;
        if let Some(catalog) = self.document_catalog.as_mut() {
            catalog.output_intents.push(output_intent);
        }
        Ok(())
    }

    /// The device colour space that the output intent of the document defines (that of the first
    /// one, if there are several), or `None` if the document has none yet. It is the space to
    /// composite transparency in: PDF/X does not allow `DeviceRGB` groups in a document for CMYK.
    pub fn output_color_space(&self) -> Option<ColorSpace> {
        self.output_profile.as_ref().map(|&(space, ..)| space)
    }

    /// Whether `profile` is the ICC profile of the output intent of the document (that of the first
    /// one, if there are several). An object with this profile has the colours of the device, and in a
    /// document for CMYK it should be written with those (`DeviceCMYK`) and not with the profile: PDF/X-4
    /// does not allow that, and a conversion from the profile to itself can change the inks (a black that
    /// is only the black ink becomes one of all four).
    pub fn is_output_profile(&self, profile: &[u8]) -> bool {
        self.output_profile.as_ref().is_some_and(|(_, bytes, _)| bytes == profile)
    }

    /// Sets how viewers show the document when it is opened (`/PageMode`), for example with the
    /// outline panel open (`PageMode::UseOutlines`).
    pub fn set_page_mode(&mut self, mode: PageMode) {
        if let Some(catalog) = self.document_catalog.as_mut() {
            catalog.page_mode = Some(mode);
        }
    }

    /// Makes viewers show the `Title` of the document information instead of the file name.
    pub fn set_display_doc_title(&mut self, display: bool) {
        self.viewer_preferences_mut().display_doc_title = Some(display);
    }

    /// Sets the viewer preferences of the document (`/ViewerPreferences`), replacing the ones set
    /// before.
    ///
    /// Fails if an entry is newer than the version of the file (`PrintScaling` needs PDF 1.6;
    /// `Duplex`, `PickTrayByPDFSize`, `PrintPageRange` and `NumCopies` need PDF 1.7). Entries that
    /// are set through `viewer_preferences_mut` are checked when the document is finished.
    pub fn set_viewer_preferences(&mut self, preferences: ViewerPreferences) -> Result<(), Error> {
        for feature in preferences.features() {
            self.require(feature)?;
        }
        if let Some(catalog) = self.document_catalog.as_mut() {
            catalog.viewer_preferences = Some(preferences);
        }
        Ok(())
    }

    /// The viewer preferences of the document, to change single entries. The document has none
    /// until this is called (or one of the setters).
    pub fn viewer_preferences_mut(&mut self) -> &mut ViewerPreferences {
        self.document_catalog
            .as_mut()
            .expect("No document catalog")
            .viewer_preferences
            .get_or_insert_with(ViewerPreferences::default)
    }

    /// Sets the labels of the pages (`/PageLabels`): `ranges` pairs the index of the first page of
    /// a range (counted from 0) with the label of its pages. A range goes on up to the start of
    /// the next one. A document must have a range that starts at page 0, so one with decimal
    /// numbers is added if `ranges` has none; if a start is given twice, the last label counts.
    pub fn set_page_labels(&mut self, ranges: impl IntoIterator<Item = (usize, PageLabel)>) {
        let mut nums: BTreeMap<i64, PageLabel> = ranges
            .into_iter()
            .map(|(page, label)| (page as i64, label))
            .collect();
        if nums.is_empty() {
            return;
        }
        nums.entry(0)
            .or_insert_with(|| PageLabel::numbered(PageLabelStyle::Decimal, 1));
        if let Some(catalog) = self.document_catalog.as_mut() {
            catalog.page_labels = Some(NumberTree { nums });
        }
    }

    fn write_trailer(
        &mut self,
        crossref_offset: u32,
        document_catalog: IndirectReference<DocumentCatalog>,
        document_info: Option<IndirectReference<DocumentInfo>>,
    ) -> Result<(), Error> {
        let mut trailer = Trailer {
            crossref_offset,
            document_catalog,
            document_info,
        };
        trailer.write(self)?;
        Ok(())
    }

    fn write_document_catalog(&mut self) -> Result<IndirectReference<DocumentCatalog>, Error> {
        let page_tree = std::mem::take(&mut self.page_tree);
        self.write_reserved_object(self.page_tree_reference(), page_tree)?;
        let mut catalog = self.document_catalog.take().expect("No document catalog");
        if let Some(preferences) = &catalog.viewer_preferences {
            for feature in preferences.features() {
                self.require(feature)?;
            }
        }
        // PDF/A-4f wants the `EmbeddedFiles` name tree in the name dictionary, empty or not
        // (ISO 19005-4, 6.9): the writer of a file of that level adds it.
        if self.standards.pdfa == Some(crate::conformance::PdfALevel::Pdfa4f) {
            catalog
                .names
                .get_or_insert_with(Names::default)
                .embedded_files
                .get_or_insert_with(EmbeddedFilesTree::default);
        }
        self.write_object(catalog)
    }

    /// Finish the `Context` and flush all remaining writes.
    pub fn finish(mut self) -> Result<(), Error> {
        self.start_pdf()?;
        let mut info = InfoDictionary { entries: DocumentInfo::new(), trapped: None };
        if let Some(mut metadata) = self.typed_metadata.take() {
            if self.standards.pdfx.is_some() && !metadata.has_document_id() {
                // the hash of the content, as in the identifier of the file: the same document has the same one
                self.flush_object_stream()?;
                let packet = metadata.to_xml(self.standards)?;
                let hash = crate::trailer::fnv1a_128_extend(self.output.hash(), packet.as_bytes());
                metadata.document_id = Some(crate::metadata::uuid(hash));
            }
            info.entries = metadata.to_info(self.version, self.standards);
            info.trapped = metadata.trapped_entry(self.version, self.standards);
            self.write_metadata(&metadata.to_xml(self.standards)?)?;
        }
        let document_catalog = self.write_document_catalog()?;
        let has_info = !info.entries.is_empty() || info.trapped.is_some();
        let document_info = if has_info { Some(self.write_object(info)?.convert()) } else { None };

        // the page tree is only written with the document catalog
        for dangling_ref in &self.dangling_references {
            error!(
                "Created indirect reference {:?} but never assigned an object to it!",
                dangling_ref
            )
        }

        self.flush_object_stream()?;

        if self.resolved.xref_streams {
            let mut trailer = Trailer {
                crossref_offset: 0,
                document_catalog,
                document_info,
            };
            trailer.write_xref_stream(&mut self)?;
            return self.output.flush();
        }

        let offset = self.output.offset();
        self.crossref.write_table(&mut self.output)?;
        self.write_trailer(offset as u32, document_catalog, document_info)?;
        self.output.flush()
    }

    pub(crate) fn current_offset(&self) -> u64 {
        self.output.offset()
    }

    /// What objects that are written may have, for `Formatter::with_profile`.
    pub(crate) fn serialization_profile(&self) -> SerializationProfile {
        SerializationProfile {
            version: self.version,
            standards: self.standards,
            resolved: self.resolved,
            checked: true,
        }
    }
}

#[cfg(test)]
mod ascii_xml_tests {
    use super::ascii_xml;

    #[test]
    fn characters_in_text_and_values_become_references() {
        assert_eq!(
            ascii_xml("<a b=\"für\">€ & ä</a>").unwrap(),
            "<a b=\"f&#xFC;r\">&#x20AC; & &#xE4;</a>"
        );
        assert_eq!(ascii_xml("plain <b/>").unwrap(), "plain <b/>");
        assert_eq!(ascii_xml("<a b='x>y'>ü</a>").unwrap(), "<a b='x>y'>&#xFC;</a>");
    }

    #[test]
    fn the_byte_order_mark_of_the_packet_is_left_out() {
        assert_eq!(
            ascii_xml("<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x/>").unwrap(),
            "<?xpacket begin=\"\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x/>"
        );
    }

    #[test]
    fn places_without_references_are_errors() {
        for bad in ["<ä/>", "<a ä=\"1\"/>", "<!-- ü -->", "<![CDATA[ü]]>", "<?pi ü?>"] {
            assert!(ascii_xml(bad).is_err(), "{bad}");
        }
    }
}
