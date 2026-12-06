//! Validation with veraPDF (<https://verapdf.org>), the reference validator for PDF/A.
//!
//! The tests need Java and the jars of veraPDF. They are skipped unless the environment variable
//! `VERAPDF_LIB` is the directory with the jars; `tools/fetch_verapdf.sh DIR` downloads them to
//! `DIR/lib`. One run of veraPDF starts a JVM, so the files are validated in batches.

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn lib() -> Option<PathBuf> {
    let lib = PathBuf::from(std::env::var_os("VERAPDF_LIB")?);
    lib.is_dir().then_some(lib)
}

/// The verdict of veraPDF on one file.
#[derive(Debug)]
pub struct Verdict {
    pub path: PathBuf,
    pub passed: bool,
    /// The rules that the file breaks (`6.2.4.3-2` and so on, with the text that veraPDF gives).
    pub failures: Vec<String>,
}

/// Validates `files` against the `flavour` (`1b`, `2b`, `2u`, `3b`, `3u`, `ua1`, ...), one verdict
/// for each file, in the order of `files`.
pub fn validate(lib: &Path, flavour: &str, files: &[PathBuf]) -> Vec<Verdict> {
    if files.is_empty() {
        return vec![];
    }
    let output = Command::new("java")
        .arg("-cp")
        .arg(format!("{}/*", lib.display()))
        .arg("org.verapdf.apps.GreenfieldCliWrapper")
        .args(["--flavour", flavour, "--format", "text", "--verbose"])
        .args(files)
        .output()
        .expect("cannot run java");
    let text = String::from_utf8_lossy(&output.stdout);
    let mut verdicts: Vec<Verdict> = vec![];
    for line in text.lines() {
        let verdict = line.split_once(' ').filter(|(verdict, _)| matches!(*verdict, "PASS" | "FAIL"));
        if let Some((verdict, rest)) = verdict {
            // "PASS /path/to/file.pdf" (the flavour may follow the path)
            let path = files.iter().find(|file| rest.starts_with(file.to_str().unwrap())).cloned().unwrap_or_else(|| PathBuf::from(rest));
            verdicts.push(Verdict { path, passed: verdict == "PASS", failures: vec![] });
        } else if let Some(last) = verdicts.last_mut() {
            if !line.trim().is_empty() {
                last.failures.push(line.trim().to_owned());
            }
        }
    }
    // the text of the rules that failed
    for verdict in verdicts.iter_mut().filter(|verdict| !verdict.passed) {
        let report = Command::new("java")
            .arg("-cp")
            .arg(format!("{}/*", lib.display()))
            .arg("org.verapdf.apps.GreenfieldCliWrapper")
            .args(["--flavour", flavour, "--format", "mrr"])
            .arg(&verdict.path)
            .output()
            .expect("cannot run java");
        let report = String::from_utf8_lossy(&report.stdout);
        verdict.failures.extend(report
            .lines()
            .filter_map(|line| line.trim().strip_prefix("<description>")?.strip_suffix("</description>"))
            .chain(report.lines().filter_map(|line| line.trim().strip_prefix("<errorMessage>")?.strip_suffix("</errorMessage>")))
            .map(str::to_owned));
    }
    assert_eq!(
        verdicts.len(),
        files.len(),
        "veraPDF did not give a verdict for every file:\n{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    verdicts
}
