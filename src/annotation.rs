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

use std::io::Result;

use crate as lemon_pdf;
use lemon_pdf_derive::PdfFormat;

use crate::conformance::Feature;
use crate::object::{ByteString, DictionaryFormatter, Formatter, IndirectReference, Name, PdfFormat, TextString};
use crate::structure_tree::StructElem;
use crate::{Page, Pt};

/// An action that associates a resource (such as a URL) with an annotation.
#[derive(Debug, Clone, PartialEq, PdfFormat)]
#[rename("Action")]
#[constant(S = "URI")]
pub struct UriAction {
    /// The URI to open when the annotation is activated (an ASCII string).
    #[rename("URI")]
    pub uri: ByteString,
}

/// An action that jumps to a destination within the document.
#[derive(Debug, Clone, PartialEq)]
pub struct GoToAction {
    /// The destination: its page is the `/D` entry of the action, and its structure element, if
    /// it has one, the `/SD` entry (PDF 2.0).
    pub destination: Destination,
}

impl PdfFormat for GoToAction {
    fn write(&self, f: &mut Formatter) -> Result<()> {
        let dictionary = f
            .format_dictionary()
            .key_value("Type", &Name::from("Action"))
            .key_value("S", &Name::from("GoTo"));
        self.destination.write_entries(dictionary).finish()
    }
}

/// A destination inside the document with a layouted point to jump to.
///
/// A destination always has a page. In a tagged PDF 2.0 file it can refer to a structure element
/// as well ([`with_element`](Self::with_element)), which makes it a *structure destination* (ISO
/// 32000-2, 12.3.2.3): it leads to the content and not only to a place on the page. PDF/UA-2 and
/// WTPDF 1.0 want every destination within the document to be one (8.8). The page is written next
/// to it, for the software that does not know structure destinations.
///
/// The same type is used for actions, named destinations and outline items; the writer puts the
/// two parts where each of them has its place.
#[derive(Debug, Clone, PartialEq)]
pub struct Destination {
    /// The page. Use `DocumentContext::create_reference` and `add_reserved_page` to refer to a
    /// page that is not written yet.
    pub page: IndirectReference<Page>,
    /// The coordinates on the page.
    pub point: (Pt, Pt),
    /// The structure element that the destination leads to (PDF 2.0).
    pub structure: Option<StructureDestination>,
}

/// The structure element of a [`Destination`] (ISO 32000-2, 12.3.2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct StructureDestination {
    /// The structure element. Use `DocumentContext::create_reference` and
    /// `write_reserved_object` to refer to an element that is not written yet.
    pub element: IndirectReference<StructElem>,
    /// The coordinates on the page where the content of the element begins, which is not always
    /// the page of the [`Destination`]. `None` leaves the position to the viewer.
    pub point: Option<(Pt, Pt)>,
}

impl Destination {
    /// A destination that is a point on a page.
    pub fn new(page: IndirectReference<Page>, point: (Pt, Pt)) -> Self {
        Destination { page, point, structure: None }
    }

    /// Makes it a structure destination: it leads to `element`, whose content begins on the page of
    /// the destination (else, set [`structure`](Self::structure) without a point).
    pub fn with_element(mut self, element: IndirectReference<StructElem>) -> Self {
        self.structure = Some(StructureDestination { element, point: Some(self.point) });
        self
    }

    /// Writes the entries `/D` and, for a structure destination, `/SD`, which an action and the
    /// dictionary of a named destination have in common.
    fn write_entries<'a, 'b>(&self, dictionary: DictionaryFormatter<'a, 'b>) -> DictionaryFormatter<'a, 'b> {
        let dictionary = dictionary.key_value("D", &ExplicitDestination { target: self.page, point: Some(self.point) });
        match &self.structure {
            Some(StructureDestination { element, point }) => dictionary
                .has(Feature::StructureDestinations)
                .key_value("SD", &ExplicitDestination { target: *element, point: *point }),
            None => dictionary,
        }
    }
}

// The value of a named destination: the array, or a dictionary for a structure destination (ISO
// 32000-2, 12.3.2.4).
impl PdfFormat for Destination {
    fn write(&self, f: &mut Formatter) -> Result<()> {
        if self.structure.is_some() {
            self.write_entries(f.format_dictionary()).finish()
        } else {
            ExplicitDestination { target: self.page, point: Some(self.point) }.write(f)
        }
    }
}

