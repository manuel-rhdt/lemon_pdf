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
tagged-PDF structure trees, XMP metadata and output intents.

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

See `examples/` for text, graphics, shadings and soft masks.

## Output profiles

How a file is written is chosen with an `OutputProfile<Version, Standard, Encoding>`, whose
types are the version of PDF (`V14`..`V17`), the level of PDF/A (`standard::Pdfa2b`, ...) and
the encoding (`Binary` or `AsciiOnly`, which has no PDF/A level: every stream in base 85, no binary marker, no object or
cross-reference streams). A new profile has no optional feature on, and `recommended()` has the
ones that its types allow (compressed streams, object streams). Features are switched on
with methods (`enable_compression`, `enable_compression_with(FlateLevel)`,
`enable_xref_streams`, `enable_object_streams`) that only exist for the profiles that support
them: cross-reference streams and object streams (which bring the former with them) need PDF
1.5, not PDF/A-1 and a binary file, so for the others the call does not compile. The profile's `config()` has no type parameters
(`WriterConfig`), says which features are on, and is the only way to make the configuration
that `DocumentContext::new` takes. A program that learns the level when it runs matches on it
and makes the profile of each case.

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
level of PDF/A (`1a` to `3u`) and for PDF/UA-1, and validates them with veraPDF; it is skipped unless `VERAPDF_LIB` is
the directory with the jars, which `tools/fetch_verapdf.sh DIR` downloads to `DIR/lib`. The documents have
paths, images, transparency (where allowed), links, text in a font that the tests make
(`tests/common/font.rs`: a TrueType font with boxes for glyphs, embedded as a CIDFont with a `ToUnicode` map), outlines, page labels, viewer
preferences, XMP metadata, and a structure tree for the levels A and the documents that claim PDF/UA. veraPDF
checks what a program can check: it does not notice, for example, that an element of the structure tree
does not have the marked content that its parent tree says (the property test does).

## Licence

Apache-2.0. The Adobe Font Metrics and glyph lists in `resources/` are covered
by their own terms, see the files in that directory.
