//! The documents that the writer makes for PDF/A are validated with veraPDF (see
//! `common::verapdf` for how to get it; the tests are skipped without).
//!
//! Random documents are drawn from the strategy of `common::recipe` with the profiles of every
//! level of PDF/A, written in one batch for each level (a run of veraPDF starts a
//! JVM), and validated. A document that fails is shrunk (a few steps: every try is a run) and
//! reported with its recipe, the rules that it breaks and the file.

mod common;

use std::path::PathBuf;

use common::recipe::{Disallowed, Recipe};
use common::setup::{Setup, Std};
use common::{render, setup_strategy, verapdf};
use proptest::strategy::{Strategy, ValueTree};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;

/// The documents for each level; `VERAPDF_CASES` sets more (or fewer).
fn cases() -> usize {
    std::env::var("VERAPDF_CASES").ok().and_then(|cases| cases.parse().ok()).unwrap_or(24)
}
const SHRINKS: usize = 40;

fn dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lemon_pdf_verapdf_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fails(lib: &std::path::Path, flavour: &str, setup: &Setup, recipe: &Recipe, name: &str) -> Option<verapdf::Verdict> {
    let bytes = render(setup, recipe, Disallowed::Skip, &mut vec![]).expect("a document with only what the profile allows is written");
    let path = dir().join(format!("{name}.pdf"));
    std::fs::write(&path, bytes).unwrap();
    verapdf::validate(lib, flavour, &[path]).pop().filter(|verdict| !verdict.passed)
}

fn check_flavour(standard: Std) {
    let Some(lib) = verapdf::lib() else {
        eprintln!("skipped: VERAPDF_LIB is not set (see tools/fetch_verapdf.sh)");
        return;
    };
    let flavour = standard.flavour().unwrap();
    let standards: &'static [Std] = Box::leak(Box::new([standard]));
    let strategy = (setup_strategy(standards), common::recipe::recipe());
    let mut runner = TestRunner::default();
    let mut trees = vec![];
    let mut files = vec![];
    for case in 0..cases() {
        let tree = strategy.new_tree(&mut runner).unwrap();
        let (setup, recipe) = tree.current();
        let bytes = render(&setup, &recipe, Disallowed::Skip, &mut vec![]).expect("a document with only what the profile allows is written");
        let path = dir().join(format!("{flavour}_{case}.pdf"));
        std::fs::write(&path, bytes).unwrap();
        files.push(path);
        trees.push(tree);
    }
    let verdicts = verapdf::validate(&lib, flavour, &files);
    let Some((index, verdict)) = verdicts.iter().enumerate().find(|(_, verdict)| !verdict.passed) else {
        return;
    };
    // shrink the first failure
    let mut tree = trees.swap_remove(index);
    let mut last = (tree.current(), verdict.failures.clone());
    for step in 0..SHRINKS {
        let progressed = if fails_now(&lib, flavour, &tree, step).is_some() { tree.simplify() } else { tree.complicate() };
        if !progressed {
            break;
        }
        if let Some(failed) = fails_now(&lib, flavour, &tree, step) {
            last = (tree.current(), failed.failures);
        }
    }
    let ((setup, recipe), failures) = last;
    let kept = dir().join(format!("{flavour}_failed.pdf"));
    std::fs::write(&kept, render(&setup, &recipe, Disallowed::Skip, &mut vec![]).unwrap()).unwrap();
    panic!("a document does not conform to PDF/A-{flavour}\nrules: {failures:?}\nsetup: {setup:?}\nrecipe: {recipe:#?}\nfile: {}", kept.display());
}

fn fails_now(lib: &std::path::Path, flavour: &str, tree: &impl ValueTree<Value = (Setup, Recipe)>, step: usize) -> Option<verapdf::Verdict> {
    let (setup, recipe) = tree.current();
    fails(lib, flavour, &setup, &recipe, &format!("{flavour}_shrink_{step}"))
}

#[test]
fn pdfa_1a_documents_conform() {
    check_flavour(Std::A1a);
}

#[test]
fn pdfa_2a_documents_conform() {
    check_flavour(Std::A2a);
}

#[test]
fn pdfa_3a_documents_conform() {
    check_flavour(Std::A3a);
}

#[test]
fn pdfa_1b_documents_conform() {
    check_flavour(Std::A1b);
}

#[test]
fn pdfa_2b_documents_conform() {
    check_flavour(Std::A2b);
}

#[test]
fn pdfa_2u_documents_conform() {
    check_flavour(Std::A2u);
}

#[test]
fn pdfa_3b_documents_conform() {
    check_flavour(Std::A3b);
}

#[test]
fn pdfa_3u_documents_conform() {
    check_flavour(Std::A3u);
}

/// The documents that claim PDF/UA-1 (with a title, a language, a structure tree) conform to it,
/// whatever the PDF/A level that they are written for.
#[test]
fn pdfua_1_documents_conform() {
    let Some(lib) = verapdf::lib() else {
        eprintln!("skipped: VERAPDF_LIB is not set (see tools/fetch_verapdf.sh)");
        return;
    };
    let standards: &'static [Std] = Box::leak(Box::new(Std::ALL));
    let strategy = (setup_strategy(standards), common::recipe::recipe()).prop_map(|(setup, mut recipe)| {
        recipe.ua = true;
        recipe.tagged = true;
        recipe.display_title = true;
        recipe.meta.title.get_or_insert_with(|| "Title".to_owned());
        recipe.meta.language.get_or_insert_with(|| "en".to_owned());
        (setup, recipe)
    });
    let mut runner = TestRunner::default();
    let mut files = vec![];
    let mut recipes = vec![];
    for case in 0..cases() {
        let (setup, recipe) = strategy.new_tree(&mut runner).unwrap().current();
        let bytes = render(&setup, &recipe, Disallowed::Skip, &mut vec![]).expect("a document with only what the profile allows is written");
        let path = dir().join(format!("ua1_{case}.pdf"));
        std::fs::write(&path, bytes).unwrap();
        files.push(path);
        recipes.push((setup, recipe));
    }
    let verdicts = verapdf::validate(&lib, "ua1", &files);
    if let Some((index, verdict)) = verdicts.iter().enumerate().find(|(_, verdict)| !verdict.passed) {
        let (setup, recipe) = &recipes[index];
        panic!("a document does not conform to PDF/UA-1\nrules: {:?}\nsetup: {setup:?}\nrecipe: {recipe:#?}\nfile: {}", verdict.failures, verdict.path.display());
    }
}