/// The array `[target /XYZ left top null]`, whose target is a page or a structure element.
#[derive(Debug)]
struct ExplicitDestination<T> {
    target: IndirectReference<T>,
    point: Option<(Pt, Pt)>,
}

// A destination is an array of mixed types, which cannot be derived.
impl<T: std::fmt::Debug> PdfFormat for ExplicitDestination<T>
where
    IndirectReference<T>: PdfFormat,
{
    fn write(&self, f: &mut Formatter) -> Result<()> {
        // `null` keeps the current position or zoom
        let (left, top) = (self.point.map(|point| point.0), self.point.map(|point| point.1));
        let zoom: Option<f64> = None;
        f.format_array()
            .value(&self.target)
            .value(&Name::from("XYZ"))
            .value(&left)
            .value(&top)
            .value(&zoom)
            .finish()
    }
}

/// The action of a link annotation.
#[derive(Debug, Clone, PartialEq, PdfFormat)]
pub enum LinkAction {
    /// Opens a URI.
    Uri(UriAction),
    /// Jumps to a destination within the document.
    GoTo(GoToAction),
}

/// A hyperlink annotation on a page.
#[derive(Debug, Clone, PartialEq, PdfFormat)]
#[rename("Annot")]
#[constant(Subtype = "Link")]
pub struct LinkAnnotation {
    /// The rectangle of the link, in default user space coordinates of the page.
    pub rect: [Pt; 4],
    /// The border of the link: horizontal and vertical corner radius and the width.
    pub border: [i64; 3],
    /// What happens when the link is activated.
    #[rename("A")]
    pub action: LinkAction,
    /// A description of the link for assistive technology.
    pub contents: Option<TextString>,
    /// The key of the annotation in the parent tree of the structure tree (tagged PDF).
    pub struct_parent: Option<i64>,
    /// The flags of the annotation (`/F`, ISO 32000-1, 12.5.3). PDF/A wants the key, with the
    /// print flag set and the hidden, invisible and no-view flags clear: [`ANNOTATION_PRINT`].
    #[rename("F")]
    pub flags: i64,
}

/// The flag of an annotation that it is printed (bit 3 of `/F`).
pub const ANNOTATION_PRINT: i64 = 1 << 2;

impl LinkAnnotation {
    /// A link without a border.
    pub fn new(rect: [Pt; 4], action: LinkAction) -> Self {
        LinkAnnotation {
            rect,
            border: [0, 0, 0],
            action,
            contents: None,
            struct_parent: None,
            flags: ANNOTATION_PRINT,
        }
    }
}

/// An annotation attached to a page.
#[derive(Debug, Clone, PartialEq, PdfFormat)]
#[indirect_variants]
pub enum Annotation {
    Link(LinkAnnotation),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(object: &dyn PdfFormat) -> String {
        let mut buffer = Vec::new();
        object.write(&mut Formatter::new(&mut buffer)).unwrap();
        String::from_utf8(buffer).unwrap()
    }

    #[test]
    fn a_destination_is_an_array_and_a_structure_destination_a_dictionary() {
        let page = Destination::new(IndirectReference::new(3, 0), (Pt(10.0), Pt(700.0)));
        assert_eq!(written(&page), "[ 3 0 R /XYZ 10 700 null ]");
        let element = page.clone().with_element(IndirectReference::new(8, 0));
        assert_eq!(written(&element), "<< /D [ 3 0 R /XYZ 10 700 null ]\n/SD [ 8 0 R /XYZ 10 700 null ]\n>>");
        let elsewhere = Destination {
            structure: Some(StructureDestination { element: IndirectReference::new(8, 0), point: None }),
            ..page
        };
        assert!(written(&elsewhere).contains("/SD [ 8 0 R /XYZ null null null ]"));
    }

    #[test]
    fn an_action_has_the_page_and_the_element() {
        let destination = Destination::new(IndirectReference::new(3, 0), (Pt(0.0), Pt(1.0)));
        assert_eq!(
            written(&GoToAction { destination: destination.clone() }),
            "<< /Type /Action\n/S /GoTo\n/D [ 3 0 R /XYZ 0 1 null ]\n>>"
        );
        assert_eq!(
            written(&GoToAction { destination: destination.with_element(IndirectReference::new(8, 0)) }),
            "<< /Type /Action\n/S /GoTo\n/D [ 3 0 R /XYZ 0 1 null ]\n/SD [ 8 0 R /XYZ 0 1 null ]\n>>"
        );
    }
}
