//! The metadata of a scientific article: where it was published, which version it is, and its
//! licences.
//!
//! There is no one standard for this in PDF. The properties here are the ones that publishers and
//! LaTeX (`hyperxmp`) write: PRISM Basic Metadata 3.0 (`prism`), the Journal Article Versions of
//! NISO RP-8-2008 (`jav`) and the licences of the NISO Access and License Indicators (`ali`).
//!
//! ```
//! use lemon_pdf::article::{Article, ArticleVersion};
//! use lemon_pdf::metadata::{Author, DocumentMetadata};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let metadata = DocumentMetadata {
//!     title: "On examples".into(),
//!     authors: vec![Author::new("Josiah Carberry").with_orcid("0000-0002-1825-0097"), "Ann Example".into()],
//!     article: Some(Article {
//!         doi: Some("10.1234/example.5".into()),
//!         publication_name: Some("Journal of Examples".into()),
//!         publication_type: Some("journal".into()),
//!         volume: Some("7".into()),
//!         first_page: Some("023003".into()),
//!         version: Some(ArticleVersion::AcceptedManuscript),
//!         licenses: vec!["https://creativecommons.org/licenses/by/4.0/".into()],
//!         ..Default::default()
//!     }),
//!     ..Default::default()
//! };
//! # metadata.to_xml(Default::default())?;
//! # Ok(())
//! # }
//! ```

use crate::metadata::{Date, MetadataError, XmpSchema, XmpStruct, XmpValue};

/// The publication of an article (or a chapter), for `DocumentMetadata::article`. The title, the
/// authors, the abstract and the date are in `DocumentMetadata`.
///
/// A DOI is also written as `dc:identifier` (`doi:10.1234/x`) if the metadata has no
/// `primary_identifier`. More properties of the same namespaces can be added with an `XmpSchema`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Article {
    /// `prism:doi`: the DOI alone, like `10.1234/example.5`, not a URL.
    pub doi: Option<String>,
    /// `prism:url`: where the article is. If it is `None`, it is the URL of the DOI at `doi.org`.
    pub url: Option<String>,
    /// `prism:subtitle`.
    pub subtitle: Option<String>,
    /// `prism:publicationName`: the title of the journal, the proceedings or the book.
    pub publication_name: Option<String>,
    /// `prism:aggregationType`: `journal`, `book` or another term of the PRISM vocabulary.
    pub publication_type: Option<String>,
    /// `prism:issn`: the ISSN of the printed journal, like `0031-899X`.
    pub issn: Option<String>,
    /// `prism:eIssn`: the ISSN of the electronic journal.
    pub eissn: Option<String>,
    /// `prism:isbn`.
    pub isbn: Option<String>,
    /// `prism:volume`.
    pub volume: Option<String>,
    /// `prism:number`: the issue in the volume.
    pub issue: Option<String>,
    /// `prism:startingPage`. A journal without pages has the number of the article here (PRISM has
    /// no property for it).
    pub first_page: Option<String>,
    /// `prism:endingPage`.
    pub last_page: Option<String>,
    /// `prism:pageRange`. If it is `None`, it is made from the first and the last page.
    pub page_range: Option<String>,
    /// `prism:coverDate`: the date of the issue.
    pub cover_date: Option<Date>,
    /// `prism:coverDisplayDate`: the date of the issue as it is printed, like `Spring 2020`.
    pub cover_display_date: Option<String>,
    /// `jav:journal_article_version`.
    pub version: Option<ArticleVersion>,
    /// `ali:license_ref`: the URLs of the licences.
    pub licenses: Vec<String>,
}

/// The version of a journal article (NISO RP-8-2008).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum ArticleVersion {
    /// `AO`: what the author wrote, like a preprint.
    AuthorsOriginal,
    /// `SMUR`: under review.
    SubmittedManuscript,
    /// `AM`: accepted, before the work of the publisher.
    AcceptedManuscript,
    /// `P`.
    Proof,
    /// `VoR`: as published.
    VersionOfRecord,
    /// `CVoR`.
    CorrectedVersionOfRecord,
    /// `EVoR`.
    EnhancedVersionOfRecord,
}

