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

//! A tagged PDF 2.0 document whose chart is associated with its data (a CSV file) and whose
//! document is associated with its source (a small text file). The CSV is also registered as
//! an attachment of the document, the source file is not. Writes `associated_files.pdf`.

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;

use lemon_pdf::annotation::Destination;
use lemon_pdf::conformance::{OutputProfile, V20};
use lemon_pdf::file_spec::{AfRelationship, AssociatedFileOptions};
use lemon_pdf::object::{ByteString, Name, TextString};
use lemon_pdf::pagetree::Page;
use lemon_pdf::structure_tree::{NumberTree, ParentTreeEntry, StructElem, StructKid, StructParent, StructTreeRoot, StructType};
use lemon_pdf::Pt;

fn main() -> Result<(), Box<dyn Error>> {
    let mut file = BufWriter::new(File::create("associated_files.pdf")?);
    let mut context = OutputProfile::<V20>::recommended().build(&mut file);

    let csv = "x,y\n0,1\n1,3\n2,2\n";
    let source = "Plotting script that made the chart of the page.\n";

    // The data of the chart: associated with the chart's structure element, and a document
    // attachment that viewers list (it is registered under its name).
    let data = context.write_associated_file(
        csv.as_bytes(),
        AssociatedFileOptions::new("measurements.csv", "text/csv", AfRelationship::Data)
            .with_description("The measurements of the chart")
            .with_mod_date(ByteString(b"D:20240305143007Z".to_vec())),
    )?;
    context.register_embedded_file(ByteString(b"measurements.csv".to_vec()), data.file_spec())?;

    // The source of the document: associated with the document as a whole, but not registered,
    // so that it is not listed as an attachment.
    let source_file = context.write_associated_file(
        source.as_bytes(),
        AssociatedFileOptions::new("plot.py", "text/x-python", AfRelationship::Source),
    )?;
    context.add_associated_file(source_file)?;

    let page_ref = context.create_reference::<lemon_pdf::Page>();
    let root_ref = context.create_reference::<StructTreeRoot>();
    let document_ref = context.create_reference::<StructElem>();
    let figure_ref = context.create_reference::<StructElem>();

    let mut page = Page::new();
    page.struct_parents = Some(0);
    page.add_content(&mut context, |page| {
        page.content.begin_structure_content(&Name::from("Figure"), 0)?;
        page.content.set_fill_color(lemon_pdf::content::ColorOperand::Gray(0.2))?;
        page.content.rect(Pt(72.0), Pt(500.0), Pt(200.0), Pt(100.0))?;
        page.content.fill_path()?;
        page.content.end_marked_content()?;
        Ok(())
    })?;
    context.add_reserved_page(page_ref, page)?;

    let mut figure = StructElem::new(StructType::Figure, StructParent::Elem(document_ref));
    figure.pg = Some(page_ref);
    figure.k.push(StructKid::Mcid(0));
    figure.alt = Some(TextString("A chart of y against x".to_owned()));
    figure.af.push(data);
    context.write_reserved_object(figure_ref, figure)?;

    let mut document = StructElem::new(StructType::Document, StructParent::Root(root_ref));
    document.k.push(StructKid::Elem(figure_ref));
    context.write_reserved_object(document_ref, document)?;

    let mut parent_tree = NumberTree::default();
    parent_tree.nums.insert(0, ParentTreeEntry::Page(vec![Some(figure_ref)]));
    let root = StructTreeRoot::new(vec![document_ref], parent_tree, 1);
    context.write_reserved_object(root_ref, root)?;
    context.set_struct_tree_root(root_ref);
    context.set_marked(true);

    context.set_named_destinations(vec![(
        b"chart".to_vec(),
        Destination::new(page_ref, (Pt(72.0), Pt(600.0))).with_element(figure_ref),
    )]);

    context.finish()?;
    Ok(())
}
