<!---
    Copyright 2018 Manuel Reinhardt
 
    Licensed under the Apache License, Version 2.0 (the "License");
    you may not use this file except in compliance with the License.
    You may obtain a copy of the License at
 
        http://www.apache.org/licenses/LICENSE-2.0
 
    Unless required by applicable law or agreed to in writing, software
    distributed under the License is distributed on an "AS IS" BASIS,
    WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
    See the License for the specific language governing permissions and
    limitations under the License.
-->

# Lemon PDF Writer 🍋

A low-level, typed writer for PDF documents. `lemon_pdf` streams objects to any
`std::io::Write` and keeps the cross-reference table, page tree and resource
dictionaries consistent for you. It does **not** do layout, text shaping or font
parsing, and it does not subset fonts: you bring the font program (see
[Fonts](#fonts)).

Covered: pages and content streams, the 14 standard fonts, Type 0 / CIDFont
structures, images (soft masks, ICC-based colour), axial, radial and mesh
shadings, tiling patterns, annotations and destinations, outlines, page labels,
tagged-PDF structure trees (with the namespaces, roles and attributes of PDF 2.0),
embedded and associated files, document metadata (XMP and the information
dictionary) and output intents.

```rust
use lemon_pdf::pagetree::Page;
use lemon_pdf::conformance::{OutputProfile, V17};
use lemon_pdf::{DocumentContext };

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut buffer = Vec::new();
    let mut context = OutputProfile::<V17>::recommended().build(&mut buffer);
    let mut page = Page::new();
    page.add_content(&mut context, |_page| Ok(()))?;
    context.add_page(page)?;
    context.finish()?;
    assert!(buffer.starts_with(b"%PDF-1.7"));
    Ok(())
}
```

See `examples/` for text, graphics, shadings, soft masks, associated files
(`associated_files.rs`), native MathML tagging (`native_mathml.rs`) and document
metadata (`metadata.rs`).

## Output profiles

How a file is written is chosen with an `OutputProfile<Version, Standard, Encoding>`, whose
types are the version of PDF (`V14`..`V17`, `V20` for PDF 2.0), the standard
(`standard::Pdfa2b`, ..., `standard::Pdfa4`, `Pdfa4e`, `Pdfa4f`, `standard::Pdfua1`,
`standard::Pdfua2`, `standard::WtpdfAccessibility`, `standard::WtpdfReuse`, `standard::Pdfx4`) and the encoding
(`Binary` or `AsciiOnly`: every stream in base 85, no binary marker, no object or
cross-reference streams; PDF/A has no file of only ASCII bytes). A standard and a version have
to fit: PDF/A-1 to -3 and PDF/UA-1 are PDF 1.n files, PDF/X-4 is PDF 1.6, PDF/A-4, PDF/UA-2 and WTPDF 1.0 are PDF
2.0, and the combination that does not fit does not compile.

The standards are what the XMP metadata of the file identifies (when `set_document_metadata` writes it):
`pdfaid:part` and `pdfaid:conformance` for PDF/A, `pdfuaid:part` and `pdfuaid:rev` (2024 for
part 2) for PDF/UA, `pdfxid:GTS_PDFXVersion` for PDF/X, and a PDF Declaration (`pdfd:conformsTo`) for WTPDF. A file can conform to
several standards at once, like PDF/A-4f with PDF/UA-2; the standard types do not compose, so a
program that wants a combination implements `Standard` for a type of its own and sets its
constants.

Choosing a profile is not a claim that the document conforms to the standard: the writer
refuses what the standard forbids (fonts that are not embedded, say), but the reading order,
the roles of the structure tree and the alternate texts of the content are the author's.
`tests/verapdf.rs` validates the documents that the writer makes with veraPDF for PDF/A, PDF/UA
and WTPDF. Nothing validates PDF/X-4 here, which veraPDF does not know: check such a file with a preflight tool. A new profile has no optional feature on, and `recommended()` has the
ones that its types allow (compressed streams, object streams). Features are switched on
with methods (`enable_compression`, `enable_compression_with(FlateLevel)`,
`enable_xref_streams`, `enable_object_streams`) that only exist for the profiles that support
them: cross-reference streams and object streams (which bring the former with them) need PDF
1.5, not PDF/A-1 and a binary file, so for the others the call does not compile. The profile's `config()` has no type parameters
(`WriterConfig`), says which features are on, and is the only way to make the configuration
that `DocumentContext::new` takes. A program that learns the level when it runs matches on it
and makes the profile of each case.

## Metadata

`DocumentContext::set_document_metadata` takes a `DocumentMetadata`: the properties of Dublin Core
(titles, descriptions and rights in several languages, authors, contributors, publishers, keywords,
languages, identifiers, source, relations, types, dates), the timestamps and programs of XMP, and
properties of other schemas (`XmpSchema`). It writes them as XMP, with the identification of the
standards of the profile, and derives the document information dictionary, so the two agree.
The dictionary has no custom entries: a custom property belongs in an `XmpSchema`.

- A `Date` keeps the precision that it is given with (`"2020-06".parse()`), and days that the
  calendar does not have are refused. `dates` are about the work (its publication, say) and are only
  in XMP; `creation_date` and `modification_date` are about the file. The writer never reads the
  clock.
- PDF 2.0 deprecates all of the dictionary but the two dates, so only they are written there, and
  PDF/A-4 has no dictionary. PDF/A-1 wants the entries to be equivalent to XMP, so it has no `Author`
  if there are several authors, and only the dates that have a time and a zone and no fraction of a second.
- The schema of a custom property is described in the packet for PDF/A-1 to -3, as they want it. The
  RELAX NG file that PDF/A-4 recommends is not written. Values can be lists, localized texts and
  structures (`XmpStruct`), but not have qualifiers.

The crate has the properties that XMP itself defines. Other vocabularies are the caller's: the example
`metadata.rs` writes the journal, the version and the licence of a scientific article and the ORCID iD
of an author, in the namespaces that publishers use.

`set_metadata` writes an XMP packet of the caller instead, and cannot be combined with this. The older
`set_xmp` is deprecated; `DocumentMetadata::try_from(&xmp_metadata)?` converts its argument.

## Embedded and associated files

A file that is embedded in a PDF is an `EmbeddedFile` stream (`EmbeddedFileDict`: the MIME type
and the size, dates and checksum of the data), named by a `FileSpec` (the names, a description
and the reference to the stream). A file specification with an `/AFRelationship` is an
*associated file*: it says how the file relates to the object that refers to it, in the `AF`
array of a structure element (`StructElem::af`), or of the document catalog
(`DocumentContext::add_associated_file`). `DocumentContext::write_associated_file` writes the
stream and the file specification in one call and returns the `AssociatedFileRef` that the
arrays take. Registration as a document attachment (`/Names /EmbeddedFiles`) is separate:
`DocumentContext::register_embedded_file`, and a name that is already taken by another file
is an error. The file bytes and their metadata are the caller's: the writer records the size
and the checksum (MD5) of what it is given and never invents a date.

Associated files and the namespaces of PDF 2.0 need PDF 2.0, except associated files in
PDF/A-3, which has five relationships (not `EncryptedPayload`, `FormData` and `Schema`) and
wants every embedded file associated. PDF/A-4 has no embedded files but PDF/A-4f has them.

## Structure namespaces

A structure element is in the default standard structure namespace of PDF 1.7
(`http://iso.org/pdf/ssn`) unless it has a namespace (`StructElem::ns`). PDF 2.0 adds the
standard structure namespace of PDF 2.0 (`http://iso.org/pdf2/ssn`) with its own roles
(`Title`, `Aside`, `DocumentFragment`, `FENote`, `Sub`, `Em`, `Strong`, `Artifact`, `Hn`
above `H6`), MathML (`http://www.w3.org/1998/Math/MathML`) and custom namespaces. They are
`Namespace` dictionaries, written with `DocumentContext::write_namespace` and listed in
`StructTreeRoot::namespaces`; a namespace may map its roles to other namespaces
(`/RoleMapNS`). A structure element in a namespace can have any name of it
(`StructType::Other`), like the MathML `math`, `mfrac` or `mo`; its attributes are in an
`AttributeObject::namespaced` (`/O /NSO` and `/NS`). The writer does not parse or map the
names of a namespace: the caller supplies the roles and attributes that the namespace
defines. The structure tree root can have an `IDTree` (the `ID` of elements to the elements)
and elements can refer to other elements (`StructElem::references`, `/Ref`).

A `Destination` is a point on a page. `Destination::with_element` makes it a structure
destination, which leads to a structure element as well (PDF 2.0; PDF/UA-2 and WTPDF 1.0 want it
of every destination within the document). Links, named destinations and outline items take the
same type and have both: `/D` for software that only knows pages, and `/SD`.

## Fonts

The standard 14 fonts need no embedding. Any other font is embedded with
`DocumentContext::embed_cid_font`, which writes a Type 0 font with a CIDFont and `Identity-H`: the
caller reads, subsets and measures the font, and gives the font program (TrueType, or the CFF table
of a CID-keyed font), the metrics of the descriptor, and the advance and the text of every CID that
it shows. The widths, the `ToUnicode` map and, for a subset in PDF/A-1, the `CIDSet` are written
from that. For other fonts the crate provides the PDF structures (`FontDescriptor`, `CIDFont`,
`CompositeFont`, `Widths`, `ToUnicodeCMap`, `FontFile2`/`FontFile3` streams, `CIDSet`).

## PDF/A

`lemon_pdf` provides building blocks for PDF/A (XMP metadata, output intents
with an embedded sRGB profile, `CIDSet`, annotation flags, switching off object
streams for PDF/A-1) but does **not** check that a document conforms:
conformance depends on what the caller writes (embedded fonts, no transparency
in PDF/A-1, colour spaces, ...). Validate the output with
[veraPDF](https://verapdf.org).

What the writer does check is tested with random documents (`tests/properties.rs`, with
[proptest](https://docs.rs/proptest)): what a profile forbids is refused and nothing else, what
is written loads again with the structure that the profile enables, and the structure tree
agrees with the marked content of the pages. `tests/verapdf.rs` writes random documents for every
level of PDF/A (`1a` to `3u` and `4`, `4e`, `4f`), for PDF/UA-1 and -2, for the levels of WTPDF 1.0
for PDF/A-4f with PDF/UA-2 or WTPDF and for PDF/A-3b with PDF/UA-1, and validates them with veraPDF; it is skipped unless `VERAPDF_LIB` is
the directory with the jars, which `tools/fetch_verapdf.sh DIR` downloads to `DIR/lib`. The documents have
paths, images, transparency (where allowed), links, text in a font that the tests make
(`tests/common/font.rs`: a TrueType font with boxes for glyphs, embedded as a CIDFont with a `ToUnicode` map), outlines, page labels, viewer
preferences, XMP metadata, and a structure tree for the levels A and the documents that claim PDF/UA. veraPDF
checks what a program can check: it does not notice, for example, that an element of the structure tree
does not have the marked content that its parent tree says (the property test does).

## Licence

Apache-2.0. The Adobe Font Metrics and glyph lists in `resources/` are covered
by their own terms, see the files in that directory.
