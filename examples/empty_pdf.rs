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

extern crate lemon_pdf;

use encoding_rs::WINDOWS_1252;

use std::fs::File;
use std::io::BufWriter;

use std::error::Error;
use lemon_pdf::font::builtin::BuiltInFont;
use lemon_pdf::font::{
    encoding::{EncodingEntry, PredefinedEncoding},
    Font,
};
use lemon_pdf::object::TextString;
use lemon_pdf::pagetree::Page;
use lemon_pdf::conformance::{OutputProfile, V17};
use lemon_pdf::Pt;

fn main() -> Result<(), Box<dyn Error>> {
    let mut file = BufWriter::new(File::create("testpdf.pdf")?);

    let mut context = OutputProfile::<V17>::new().enable_compression().enable_object_streams().build(&mut file);

    let mut page = Page::new();
    page.add_content(&mut context, |page_context| {
        let mut font = BuiltInFont::TimesItalic.font(page_context.pdf_context)?;
        font.encoding = Some(EncodingEntry::Predefined(
            PredefinedEncoding::WinAnsiEncoding,
        ));
        let font_ref = page_context.pdf_context.write_object(Font::Simple(font))?;
        let font_key = page_context.resources.add_font(font_ref);

        page_context.content.begin_text()?;
        page_context.content.set_font(&font_key, Pt(48.0))?;
        page_context.content.move_text_position(Pt(20.0), Pt(20.0))?;
        page_context.content.show_simple_glyphs(&WINDOWS_1252.encode("Hello World!").0)?;
        page_context.content.end_text()?;
        Ok(())
    })?;

    context.add_page(page)?;

    context
        .document_info
        .insert("Title".to_owned(), TextString("My Document".to_owned()));

    context.finish()?;
    Ok(())
}
