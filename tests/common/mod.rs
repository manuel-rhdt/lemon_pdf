//! What the property tests and the veraPDF tests share: the documents (`recipe`), the typed
//! profiles that they are written with (`setup`), and the validator (`verapdf`).
#![allow(dead_code)]

pub mod font;
pub mod recipe;
pub mod setup;
pub mod verapdf;

use lemon_pdf::conformance::Feature;
use lemon_pdf::DocumentContext;
use proptest::prelude::*;

use recipe::{Disallowed, Recipe};
use setup::{Setup, Std, Version};

/// The document that `recipe` makes with the profile of `setup`, or the error of the writer. With
/// `Disallowed::Try`, the features that the document needed although the profile does not allow them
/// are in `refused`.
pub fn render(setup: &Setup, recipe: &Recipe, disallowed: Disallowed, refused: &mut Vec<Feature>) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut context = DocumentContext::new(&mut bytes, setup::config(setup));
    recipe::apply(&mut context, recipe, setup.standard.needs_tags() || recipe.tagged, disallowed, refused)?;
    context.finish()?;
    Ok(bytes)
}

pub fn setup_strategy(standards: &'static [Std]) -> impl Strategy<Value = Setup> {
    (
        prop::sample::select(vec![Version::V14, Version::V15, Version::V16, Version::V17, Version::V20]),
        prop::sample::select(standards.to_vec()),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(version, standard, ascii_only, compress, xref_streams, object_streams)| Setup { version, standard, ascii_only, compress, xref_streams, object_streams })
        .prop_filter("a combination that no profile has", setup::valid)
}
