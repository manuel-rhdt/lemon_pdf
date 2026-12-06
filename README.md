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
use lemon_pdf::{DocumentContext, Version};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut buffer = Vec::new();
    let mut context = DocumentContext::with_writer(&mut buffer, Version::Pdf1_7)?;
    let mut page = Page::new();
    page.add_content(&mut context, |_page| Ok(()))?;
    context.add_page(page)?;
    context.finish()?;
    assert!(buffer.starts_with(b"%PDF-1.7"));
    Ok(())
}
```

See `examples/` for text, graphics, shadings and soft masks.

## Output choices

How a file is written, without changing what it says, is set with `WriteOptions`
(`DocumentContext::with_options`, which also takes the PDF/A level) or, when the profile is known at compile time,
with `OutputProfile<Version, Standard, Encoding>`: object streams, compression of
streams, and ASCII-only output (every stream in base 85, no binary marker,
no object or cross-reference streams). An option that the version or the
standard does not allow is an error when the document is created, and the options
cannot change afterwards (except the compression); with `OutputProfile` it does
not compile.

## Fonts

The standard 14 fonts need no embedding. For anything else the crate provides the
PDF structures (`FontDescriptor`, `CIDFont`, `CompositeFont`, `Widths`,
`ToUnicodeCMap`, `FontFile2`/`FontFile3` streams, `CIDSet`), while parsing,
subsetting and measuring the font is left to the caller.

## PDF/A

`lemon_pdf` provides building blocks for PDF/A (XMP metadata, output intents
with an embedded sRGB profile, `CIDSet`, annotation flags, switching off object
streams for PDF/A-1) but does **not** check that a document conforms:
conformance depends on what the caller writes (embedded fonts, no transparency
in PDF/A-1, colour spaces, ...). Validate the output with
[veraPDF](https://verapdf.org).

## Licence

Apache-2.0. The Adobe Font Metrics and glyph lists in `resources/` are covered
by their own terms, see the files in that directory.
