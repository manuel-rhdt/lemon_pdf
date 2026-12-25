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

use std::collections::BTreeMap;
use std::f64::consts::SQRT_2;
use std::io::Result;

use crate as lemon_pdf;
use lemon_pdf_derive::PdfFormat;

use crate::color_space::ColorSpaceResource;
use crate::annotation::Annotation;
use crate::array::Array;
use crate::content::{ContentStream, PageContext};
use crate::document::DocumentContext;
use crate::font::Font;
use crate::form::TransparencyGroup;
use crate::graphics_state::ExtGState;
use crate::pattern::Pattern;
use crate::shading::Shading;
use crate::image::XObject;
use crate::object::{IndirectReference, Name, Object, Value};
use crate::Pt;

/// A node of the page tree with other page tree nodes or pages as its kids.
#[derive(Debug, Clone, Default, PartialEq, PdfFormat)]
pub struct Pages {
    /// The number of pages (leaf nodes) below this node.
    pub count: i64,
    pub parent: Option<IndirectReference<Pages>>,
    pub kids: Vec<IndirectReference<PageTreeNode>>,
}

/// A kid of a page tree node.
#[derive(Debug, Clone, PartialEq, PdfFormat)]
#[indirect_variants]
pub enum PageTreeNode {
    Tree(Pages),
    Page(Page),
}

impl Pages {
    pub fn new() -> Self {
        Default::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, PdfFormat)]
#[omit_type(true)]
pub struct ResourceDictionary {
    #[skip_if("BTreeMap::is_empty")]
    pub font: BTreeMap<Name, IndirectReference<Font>>,
    #[rename("XObject")]
    #[skip_if("BTreeMap::is_empty")]
    pub x_object: BTreeMap<Name, IndirectReference<XObject>>,
    #[rename("ExtGState")]
    #[skip_if("BTreeMap::is_empty")]
    pub ext_g_state: BTreeMap<Name, ExtGState>,
    #[skip_if("BTreeMap::is_empty")]
    pub shading: BTreeMap<Name, Shading>,
    #[skip_if("BTreeMap::is_empty")]
    pub pattern: BTreeMap<Name, Pattern>,
    /// The named colour spaces, for the `cs` and `CS` operators.
    #[skip_if("BTreeMap::is_empty")]
    pub color_space: BTreeMap<Name, ColorSpaceResource>,
}

/// A convenience struct to create PDF pages.
#[derive(Clone, Debug, PartialEq, PdfFormat)]
pub struct Page {
    pub resources: Option<ResourceDictionary>,
    /// The sheet that the page is on, `[xmin, ymin, xmax, ymax]`.
    pub media_box: [Pt; 4],
    /// The part of the sheet that is printed to when the page is trimmed afterwards (ISO 32000-1, 14.11.2): the
    /// trim box with the bleed around it. The default is the media box.
    pub bleed_box: Option<[Pt; 4]>,
    /// The finished page, after the sheet was cut. PDF/X needs it; the default is the media box.
    pub trim_box: Option<[Pt; 4]>,
    /// The annotations of the page. Only emitted if the vector is not empty.
    #[rename("Annots")]
    #[skip_if("Vec::is_empty")]
    pub annotations: Vec<Object<Annotation>>,
    pub parent: Option<IndirectReference<Pages>>,
    pub contents: Vec<IndirectReference<ContentStream>>,
    /// The transparency group that the page is as a whole (ISO 32000-1, 11.4.7), for the colour
    /// space that its content is composited in. Without one a reader takes the space of the output
    /// intent or of the device.
    pub group: Option<TransparencyGroup>,
    /// The key of the page in the parent tree of the structure tree (tagged PDF).
    pub struct_parents: Option<i64>,
    /// The tab order of the annotations; `S` follows the structure tree.
    pub tabs: Option<Name>,
}
impl Page {
    pub fn new() -> Self {
        Page {
            resources: None,
            media_box: MediaBox::paper_din_a(4).as_array(),
            bleed_box: None,
            trim_box: None,
            parent: None,
            annotations: Vec::new(),
            contents: Vec::new(),
            group: None,
            struct_parents: None,
            tabs: None,
        }
    }

    pub fn set_media_box(&mut self, media_box: MediaBox) {
        self.media_box = media_box.as_array()
    }

    /// Writes an annotation as an indirect object and adds it to the page.
    pub fn add_annotation(
        &mut self,
        context: &mut DocumentContext,
        annotation: Annotation,
    ) -> Result<IndirectReference<Annotation>> {
        context.require(crate::conformance::Feature::Annotations)?;
        let annotation = context.write_object(annotation)?;
        self.annotations.push(annotation.into());
        Ok(annotation)
    }

    /// Draws the content of the page: `content_f` writes its operators and adds its resources.
    pub fn add_content<'context>(
        &mut self,
        context: &mut DocumentContext<'context>,
        content_f: impl FnOnce(&mut PageContext<'_, 'context>) -> Result<()>,
    ) -> Result<()> {
        let mut page_context = PageContext::new(context);
        content_f(&mut page_context)?;
        page_context.finish(self)
    }

    // pub fn set_resources(&mut self, resources: impl Into<Object<Value>>) {
    //     self.resources = Some(resources.into())
    // }

    pub(crate) fn set_parent(&mut self, parent: IndirectReference<Pages>) {
        self.parent = Some(parent)
    }
}

#[derive(Debug, Copy, Clone, PartialEq)]
pub struct MediaBox {
    pub xmin: Pt,
    pub ymin: Pt,
    pub xmax: Pt,
    pub ymax: Pt,
}

impl MediaBox {
    pub fn new(xmin: Pt, ymin: Pt, xmax: Pt, ymax: Pt) -> Self {
        MediaBox {
            xmin,
            ymin,
            xmax,
            ymax,
        }
    }

    pub fn paper_din_a(num: i32) -> Self {
        const A_AREA: f64 = 1.0;
        const M_TO_PT: f64 = 2834.65;

        let height = M_TO_PT * (A_AREA * SQRT_2).sqrt() / SQRT_2.powi(num);
        MediaBox::new(Pt(0.0), Pt(0.0), Pt(height / SQRT_2), Pt(height))
    }

    pub fn as_array(self) -> [Pt; 4] {
        [self.xmin, self.ymin, self.xmax, self.ymax]
    }
}

impl Default for Page {
    fn default() -> Self {
        Page::new()
    }
}

impl From<MediaBox> for Object<Value> {
    fn from(mediabox: MediaBox) -> Object<Value> {
        let mut array = Array::new();
        array.push(Object::Direct(mediabox.xmin.0.into()));
        array.push(Object::Direct(mediabox.ymin.0.into()));
        array.push(Object::Direct(mediabox.xmax.0.into()));
        array.push(Object::Direct(mediabox.ymax.0.into()));
        Object::Direct(array.into())
    }
}