impl ArticleVersion {
    /// The abbreviation that is written.
    pub fn abbreviation(self) -> &'static str {
        match self {
            ArticleVersion::AuthorsOriginal => "AO",
            ArticleVersion::SubmittedManuscript => "SMUR",
            ArticleVersion::AcceptedManuscript => "AM",
            ArticleVersion::Proof => "P",
            ArticleVersion::VersionOfRecord => "VoR",
            ArticleVersion::CorrectedVersionOfRecord => "CVoR",
            ArticleVersion::EnhancedVersionOfRecord => "EVoR",
        }
    }
}

const PRISM: &str = "http://prismstandard.org/namespaces/basic/3.0/";
const JAV: &str = "http://www.niso.org/schemas/jav/1.0/";
const ALI: &str = "http://www.niso.org/schemas/ali/1.0/";

impl Article {
    /// The properties, for the metadata to write.
    pub(crate) fn schemas(&self) -> Result<Vec<XmpSchema>, MetadataError> {
        let doi = self.doi.as_deref().map(check_doi).transpose()?;
        for issn in [&self.issn, &self.eissn].into_iter().flatten() {
            check_issn(issn)?;
        }
        let url = self.url.clone().or_else(|| doi.map(doi_url));
        let range = self.page_range.clone().or_else(|| match (&self.first_page, &self.last_page) {
            (Some(first), Some(last)) if first != last => Some(format!("{first}-{last}")),
            (Some(first), Some(_)) => Some(first.clone()),
            _ => None,
        });
        let text = |text: &Option<String>| text.clone().map(XmpValue::Text);
        let mut prism = XmpSchema::new(PRISM, "prism", "PRISM Basic Metadata");
        for (name, value, description) in [
            ("doi", text(&self.doi), "Digital Object Identifier of the article"),
            ("url", url.map(XmpValue::Uri), "URL of the article"),
            ("subtitle", text(&self.subtitle), "Subtitle of the article"),
            ("publicationName", text(&self.publication_name), "Title of the publication that has the article"),
            ("aggregationType", text(&self.publication_type), "Type of the publication"),
            ("issn", text(&self.issn), "ISSN of the printed publication"),
            ("eIssn", text(&self.eissn), "ISSN of the electronic publication"),
            ("isbn", text(&self.isbn), "ISBN of the publication"),
            ("volume", text(&self.volume), "Volume of the publication"),
            ("number", text(&self.issue), "Issue in the volume"),
            ("startingPage", text(&self.first_page), "First page or number of the article"),
            ("endingPage", text(&self.last_page), "Last page of the article"),
            ("pageRange", range.map(XmpValue::Text), "Pages of the article"),
            ("coverDate", self.cover_date.clone().map(XmpValue::Date), "Date of the issue"),
            ("coverDisplayDate", text(&self.cover_display_date), "Date of the issue as it is printed"),
        ] {
            if let Some(value) = value {
                prism = prism.with(name, value, description);
            }
        }
        let mut schemas = vec![prism];
        if let Some(version) = self.version {
            schemas.push(XmpSchema::new(JAV, "jav", "NISO Journal Article Versions").with(
                "journal_article_version",
                XmpValue::Text(version.abbreviation().to_owned()),
                "Version of the article",
            ));
        }
        if !self.licenses.is_empty() {
            let license = |uri: &String| {
                let license = XmpStruct::new("LicenseRef", ALI, "ali", "A licence");
                XmpValue::Struct(license.with("uri", XmpValue::Uri(uri.clone()), "URL of the licence"))
            };
            let licenses = XmpValue::Bag(self.licenses.iter().map(license).collect());
            schemas.push(XmpSchema::new(ALI, "ali", "NISO Access and License Indicators").with("license_ref", licenses, "Licences of the article"));
        }
        Ok(schemas)
    }
}

fn check_doi(doi: &str) -> Result<&str, MetadataError> {
    let valid = doi.strip_prefix("10.").and_then(|doi| doi.split_once('/')).is_some_and(|(registrant, suffix)| {
        registrant.starts_with(|c: char| c.is_ascii_digit())
            && registrant.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.')
            && !suffix.is_empty()
            && !suffix.chars().any(|c| c.is_whitespace() || c.is_control())
    });
    valid.then_some(doi).ok_or_else(|| MetadataError::InvalidIdentifier("DOI", doi.to_owned()))
}

