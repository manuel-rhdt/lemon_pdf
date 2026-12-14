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

//! A PDF 2.0 document with a native MathML namespace subtree: the formula `x + 1` is a
//! `Formula` in the PDF 2.0 standard structure namespace that contains the MathML `math`,
//! `mrow`, `mi`, `mo` and `mn` elements, each in the MathML namespace, with a namespaced
//! attribute (`lspace` of the `mo`). The MathML source is also associated with the `Formula`
//! element. Writes `native_mathml.pdf`.

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;

use lemon_pdf::conformance::{OutputProfile, V20};
use lemon_pdf::file_spec::{AfRelationship, AssociatedFileOptions};
use lemon_pdf::object::{Name, TextString};
use lemon_pdf::pagetree::Page;
use lemon_pdf::structure_tree::{
    AttributeObject, AttributeValue, Namespace, NumberTree, ParentTreeEntry, StructElem, StructKid,
    StructParent, StructTreeRoot, StructType,
};
use lemon_pdf::Pt;

fn main() -> Result<(), Box<dyn Error>> {
    let mut file = BufWriter::new(File::create("native_mathml.pdf")?);
    let mut context = OutputProfile::<V20>::recommended().build(&mut file);

    let pdf20 = context.write_namespace(Namespace::pdf20())?;
    let mathml = context.write_namespace(Namespace::mathml())?;

    let mathml_source = "<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mrow><mi>x</mi><mo lspace=\"2pt\">+</mo><mn>1</mn></mrow></math>";
    let source_file = context.write_associated_file(
        mathml_source.as_bytes(),
        AssociatedFileOptions::new("formula-001.mml", "application/mathml+xml", AfRelationship::Supplement)
            .with_mod_date(lemon_pdf::object::ByteString(b"D:20240305143007Z".to_vec())),
    )?;

    let root_ref = context.create_reference::<StructTreeRoot>();
    let document_ref = context.create_reference::<StructElem>();
    let formula_ref = context.create_reference::<StructElem>();
    let math_ref = context.create_reference::<StructElem>();
    let mrow_ref = context.create_reference::<StructElem>();
    let mi_ref = context.create_reference::<StructElem>();
    let mo_ref = context.create_reference::<StructElem>();
    let mn_ref = context.create_reference::<StructElem>();

    // the page: three pieces of marked content, one for each token of the formula
    let page_ref = context.create_reference::<lemon_pdf::Page>();
    let mut page = Page::new();
    page.struct_parents = Some(0);
    page.add_content(&mut context, |page| {
        for mcid in 0..3 {
            page.content.begin_structure_content(&Name::from("Span"), mcid)?;
            page.content.set_fill_color(lemon_pdf::content::ColorOperand::Gray(0.15))?;
            page.content.rect(Pt(72.0 + 30.0 * mcid as f64), Pt(600.0), Pt(20.0), Pt(20.0))?;
            page.content.fill_path()?;
            page.content.end_marked_content()?;
        }
        Ok(())
    })?;
    context.add_reserved_page(page_ref, page)?;

    let mut formula = StructElem::new(StructType::Formula, StructParent::Elem(document_ref));
    formula = formula.in_namespace(pdf20);
    formula.alt = Some(TextString("x + 1".to_owned()));
    formula.k.push(StructKid::Elem(math_ref));
    formula.af.push(source_file);
    context.write_reserved_object(formula_ref, formula)?;

    let mut math = StructElem::new(StructType::Other(Name::from("math")), StructParent::Elem(formula_ref));
    math = math.in_namespace(mathml);
    math.k.push(StructKid::Elem(mrow_ref));
    context.write_reserved_object(math_ref, math)?;

    let mut mrow = StructElem::new(StructType::Other(Name::from("mrow")), StructParent::Elem(math_ref));
    mrow = mrow.in_namespace(mathml);
    mrow.k.extend([StructKid::Elem(mi_ref), StructKid::Elem(mo_ref), StructKid::Elem(mn_ref)]);
    context.write_reserved_object(mrow_ref, mrow)?;

    let mut mi = StructElem::new(StructType::Other(Name::from("mi")), StructParent::Elem(mrow_ref));
    mi = mi.in_namespace(mathml);
    mi.pg = Some(page_ref);
    mi.k.push(StructKid::Mcid(0));
    context.write_reserved_object(mi_ref, mi)?;

    let mut mo = StructElem::new(StructType::Other(Name::from("mo")), StructParent::Elem(mrow_ref));
    mo = mo.in_namespace(mathml);
    mo.pg = Some(page_ref);
    mo.k.push(StructKid::Mcid(1));
    let mut attributes = AttributeObject::namespaced(mathml);
    attributes
        .attributes
        .insert("lspace".to_owned(), AttributeValue::Text(TextString("2pt".to_owned())));
    mo.a.push(attributes);
    context.write_reserved_object(mo_ref, mo)?;

    let mut mn = StructElem::new(StructType::Other(Name::from("mn")), StructParent::Elem(mrow_ref));
    mn = mn.in_namespace(mathml);
    mn.pg = Some(page_ref);
    mn.k.push(StructKid::Mcid(2));
    context.write_reserved_object(mn_ref, mn)?;

    let mut document = StructElem::new(StructType::Document, StructParent::Root(root_ref));
    document.k.push(StructKid::Elem(formula_ref));
    context.write_reserved_object(document_ref, document)?;

    let mut parent_tree = NumberTree::default();
    parent_tree.nums.insert(
        0,
        ParentTreeEntry::Page(vec![Some(mi_ref), Some(mo_ref), Some(mn_ref)]),
    );
    let mut root = StructTreeRoot::new(vec![document_ref], parent_tree, 1);
    root.namespaces = vec![pdf20, mathml];
    context.write_reserved_object(root_ref, root)?;
    context.set_struct_tree_root(root_ref);
    context.set_marked(true);

    context.finish()?;
    Ok(())
}
