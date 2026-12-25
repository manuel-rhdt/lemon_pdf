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

//! Graphics state parameters that can only be set through a graphics state parameter
//! dictionary (ISO 32000-1, 8.4.5), most importantly transparency (ISO 32000-1, 11).

use std::io::Result;

use crate as lemon_pdf;
use crate::form::FormReference;
use crate::object::{Formatter, Name, PdfFormat};
use lemon_pdf_derive::PdfFormat;

/// A graphics state parameter dictionary (`/ExtGState`).
///
/// Only the entries that are `Some` are written; applying the dictionary with the `gs`
/// operator (see `PageContext::set_ext_gstate`) leaves all other parameters unchanged.
#[derive(Debug, Clone, Default, PartialEq, PdfFormat)]
#[rename("ExtGState")]
pub struct ExtGState {
    /// The constant opacity for stroking operations, from 0 (transparent) to 1 (opaque).
    #[rename("CA")]
    pub stroke_alpha: Option<f64>,
    /// The constant opacity for all other painting operations (fills, text, images), from 0
    /// (transparent) to 1 (opaque).
    #[rename("ca")]
    pub fill_alpha: Option<f64>,
    /// The blend mode used to composite painted objects with the backdrop.
    #[rename("BM")]
    pub blend_mode: Option<BlendMode>,
    /// The soft mask that the painted objects are masked with.
    #[rename("SMask")]
    pub soft_mask: Option<SoftMask>,
    /// Whether strokes overprint: they leave the inks alone that they do not paint, instead of
    /// taking them away (ISO 32000-1, 8.6.7).
    #[rename("OP")]
    pub stroke_overprint: Option<bool>,
    /// Whether fills and text overprint. If this is `None`, `stroke_overprint` is for them too.
    #[rename("op")]
    pub fill_overprint: Option<bool>,
    /// Which inks a colour of `DeviceCMYK` paints when it overprints.
    #[rename("OPM")]
    pub overprint_mode: Option<OverprintMode>,
}

/// Which inks a colour of `DeviceCMYK` paints when it overprints (ISO 32000-1, 8.6.7).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum OverprintMode {
    /// All four: an amount of 0 takes the ink away that is there (`/OPM 0`).
    AllInks,
    /// The ones with an amount that is not 0 (`/OPM 1`): black text leaves the other three inks of a
    /// tinted background below it.
    NonzeroInks,
}

impl PdfFormat for OverprintMode {
    fn write(&self, output: &mut Formatter) -> Result<()> {
        match self {
            OverprintMode::AllInks => 0i64,
            OverprintMode::NonzeroInks => 1,
        }
        .write(output)
    }
}

impl ExtGState {
    /// The features that writing this state to a document uses (see `DocumentContext::require`):
    /// an opacity of 1, the blend mode `Normal` and no soft mask (`SoftMask::None`) are not
    /// transparency.
    pub fn features(&self) -> Vec<crate::conformance::Feature> {
        use crate::conformance::Feature;
        let translucent = |alpha: &Option<f64>| alpha.is_some_and(|alpha| alpha != 1.0);
        let transparent = translucent(&self.stroke_alpha)
            || translucent(&self.fill_alpha)
            || self.blend_mode.is_some_and(|mode| mode != BlendMode::Normal)
            || matches!(self.soft_mask, Some(SoftMask::Mask(_)));
        if transparent { vec![Feature::Transparency] } else { vec![] }
    }

    pub fn new() -> Self {
        Default::default()
    }

    /// Sets the opacity of fills, text and images. The value is clamped to `0..=1`.
    pub fn with_fill_alpha(mut self, alpha: f64) -> Self {
        self.fill_alpha = Some(clamp_alpha(alpha));
        self
    }

    /// Sets the opacity of strokes. The value is clamped to `0..=1`.
    pub fn with_stroke_alpha(mut self, alpha: f64) -> Self {
        self.stroke_alpha = Some(clamp_alpha(alpha));
        self
    }

    pub fn with_blend_mode(mut self, blend_mode: BlendMode) -> Self {
        self.blend_mode = Some(blend_mode);
        self
    }

    /// Sets whether strokes and fills (with text and everything else) overprint. A colour of
    /// `DeviceCMYK` overprints with the inks that it has (`OverprintMode::NonzeroInks`).
    pub fn with_overprint(mut self, stroke: bool, fill: bool) -> Self {
        self.stroke_overprint = Some(stroke);
        self.fill_overprint = Some(fill);
        self.overprint_mode = Some(OverprintMode::NonzeroInks);
        self
    }

    /// Sets the soft mask, or removes it with `SoftMask::None`.
    pub fn with_soft_mask(mut self, soft_mask: SoftMask) -> Self {
        self.soft_mask = Some(soft_mask);
        self
    }
}

/// How the group of a soft mask makes the mask values (ISO 32000-1, 11.6.5.2).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PdfFormat)]
pub enum MaskKind {
    /// The mask value is the opacity of the group.
    Alpha,
    /// The mask value is the luminosity of the group painted on a black backdrop.
    Luminosity,
}