/// The URL of a DOI, whose characters that a URL cannot have are encoded.
fn doi_url(doi: &str) -> String {
    let mut url = "https://doi.org/".to_owned();
    for byte in doi.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url += &format!("%{byte:02X}");
        }
    }
    url
}

/// The value of the digits of an identifier, whose last one can be `X` (10).
fn digit_values(text: &str) -> Option<Vec<u32>> {
    let last = text.len().checked_sub(1)?;
    text.bytes()
        .enumerate()
        .map(|(index, byte)| match byte {
            b'0'..=b'9' => Some(u32::from(byte - b'0')),
            b'X' if index == last => Some(10),
            _ => None,
        })
        .collect()
}

fn check_issn(issn: &str) -> Result<(), MetadataError> {
    // the weights 8 to 1 (ISO 3297)
    let valid = issn.split_once('-').filter(|(a, b)| a.len() == 4 && b.len() == 4).is_some_and(|(a, b)| {
        digit_values(&format!("{a}{b}")).is_some_and(|digits| (1..=8).rev().zip(digits).map(|(weight, digit)| weight * digit).sum::<u32>() % 11 == 0)
    });
    if valid { Ok(()) } else { Err(MetadataError::InvalidIdentifier("ISSN", issn.to_owned())) }
}

/// The URL of an ORCID iD, which is given alone or as its URL.
pub(crate) fn orcid_url(orcid: &str) -> Result<String, MetadataError> {
    let id = ["https://orcid.org/", "http://orcid.org/"].iter().find_map(|start| orcid.strip_prefix(start)).unwrap_or(orcid);
    let groups: Vec<_> = id.split('-').collect();
    let valid = groups.len() == 4 && groups.iter().all(|group| group.len() == 4) && digit_values(&groups.concat()).is_some_and(|digits| {
        // ISO 7064, MOD 11-2: the check digit is the last one
        let (check, digits) = digits.split_last().unwrap();
        (digits.iter().fold(0, |sum, digit| (sum + digit) * 2) + check) % 11 == 1
    });
    valid.then(|| format!("https://orcid.org/{id}")).ok_or_else(|| MetadataError::InvalidIdentifier("ORCID iD", orcid.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orcids_are_checked() {
        // the examples of ORCID, and one of a published article
        for good in ["0000-0002-1825-0097", "0000-0001-5109-3700", "0000-0002-1694-233X", "0000-0001-6225-9470"] {
            assert_eq!(orcid_url(good).unwrap(), format!("https://orcid.org/{good}"));
            assert_eq!(orcid_url(&format!("http://orcid.org/{good}")).unwrap(), format!("https://orcid.org/{good}"));
        }
        for bad in ["", "0000-0002-1825-0098", "0000000218250097", "0000-0002-1694-233x", "X000-0002-1825-0097", "0000-0002-1825-009é"] {
            assert_eq!(orcid_url(bad), Err(MetadataError::InvalidIdentifier("ORCID iD", bad.into())), "{bad}");
        }
    }

    #[test]
    fn issns_are_checked() {
        for good in ["0031-899X", "2041-1723", "1538-7836", "2159-3930"] {
            assert_eq!(check_issn(good), Ok(()));
        }
        for bad in ["", "2041-1724", "20411723", "0031-899x", "2041-172"] {
            assert!(check_issn(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn dois_are_bare() {
        for good in ["10.1038/s41467-025-66164-2", "10.1000.10/123", "10.1002/(SICI)1096-8644(199601)99:1<1::AID>3.0.CO;2-1"] {
            assert_eq!(check_doi(good), Ok(good));
        }
        for bad in ["", "10.1234", "10.1234/", "doi:10.1234/x", "https://doi.org/10.1234/x", "10.1234/a b", "10./x"] {
            assert!(check_doi(bad).is_err(), "{bad}");
        }
        assert_eq!(doi_url("10.1/a<b>#ü"), "https://doi.org/10.1/a%3Cb%3E%23%C3%BC");
    }
}