/// The dictionary of a soft mask.
#[derive(Debug, Clone, PartialEq, PdfFormat)]
#[rename("Mask")]
pub struct SoftMaskDictionary {
    #[rename("S")]
    pub kind: MaskKind,
    /// The transparency group (a form XObject with a `Group` entry) that makes the mask.
    #[rename("G")]
    pub group: FormReference,
}

/// A soft mask: a mask value for every point, which scales the opacity of everything that is
/// painted while it is in the graphics state. The mask is made from a form XObject, in the
/// coordinate system that is current when the graphics state is applied.
#[derive(Debug, Clone, PartialEq)]
pub enum SoftMask {
    /// Removes the soft mask.
    None,
    Mask(SoftMaskDictionary),
}

impl SoftMask {
    /// A mask where the opacity is the luminosity of `group` painted on black. Use a group
    /// of the gray color space.
    pub fn luminosity(group: FormReference) -> Self {
        SoftMask::Mask(SoftMaskDictionary {
            kind: MaskKind::Luminosity,
            group,
        })
    }

    /// A mask where the opacity is the opacity of `group`.
    pub fn alpha(group: FormReference) -> Self {
        SoftMask::Mask(SoftMaskDictionary {
            kind: MaskKind::Alpha,
            group,
        })
    }
}

impl PdfFormat for SoftMask {
    fn write(&self, output: &mut Formatter) -> Result<()> {
        match self {
            SoftMask::None => Name::from("None").write(output),
            SoftMask::Mask(dictionary) => dictionary.write(output),
        }
    }
}

pub(crate) fn clamp_alpha(alpha: f64) -> f64 {
    if alpha.is_nan() {
        1.0
    } else {
        alpha.max(0.0).min(1.0)
    }
}

/// How a reader maps the colours of the document to the ones of the device when the device cannot
/// show some of them (`ri` operator, ISO 32000-1, 8.6.5.8). The initial intent is
/// `RelativeColorimetric`; a reader may ignore the setting.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PdfFormat)]
pub enum RenderingIntent {
    /// The colours that the device can show are exact, and the other ones are clipped to its gamut.
    AbsoluteColorimetric,
    /// Like `AbsoluteColorimetric`, relative to the white of the device.
    RelativeColorimetric,
    /// The colours are as saturated as the device can show them.
    Saturation,
    /// The gamut is compressed, so that the relations between all colours stay as they are.
    Perceptual,
}

/// The blend modes of ISO 32000-1, 11.3.5.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PdfFormat)]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

/// The shape at the ends of open stroked subpaths (`J` operator).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum LineCap {
    Butt = 0,
    Round = 1,
    ProjectingSquare = 2,
}

/// The shape at the corners of stroked paths (`j` operator).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum LineJoin {
    Miter = 0,
    Round = 1,
    Bevel = 2,
}

/// The rule that decides which points are inside a path, for filling and clipping.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::{Formatter, PdfFormat};

    fn written(object: &dyn PdfFormat) -> String {
        let mut buffer = Vec::new();
        object
            .write(&mut Formatter::new(&mut buffer))
            .unwrap();
        String::from_utf8(buffer).unwrap()
    }

    #[test]
    fn soft_masks_are_a_dictionary_or_none() {
        use crate::object::IndirectReference;
        let state = ExtGState::new().with_soft_mask(SoftMask::None);
        assert!(written(&state).contains("/SMask /None\n"), "{}", written(&state));
        let group = IndirectReference::new(7, 0);
        let output = written(&ExtGState::new().with_soft_mask(SoftMask::luminosity(group)));
        assert!(output.contains("/SMask << /Type /Mask"), "{}", output);
        assert!(output.contains("/S /Luminosity"), "{}", output);
        assert!(output.contains("/G 7 0 R"), "{}", output);
        let output = written(&ExtGState::new().with_soft_mask(SoftMask::alpha(group)));
        assert!(output.contains("/S /Alpha"), "{}", output);
    }

    #[test]
    fn only_set_entries_are_written() {
        assert_eq!(written(&ExtGState::new()), "<< /Type /ExtGState\n>>");
        let state = ExtGState::new()
            .with_fill_alpha(0.5)
            .with_stroke_alpha(0.25)
            .with_blend_mode(BlendMode::Multiply);
        let output = written(&state);
        assert!(output.contains("/ca 0.5\n"), "{}", output);
        assert!(output.contains("/CA 0.25\n"), "{}", output);
        assert!(output.contains("/BM /Multiply\n"), "{}", output);
    }

    #[test]
    fn alpha_is_clamped() {
        assert_eq!(ExtGState::new().with_fill_alpha(1.5).fill_alpha, Some(1.0));
        assert_eq!(ExtGState::new().with_fill_alpha(-1.0).fill_alpha, Some(0.0));
        assert_eq!(
            ExtGState::new().with_stroke_alpha(f64::NAN).stroke_alpha,
            Some(1.0)
        );
    }
}
