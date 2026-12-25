//! The metadata of a document: a typed model of the Dublin Core, XMP Basic and Adobe PDF
//! properties of XMP (ISO 16684-1), with properties of other schemas next to them.
//!
//! XMP is what the metadata is; the document information dictionary (`/Info`, ISO 32000-1,
//! 14.3.3), which PDF 2.0 mostly deprecates, is derived from it.
//! `DocumentContext::set_document_metadata` writes both, so they say the same.
//!
//! ```
//! use lemon_pdf::conformance::{OutputProfile, V17};
//! use lemon_pdf::metadata::{DocumentMetadata, LocalizedText};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let metadata = DocumentMetadata {
//!     title: LocalizedText::new("Thermodynamics").with("de", "Wärmelehre"),
//!     authors: vec!["Ann Example".into(), "Bo Example".into()],
//!     // the date of the publication, which is not when the file was made
//!     dates: vec!["2020-06".parse()?],
//!     creation_date: Some("2024-03-05T14:30:07+01:00".parse()?),
//!     ..Default::default()
//! };
//! let mut buffer = Vec::new();
//! let mut context = OutputProfile::<V17>::new().build(&mut buffer);
//! context.set_document_metadata(&metadata)?;
//! context.finish()?;
//! # Ok(())
//! # }
//! ```

use std::fmt;
use std::str::FromStr;

use crate::conformance::{PdfAPart, Standards};
use crate::document::{DocumentInfo, Version};
use crate::object::{Name, TextString};
use crate::xmp::{escape, xml_text, Packet, TypeDescription, XmpMetadata};

/// The metadata of a document. What is empty or `None` is not written.
///
/// The writer adds `dc:format` (`application/pdf`) and the identification of the standards of the
/// profile, and makes up nothing else: it does not read the clock. (The identification of PDF/X is also that of the
/// document: `xmpMM:DocumentID`, a first version and the default rendition, and the metadata is as old as the file.)
///
/// Characters that XML cannot have (most controls) are dropped, in the information dictionary too.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct DocumentMetadata {
    /// `dc:title`.
    pub title: LocalizedText,
    /// `dc:description`; `Subject` of the information dictionary.
    pub description: LocalizedText,
    /// `dc:rights`.
    pub rights: LocalizedText,
    /// `dc:creator`, in the order of the authors.
    pub authors: Vec<String>,
    /// `dc:contributor`.
    pub contributors: Vec<String>,
    /// `dc:publisher`.
    pub publishers: Vec<String>,
    /// `dc:subject`, one keyword or phrase each. `pdf:Keywords` is all of them in one string.
    pub keywords: Vec<String>,
    /// `dc:language`, language tags like `en-US`. (The `/Lang` of the document, which is the
    /// language of its text, is `DocumentContext::set_lang`.)
    pub languages: Vec<String>,
    /// `dc:identifier`.
    pub primary_identifier: Option<String>,
    /// `xmp:Identifier`.
    pub identifiers: Vec<Identifier>,
    /// `dc:source`: the resource that the document is derived from.
    pub source: Option<String>,
    /// `dc:relation`: related resources.
    pub relations: Vec<String>,
    /// `dc:type`: the kinds or genres of the document.
    pub types: Vec<String>,
    /// `dc:date`: dates in the life of the work, like its publication. They are not the
    /// timestamps of the file and are not in the information dictionary.
    pub dates: Vec<Date>,
    /// `xmp:CreateDate`: when the file was made.
    pub creation_date: Option<Date>,
    /// `xmp:ModifyDate`: when the file was last changed.
    pub modification_date: Option<Date>,
    /// `xmp:MetadataDate`: when the metadata was last changed.
    pub metadata_date: Option<Date>,
    /// `xmp:CreatorTool`: the program that made the document that was converted to PDF.
    pub creator_tool: Option<String>,
    /// `pdf:Producer`: the program that wrote the PDF.
    pub producer: Option<String>,
    /// `pdf:Trapped`: whether the pages were changed to hide that the plates of a press are not in register. A
    /// PDF/X file has to say it, and says that they were not if this is `None`.
    pub trapped: Option<bool>,
    /// `xmpMM:DocumentID`: a URI that identifies the document, like `uuid:` and a UUID. A PDF/X file has to
    /// have one, and gets one that is made of the hash of its content if this is `None`.
    pub document_id: Option<String>,
    /// Properties that are not among the fields above.
    pub extensions: Vec<XmpSchema>,
}

/// A text in one or more languages (a language alternative of XMP).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LocalizedText {
    /// The text for readers of any language (`x-default`). If it is `None`, the first of
    /// `translations` is written as the default too.
    pub default: Option<String>,
    /// The text in particular languages: the language tag and the text.
    pub translations: Vec<(String, String)>,
}

impl LocalizedText {
    /// A text without a language.
    pub fn new(text: impl Into<String>) -> Self {
        LocalizedText { default: Some(text.into()), translations: vec![] }
    }

    /// Adds the text in the language `language` (a tag like `de` or `en-US`).
    pub fn with(mut self, language: impl Into<String>, text: impl Into<String>) -> Self {
        self.translations.push((language.into(), text.into()));
        self
    }

    /// Whether there is no text at all.
    pub fn is_empty(&self) -> bool {
        self.default.is_none() && self.translations.is_empty()
    }

    /// The text that is written as `x-default`.
    pub fn default_text(&self) -> Option<&str> {
        self.default.as_deref().or_else(|| self.translations.first().map(|(_, text)| text.as_str()))
    }

    fn check(&self) -> Result<(), MetadataError> {
        for (index, (language, _)) in self.translations.iter().enumerate() {
            check_language(language)?;
            if self.translations[..index].iter().any(|(other, _)| other.eq_ignore_ascii_case(language)) {
                return Err(MetadataError::DuplicateLanguage(language.clone()));
            }
        }
        Ok(())
    }

    /// The items of the `rdf:Alt`, the default first.
    fn items(&self) -> Vec<(&str, &str)> {
        let default = self.default_text().map(|text| ("x-default", text));
        default.into_iter().chain(self.translations.iter().map(|(language, text)| (language.as_str(), text.as_str()))).collect()
    }
}

impl From<&str> for LocalizedText {
    fn from(text: &str) -> Self {
        LocalizedText::new(text)
    }
}

impl From<String> for LocalizedText {
    fn from(text: String) -> Self {
        LocalizedText::new(text)
    }
}

/// An identifier of the document (an item of `xmp:Identifier`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identifier {
    pub value: String,
    /// The system that the identifier is from, like `DOI` (the qualifier `xmpidq:Scheme`).
    pub scheme: Option<String>,
}

impl Identifier {
    /// An identifier without a scheme.
    pub fn new(value: impl Into<String>) -> Self {
        Identifier { value: value.into(), scheme: None }
    }

    /// Says which system the identifier is from.
    pub fn with_scheme(mut self, scheme: impl Into<String>) -> Self {
        self.scheme = Some(scheme.into());
        self
    }
}

/// A date with the precision that it was given with: `2020`, `2020-06`, `2020-06-15`,
/// `2020-06-15T14:30`, `2020-06-15T14:30:07` or with a fraction of a second, and a time with a
/// zone (`Z`, `+02:00`) or without. These are the dates of XMP, a profile of ISO 8601.
///
/// It is made with `parse`, which refuses days that the calendar does not have. `Display` writes
/// it as XMP does.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Date {
    year: u16,
    month: Option<u8>,
    day: Option<u8>,
    time: Option<Time>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Time {
    hour: u8,
    minute: u8,
    second: Option<u8>,
    /// The digits after the point.
    fraction: Option<String>,
    /// Minutes east of UTC.
    offset: Option<i16>,
}

impl Date {
    /// The date as a PDF date string (ISO 32000-1, 7.9.4): `D:20200615143007+02'00`.
    ///
    /// A date of reduced precision stays one (`D:202006`): the fields that a PDF date leaves out
    /// have defaults for readers that need a point in time, but none is claimed. A time always
    /// has seconds (a zone can only follow them), and the fraction of a second, which PDF dates
    /// do not have, is cut off.
    pub fn to_pdf_date(&self) -> String {
        let mut out = format!("D:{:04}", self.year);
        for field in [self.month, self.day].into_iter().flatten() {
            out += &format!("{field:02}");
        }
        if let Some(time) = &self.time {
            out += &format!("{:02}{:02}{:02}", time.hour, time.minute, time.second.unwrap_or(0));
            out += &time.zone('\'');
        }
        out
    }
}

impl Date {
    /// Whether a PDF date is the same point in time for every reader: it has a time with a zone, and
    /// no fraction of a second that the PDF date would lose.
    fn is_exact_in_pdf(&self) -> bool {
        self.time.as_ref().is_some_and(|time| {
            time.offset.is_some() && time.fraction.as_ref().is_none_or(|digits| digits.bytes().all(|digit| digit == b'0'))
        })
    }
}

impl Time {
    fn zone(&self, separator: char) -> String {
        match self.offset {
            None => String::new(),
            Some(0) => "Z".to_owned(),
            Some(offset) => {
                let (sign, minutes) = (if offset < 0 { '-' } else { '+' }, offset.unsigned_abs());
                format!("{sign}{:02}{separator}{:02}", minutes / 60, minutes % 60)
            }
        }
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}", self.year)?;
        for field in [self.month, self.day].into_iter().flatten() {
            write!(f, "-{field:02}")?;
        }
        if let Some(time) = &self.time {
            write!(f, "T{:02}:{:02}", time.hour, time.minute)?;
            if let Some(second) = time.second {
                write!(f, ":{second:02}")?;
            }
            if let Some(fraction) = &time.fraction {
                write!(f, ".{fraction}")?;
            }
            write!(f, "{}", time.zone(':'))?;
        }
        Ok(())
    }
}

impl FromStr for Date {
    type Err = MetadataError;

    fn from_str(text: &str) -> Result<Self, MetadataError> {
        parse_date(text).ok_or_else(|| MetadataError::InvalidDate(text.to_owned()))
    }
}

/// Takes `count` digits from the front of `text`.
fn digits(text: &mut &str, count: usize) -> Option<u16> {
    let field = text.get(..count).filter(|field| field.bytes().all(|byte| byte.is_ascii_digit()))?;
    *text = &text[count..];
    field.parse().ok()
}

/// Takes a separator and the two digits after it, whose value is in `range`. `Some(None)` is that
/// the separator is not there, `None` an error.
fn field(text: &mut &str, separator: char, range: std::ops::RangeInclusive<u16>) -> Option<Option<u8>> {
    let Some(rest) = text.strip_prefix(separator) else { return Some(None) };
    *text = rest;
    let value = digits(text, 2).filter(|value| range.contains(value))?;
    Some(Some(value as u8))
}

fn parse_date(mut text: &str) -> Option<Date> {
    let text = &mut text;
    let year = digits(text, 4)?;
    let month = field(text, '-', 1..=12)?;
    let mut day = None;
    if let Some(month) = month {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let days = match month {
            2 => 28 + u16::from(leap),
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        day = field(text, '-', 1..=days)?;
    }
    let mut time = None;
    if day.is_some() {
        if let Some(hour) = field(text, 'T', 0..=23)? {
            let minute = field(text, ':', 0..=59)??;
            let second = field(text, ':', 0..=59)?;
            let mut fraction = None;
            if let Some(rest) = text.strip_prefix('.').filter(|_| second.is_some()) {
                let length = rest.bytes().take_while(u8::is_ascii_digit).count();
                if length == 0 {
                    return None;
                }
                fraction = Some(rest[..length].to_owned());
                *text = &rest[length..];
            }
            let offset = if let Some(rest) = text.strip_prefix('Z') {
                *text = rest;
                Some(0)
            } else if let Some(sign) = text.chars().next().filter(|sign| matches!(sign, '+' | '-')) {
                let hours = field(text, sign, 0..=23)??;
                let minutes = field(text, ':', 0..=59)??;
                let offset = i16::from(hours) * 60 + i16::from(minutes);
                Some(if sign == '-' { -offset } else { offset })
            } else {
                None
            };
            time = Some(Time { hour, minute, second, fraction, offset });
        }
    }
    text.is_empty().then_some(Date { year, month, day, time })
}

/// Properties of one XMP namespace that `DocumentMetadata` has no field for.
///
/// In a PDF/A-1, -2 or -3 file, the packet also has the description of the schema that those
/// parts want for a schema that they do not predefine (the `pdfaExtension` schema, ISO 19005-2,
/// 6.6.2.3.3). PDF/A-4 has no such description. It recommends to associate a file with a RELAX NG
/// schema instead, which the writer does not do.
///
/// In the namespaces of Dublin Core, XMP Basic, XMP Rights Management and Adobe PDF, only the
/// properties that those define and that are not written from a field are accepted, with their
/// type: `dc:coverage`, `xmp:BaseURL`, `xmp:Nickname`, `xmp:Label`, `xmp:Rating` and all of
/// `xmpRights`. PDF/A-1 is older than `xmp:Label` and `xmp:Rating` and refuses them. The
/// namespaces that identify a standard (`pdfaid`, `pdfuaid`, `pdfd` and so on) are the writer's.
#[derive(Debug, Clone, PartialEq)]
pub struct XmpSchema {
    /// The URI of the namespace, which ends with `/` or `#` by convention.
    pub namespace: String,
    /// The prefix of the namespace, an ASCII name.
    pub prefix: String,
    /// What the schema is, for the description in PDF/A.
    pub description: String,
    pub properties: Vec<XmpProperty>,
}

impl XmpSchema {
    /// A schema without properties.
    pub fn new(namespace: impl Into<String>, prefix: impl Into<String>, description: impl Into<String>) -> Self {
        XmpSchema { namespace: namespace.into(), prefix: prefix.into(), description: description.into(), properties: vec![] }
    }

    /// Adds a property.
    pub fn with(mut self, name: impl Into<String>, value: XmpValue, description: impl Into<String>) -> Self {
        self.properties.push(XmpProperty { name: name.into(), value, description: description.into(), category: Default::default() });
        self
    }
}

/// A property of an [`XmpSchema`].
#[derive(Debug, Clone, PartialEq)]
pub struct XmpProperty {
    /// The name without the prefix, an ASCII name.
    pub name: String,
    pub value: XmpValue,
    /// What the property is, for the description in PDF/A.
    pub description: String,
    /// Who sets the property, for the description in PDF/A.
    pub category: XmpCategory,
}

/// Who sets a property (`pdfaProperty:category`).
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub enum XmpCategory {
    /// The user, like a title.
    #[default]
    External,
    /// The program that writes the file, from its content.
    Internal,
}

/// The value of an [`XmpProperty`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum XmpValue {
    Text(String),
    Uri(String),
    Integer(i64),
    Boolean(bool),
    Date(Date),
    /// A text in several languages.
    Localized(LocalizedText),
    /// Named fields.
    Struct(XmpStruct),
    /// A list without an order. The items are of one type, and neither lists nor localized texts.
    Bag(Vec<XmpValue>),
    /// A list with an order. The items are as in `Bag`.
    Seq(Vec<XmpValue>),
}

/// A structure: a value of named fields, like a grant with a funder and a number.
///
/// Structures with the same `type_name` in a schema are of one type. They need not all have the same
/// fields, but a field has to have the same type in all of them.
#[derive(Debug, Clone, PartialEq)]
pub struct XmpStruct {
    /// The name of the type, for the description in PDF/A.
    pub type_name: String,
    /// The URI of the namespace of the fields, which can be the one of the schema.
    pub namespace: String,
    /// The prefix of the namespace.
    pub prefix: String,
    /// What the type is, for the description in PDF/A.
    pub description: String,
    pub fields: Vec<XmpField>,
}

/// A field of an [`XmpStruct`].
#[derive(Debug, Clone, PartialEq)]
pub struct XmpField {
    /// The name without the prefix, an ASCII name.
    pub name: String,
    pub value: XmpValue,
    /// What the field is, for the description in PDF/A.
    pub description: String,
}

impl XmpStruct {
    /// A structure without fields.
    pub fn new(
        type_name: impl Into<String>,
        namespace: impl Into<String>,
        prefix: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        XmpStruct {
            type_name: type_name.into(),
            namespace: namespace.into(),
            prefix: prefix.into(),
            description: description.into(),
            fields: vec![],
        }
    }

    /// Adds a field.
    pub fn with(mut self, name: impl Into<String>, value: XmpValue, description: impl Into<String>) -> Self {
        self.fields.push(XmpField { name: name.into(), value, description: description.into() });
        self
    }

    /// Checks the structure and adds its type to `types`, or its fields to the type that is there.
    fn describe(&self, types: &mut Vec<TypeDescription>, namespaces: &mut Namespaces) -> Result<String, MetadataError> {
        const XMP_TYPES: [&str; 8] = ["Text", "URI", "URL", "Integer", "Real", "Boolean", "Date", "MIMEType"];
        check_name(&self.type_name)?;
        if XMP_TYPES.iter().any(|name| name.eq_ignore_ascii_case(&self.type_name)) {
            return Err(MetadataError::InvalidName(self.type_name.clone()));
        }
        if self.fields.is_empty() {
            return Err(MetadataError::InvalidValue);
        }
        namespaces.declare(&self.prefix, &self.namespace)?;
        let mut fields = vec![];
        for (index, field) in self.fields.iter().enumerate() {
            check_name(&field.name)?;
            if self.fields[..index].iter().any(|other| other.name == field.name) {
                return Err(MetadataError::Duplicate(format!("{}:{}", self.prefix, field.name)));
            }
            fields.push([field.name.clone(), field.value.describe(types, namespaces)?, field.description.clone()]);
        }
        let conflict = || MetadataError::Duplicate(self.type_name.clone());
        let Some(known) = types.iter_mut().find(|known| known.name == self.type_name) else {
            types.push(TypeDescription {
                name: self.type_name.clone(),
                namespace: self.namespace.clone(),
                prefix: self.prefix.clone(),
                description: self.description.clone(),
                fields,
            });
            return Ok(self.type_name.clone());
        };
        if known.namespace != self.namespace {
            return Err(conflict());
        }
        for field in fields {
            match known.fields.iter().find(|other| other[0] == field[0]) {
                Some(other) if other[1] != field[1] => return Err(conflict()),
                Some(_) => {}
                None => known.fields.push(field),
            }
        }
        Ok(self.type_name.clone())
    }
}

impl XmpValue {
    /// Checks the value and gives the name of its type in an extension schema. The types of the
    /// structures in it are added to `types`, and their namespaces to `namespaces`.
    fn describe(&self, types: &mut Vec<TypeDescription>, namespaces: &mut Namespaces) -> Result<String, MetadataError> {
        let mut array = |kind: &str, items: &[XmpValue]| {
            let mut item_type = None;
            for item in items {
                if matches!(item, XmpValue::Localized(_) | XmpValue::Bag(_) | XmpValue::Seq(_)) {
                    return Err(MetadataError::InvalidValue);
                }
                let this = item.describe(types, namespaces)?;
                if item_type.get_or_insert_with(|| this.clone()) != &this {
                    return Err(MetadataError::InvalidValue);
                }
            }
            item_type.map(|item_type| format!("{kind} {item_type}")).ok_or(MetadataError::InvalidValue)
        };
        Ok(match self {
            XmpValue::Text(_) => "Text".to_owned(),
            XmpValue::Uri(_) => "URI".to_owned(),
            XmpValue::Integer(_) => "Integer".to_owned(),
            XmpValue::Boolean(_) => "Boolean".to_owned(),
            XmpValue::Date(_) => "Date".to_owned(),
            XmpValue::Localized(text) => {
                text.check()?;
                if text.is_empty() {
                    return Err(MetadataError::InvalidValue);
                }
                "Lang Alt".to_owned()
            }
            XmpValue::Struct(value) => value.describe(types, namespaces)?,
            XmpValue::Bag(items) => array("bag", items)?,
            XmpValue::Seq(items) => array("seq", items)?,
        })
    }

    /// The value as the XML element `tag`.
    fn to_element(&self, tag: &str) -> String {
        let array = |kind: &str, items: &[XmpValue]| {
            let items: String = items.iter().map(|item| item.to_element("rdf:li")).collect();
            format!("<{tag}><rdf:{kind}>{items}</rdf:{kind}></{tag}>")
        };
        let simple = |text: &str| format!("<{tag}>{}</{tag}>", escape(text));
        match self {
            XmpValue::Text(text) | XmpValue::Uri(text) => simple(text),
            XmpValue::Integer(number) => simple(&number.to_string()),
            XmpValue::Boolean(value) => simple(if *value { "True" } else { "False" }),
            XmpValue::Date(date) => simple(&date.to_string()),
            XmpValue::Localized(text) => {
                let item = |(language, text): (&str, &str)| format!("<rdf:li xml:lang=\"{language}\">{}</rdf:li>", escape(text));
                let items: String = text.items().into_iter().map(item).collect();
                format!("<{tag}><rdf:Alt>{items}</rdf:Alt></{tag}>")
            }
            XmpValue::Struct(value) => {
                let fields: String =
                    value.fields.iter().map(|field| field.value.to_element(&format!("{}:{}", value.prefix, field.name))).collect();
                format!("<{tag} rdf:parseType=\"Resource\">{fields}</{tag}>")
            }
            XmpValue::Bag(items) => array("Bag", items),
            XmpValue::Seq(items) => array("Seq", items),
        }
    }
}

/// The namespaces of the extensions, by prefix.
#[derive(Debug, Default)]
struct Namespaces(Vec<(String, String)>);

impl Namespaces {
    /// Adds a namespace of the caller. It has one prefix, and the prefix no other namespace.
    fn declare(&mut self, prefix: &str, uri: &str) -> Result<(), MetadataError> {
        check_name(prefix)?;
        if uri.is_empty() || !uri.contains(':') || uri.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(MetadataError::InvalidNamespace(uri.to_owned()));
        }
        if RESERVED_NAMESPACES.contains(&uri)
            || RESERVED_NAMESPACE_STARTS.iter().any(|start| uri.starts_with(start))
            || STANDARD_SCHEMAS.iter().any(|(_, standard, _)| *standard == uri)
        {
            return Err(MetadataError::Reserved(uri.to_owned()));
        }
        if RESERVED_PREFIXES.contains(&prefix)
            || STANDARD_SCHEMAS.iter().any(|(standard, ..)| *standard == prefix)
            || prefix.get(..3).is_some_and(|start| start.eq_ignore_ascii_case("xml"))
        {
            return Err(MetadataError::Reserved(prefix.to_owned()));
        }
        match self.0.iter().find(|(other_prefix, other)| other_prefix == prefix || other == uri) {
            None => self.0.push((prefix.to_owned(), uri.to_owned())),
            Some((other_prefix, other)) if other_prefix == prefix && other == uri => {}
            Some((_, other)) if other == uri => return Err(MetadataError::Duplicate(uri.to_owned())),
            Some(_) => return Err(MetadataError::Duplicate(prefix.to_owned())),
        }
        Ok(())
    }
}

/// Why metadata cannot be written. As an `std::io::Error` it is of the kind `InvalidInput`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MetadataError {
    /// The text is not a date of XMP, or the day is not in the calendar.
    InvalidDate(String),
    /// The text is not a language tag.
    InvalidLanguage(String),
    /// A text has two translations to the language.
    DuplicateLanguage(String),
    /// The text cannot be the name of an XMP property or the prefix of a namespace.
    InvalidName(String),
    /// The text cannot be the URI of a namespace.
    InvalidNamespace(String),
    /// The namespace or prefix is the writer's.
    Reserved(String),
    /// Two schemas have the same namespace or prefix, two properties or fields the same name, or two
    /// structures with the same name of the type do not fit together.
    Duplicate(String),
    /// A standard schema does not have the property (with a value of that type), or not in the
    /// standard that the file is written for, or the property has a field in `DocumentMetadata`.
    UnsupportedProperty(String),
    /// A list, a structure or a localized text is empty, or a list has items of several types, lists
    /// or localized texts.
    InvalidValue,
    /// The document has both an XMP packet of the caller and typed metadata.
    TwoPackets,
}

impl fmt::Display for MetadataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MetadataError::InvalidDate(text) => write!(f, "{text:?} is not a date like 2020-06-15 or 2020-06-15T14:30:07Z"),
            MetadataError::InvalidLanguage(text) => write!(f, "{text:?} is not a language tag"),
            MetadataError::DuplicateLanguage(text) => write!(f, "a text has two translations to {text:?}"),
            MetadataError::InvalidName(text) => write!(f, "{text:?} is not an ASCII name of XML"),
            MetadataError::InvalidNamespace(text) => write!(f, "{text:?} is not the URI of an XMP namespace"),
            MetadataError::Reserved(text) => write!(f, "the XMP namespace {text:?} is written by lemon_pdf only"),
            MetadataError::Duplicate(text) => write!(f, "the XMP metadata has {text:?} twice"),
            MetadataError::UnsupportedProperty(text) => {
                write!(f, "{text} cannot be an extension property: it has a field of its own, or its schema (in this standard) does not have it with this type")
            }
            MetadataError::InvalidValue => {
                write!(f, "an XMP value cannot be empty, and the items of a list have to be of one type that is not a list")
            }
            MetadataError::TwoPackets => {
                write!(f, "a document has either set_document_metadata or set_metadata/set_xmp, not both")
            }
        }
    }
}

impl std::error::Error for MetadataError {}

impl From<MetadataError> for std::io::Error {
    fn from(error: MetadataError) -> Self {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, error)
    }
}

fn check_language(language: &str) -> Result<(), MetadataError> {
    let mut subtags = language.split('-');
    let primary = subtags.next().unwrap_or_default();
    let subtag = |text: &str| (1..=8).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_alphanumeric());
    let valid = subtag(primary) && primary.bytes().all(|byte| byte.is_ascii_alphabetic()) && subtags.all(subtag);
    if valid && !language.eq_ignore_ascii_case("x-default") {
        Ok(())
    } else {
        Err(MetadataError::InvalidLanguage(language.to_owned()))
    }
}

fn check_name(name: &str) -> Result<(), MetadataError> {
    let mut bytes = name.bytes();
    let valid = bytes.next().is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'));
    if valid {
        Ok(())
    } else {
        Err(MetadataError::InvalidName(name.to_owned()))
    }
}

/// The namespace of XMP Media Management.
const XMP_MM: (&str, &str) = ("xmpMM", "http://ns.adobe.com/xap/1.0/mm/");

/// A UUID of version 8 (RFC 9562: made in a way of its own) as the URI that XMP has for it.
pub(crate) fn uuid(hash: u128) -> String {
    let bits = hash & !(0xf << 76 | 0b11 << 62) | 8 << 76 | 0b10 << 62;
    let digits = format!("{bits:032x}");
    format!("uuid:{}-{}-{}-{}-{}", &digits[..8], &digits[8..12], &digits[12..16], &digits[16..20], &digits[20..])
}

const XMPIDQ: (&str, &str) = ("xmpidq", "http://ns.adobe.com/xmp/Identifier/qual/1.0/");

/// The schemas whose properties are predefined: the prefix, the namespace and the properties that
/// can be extensions (the others have fields, or are the writer's), with the type and whether
/// PDF/A-1 (XMP 2004) has them.
type StandardSchema = (&'static str, &'static str, &'static [(&'static str, &'static str, bool)]);
const STANDARD_SCHEMAS: [StandardSchema; 4] = [
    ("dc", "http://purl.org/dc/elements/1.1/", &[("coverage", "Text", true)]),
    ("pdf", "http://ns.adobe.com/pdf/1.3/", &[]),
    (
        "xmp",
        "http://ns.adobe.com/xap/1.0/",
        &[("BaseURL", "URI", true), ("Nickname", "Text", true), ("Label", "Text", false), ("Rating", "Integer", false)],
    ),
    (
        "xmpRights",
        "http://ns.adobe.com/xap/1.0/rights/",
        &[
            ("Certificate", "URI", true),
            ("Marked", "Boolean", true),
            ("Owner", "bag Text", true),
            ("UsageTerms", "Lang Alt", true),
            ("WebStatement", "URI", true),
        ],
    ),
];

/// The namespaces that are the writer's: the syntax of XMP and the identification of standards.
const RESERVED_NAMESPACES: [&str; 9] = [
    "adobe:ns:meta/",
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
    "http://www.w3.org/XML/1998/namespace",
    "http://www.w3.org/2000/xmlns/",
    XMPIDQ.1,
    "http://pdfa.org/declarations/",
    "http://www.npes.org/pdfx/ns/id/",
    "http://www.npes.org/pdfvt/ns/id/",
    "http://www.aiim.org/pdfe/ns/id/",
];
/// `pdfaid` and the schemas of PDF/A extensions, and `pdfuaid`.
const RESERVED_NAMESPACE_STARTS: [&str; 2] = ["http://www.aiim.org/pdfa/ns/", "http://www.aiim.org/pdfua/ns/"];
const RESERVED_PREFIXES: [&str; 12] = [
    "x", "rdf", "xmpidq", "pdfxid", "pdfd", "pdfaid", "pdfuaid", "pdfaExtension", "pdfaSchema", "pdfaProperty", "pdfaType", "pdfaField",
];

/// All of `items` in one string. The separator is a comma, or a semicolon if there is a comma in
/// an item (`Example, Ann; Example, Bo`).
fn joined(items: &[String]) -> Option<String> {
    let separator = if items.iter().any(|item| item.contains(',')) { "; " } else { ", " };
    (!items.is_empty()).then(|| items.join(separator))
}

impl DocumentMetadata {
    /// The XMP packet for a file that claims `standards`.
    pub fn to_xml(&self, standards: Standards) -> Result<String, MetadataError> {
        let pdfx = standards.pdfx.is_some();
        let trapped = self.trapped.or(pdfx.then_some(false));
        let mut packet = Packet::default();
        if trapped.is_some() && standards.pdfa.is_some_and(|level| !level.part().is_pdf2()) {
            // (the schema of XMP 2005, which PDF/A knows, does not have the property)
            let property = ["Trapped", "Text", "internal", "Whether the document has been trapped"].map(str::to_owned);
            packet.describe_schema("Adobe PDF schema", "http://ns.adobe.com/pdf/1.3/", "pdf", &[property], &[]);
        }
        packet.text("dc:format", "application/pdf");
        for (tag, text) in [("dc:title", &self.title), ("dc:description", &self.description), ("dc:rights", &self.rights)] {
            text.check()?;
            packet.localized(tag, &text.items());
        }
        for language in &self.languages {
            check_language(language)?;
        }
        packet.array("dc:creator", "Seq", &self.authors);
        for (tag, items) in [
            ("dc:contributor", &self.contributors),
            ("dc:publisher", &self.publishers),
            ("dc:subject", &self.keywords),
            ("dc:language", &self.languages),
            ("dc:relation", &self.relations),
            ("dc:type", &self.types),
        ] {
            packet.array(tag, "Bag", items);
        }
        packet.array("dc:date", "Seq", self.dates.iter().map(Date::to_string));
        let texts = [
            ("dc:identifier", self.primary_identifier.clone()),
            ("dc:source", self.source.clone()),
            ("pdf:Keywords", joined(&self.keywords)),
            ("pdf:Producer", self.producer.clone()),
            ("xmp:CreatorTool", self.creator_tool.clone()),
            ("xmp:CreateDate", self.creation_date.as_ref().map(Date::to_string)),
            ("xmp:ModifyDate", self.modification_date.as_ref().map(Date::to_string)),
            ("xmp:MetadataDate", self.metadata_date.as_ref().or(self.modification_date.as_ref().filter(|_| pdfx)).map(Date::to_string)),
            ("pdf:Trapped", trapped.map(|trapped| if trapped { "True" } else { "False" }.to_owned())),
        ];
        for (tag, text) in texts {
            if let Some(text) = text {
                packet.text(tag, &text);
            }
        }
        if self.identifiers.iter().any(|identifier| identifier.scheme.is_some()) {
            packet.namespace(XMPIDQ.0, XMPIDQ.1);
        }
        packet.identifiers(self.identifiers.iter().map(|identifier| (identifier.value.as_str(), identifier.scheme.as_deref())));
        self.write_media_management(&mut packet, pdfx)?;
        self.write_extensions(&mut packet, standards)?;
        Ok(packet.finish(standards))
    }

    /// The schema of XMP Media Management among the extensions.
    fn own_media_management(&self) -> Option<&XmpSchema> {
        self.extensions.iter().find(|schema| schema.namespace == XMP_MM.1)
    }

    /// Whether the metadata says which document it is, in the field or in an extension.
    pub(crate) fn has_document_id(&self) -> bool {
        let own = self.own_media_management();
        self.document_id.is_some() || own.is_some_and(|schema| schema.properties.iter().any(|property| property.name == "DocumentID"))
    }

    /// The identification of the document: the field, and for PDF/X the version and the rendition. What the
    /// extensions have of the same schema is not written twice.
    fn write_media_management(&self, packet: &mut Packet, pdfx: bool) -> Result<(), MetadataError> {
        let own = self.own_media_management();
        let prefix = own.map_or(XMP_MM.0, |schema| schema.prefix.as_str());
        let mut declared = own.is_some();
        for (name, text) in [
            ("DocumentID", self.document_id.as_deref()),
            ("VersionID", pdfx.then_some("1")),
            ("RenditionClass", pdfx.then_some("default")),
        ] {
            let Some(text) = text else { continue };
            if own.is_some_and(|schema| schema.properties.iter().any(|property| property.name == name)) {
                if name == "DocumentID" {
                    return Err(MetadataError::Duplicate(format!("{prefix}:{name}")));
                }
                continue;
            }
            if !declared {
                if self.extensions.iter().any(|schema| schema.prefix == prefix) {
                    return Err(MetadataError::Duplicate(prefix.to_owned()));
                }
                packet.namespace(prefix, XMP_MM.1);
                declared = true;
            }
            packet.text(&format!("{prefix}:{name}"), text);
        }
        Ok(())
    }

    fn write_extensions(&self, packet: &mut Packet, standards: Standards) -> Result<(), MetadataError> {
        let part = standards.pdfa.map(|level| level.part());
        let described = part.is_some_and(|part| !part.is_pdf2());
        let extensions = &self.extensions;
        let mut namespaces = Namespaces::default();
        for (index, schema) in extensions.iter().enumerate() {
            let XmpSchema { namespace, prefix, .. } = schema;
            if extensions[..index].iter().any(|other| other.namespace == *namespace) {
                return Err(MetadataError::Duplicate(namespace.clone()));
            }
            // a standard schema has its own prefix, whatever the caller calls it
            let standard = STANDARD_SCHEMAS.iter().find(|(_, uri, _)| uri == namespace);
            let prefix = match standard {
                Some((prefix, ..)) => *prefix,
                None => prefix.as_str(),
            };
            if standard.is_none() {
                namespaces.declare(prefix, namespace)?;
            } else if prefix == "xmpRights" {
                packet.namespace(prefix, namespace);
            }
            let mut properties = vec![];
            let mut types = vec![];
            for (index, property) in schema.properties.iter().enumerate() {
                check_name(&property.name)?;
                let tag = format!("{prefix}:{}", property.name);
                if schema.properties[..index].iter().any(|other| other.name == property.name) {
                    return Err(MetadataError::Duplicate(tag));
                }
                let value_type = property.value.describe(&mut types, &mut namespaces)?;
                if let Some((_, _, properties)) = standard {
                    let allowed = properties.iter().any(|(name, value, pdfa1)| {
                        *name == property.name && *value == value_type && (*pdfa1 || part != Some(PdfAPart::Part1))
                    });
                    if !allowed {
                        return Err(MetadataError::UnsupportedProperty(tag));
                    }
                }
                packet.element(&property.value.to_element(&tag));
                let category = match property.category {
                    XmpCategory::External => "external",
                    XmpCategory::Internal => "internal",
                };
                properties.push([property.name.clone(), value_type, category.to_owned(), property.description.clone()]);
            }
            if described && standard.is_none() && !properties.is_empty() {
                packet.describe_schema(&schema.description, namespace, prefix, &properties, &types);
            }
        }
        for (prefix, uri) in &namespaces.0 {
            packet.namespace(prefix, uri);
        }
        Ok(())
    }

    /// The information dictionary of a file of `version` that claims `standards`.
    ///
    /// - Several authors or keywords are joined with commas, or with semicolons if one of them has
    ///   a comma. PDF/A-1 has no `Author` for several authors, because it wants the
    ///   entry to be the same as the only item of `dc:creator`. It has only the dates that are the
    ///   same point in time as in the XMP packet: those with a time and a zone, and without a
    ///   fraction of a second.
    /// - PDF 2.0 has only `CreationDate` and `ModDate`; the other entries are deprecated.
    /// - PDF/A-4 has no information dictionary (ISO 19005-4, 6.1.3).
    pub fn to_info(&self, version: Version, standards: Standards) -> DocumentInfo {
        if standards.pdfa.is_some_and(|level| level.part().is_pdf2()) {
            return DocumentInfo::new();
        }
        let text = |text: Option<&str>| text.map(xml_text);
        // PDF/A-1 compares `Author` with the only item of `dc:creator` (ISO 19005-1, 6.7.3), so
        // that several authors have no equivalent in the dictionary
        let part1 = standards.pdfa.is_some_and(|level| level.part() == PdfAPart::Part1);
        let authors = joined(&self.authors).filter(|_| !part1 || self.authors.len() == 1);
        // it compares the dates too, as points in time
        let date = |date: &Option<Date>| date.as_ref().filter(|date| !part1 || date.is_exact_in_pdf()).map(Date::to_pdf_date);
        [
            ("Title", text(self.title.default_text())),
            ("Author", text(authors.as_deref())),
            ("Subject", text(self.description.default_text())),
            ("Keywords", text(joined(&self.keywords).as_deref())),
            ("Creator", text(self.creator_tool.as_deref())),
            ("Producer", text(self.producer.as_deref())),
            ("CreationDate", date(&self.creation_date)),
            ("ModDate", date(&self.modification_date)),
        ]
        .into_iter()
        .filter(|(key, _)| version < Version::Pdf2_0 || matches!(*key, "CreationDate" | "ModDate"))
        .filter_map(|(key, value)| Some((key.to_owned(), TextString(value?))))
        .collect()
    }

    /// `Trapped` of the information dictionary, which is a name and not a text. PDF 2.0 deprecates it.
    pub(crate) fn trapped_entry(&self, version: Version, standards: Standards) -> Option<Name> {
        let trapped = self.trapped.or(standards.pdfx.map(|_| false)).filter(|_| version < Version::Pdf2_0)?;
        Some(Name::from(if trapped { "True" } else { "False" }))
    }
}

/// The metadata of the older type. The keywords are split at semicolons, or at commas if there is
/// no semicolon. It fails if a date is not one of XMP; other errors are found when the metadata
/// is written.
impl TryFrom<&XmpMetadata> for DocumentMetadata {
    type Error = MetadataError;

    fn try_from(metadata: &XmpMetadata) -> Result<Self, MetadataError> {
        let date = |date: &Option<String>| date.as_deref().map(str::parse).transpose();
        let keywords = metadata.keywords.as_deref().unwrap_or_default();
        let separator = if keywords.contains(';') { ';' } else { ',' };
        Ok(DocumentMetadata {
            title: metadata.title.clone().map(LocalizedText::new).unwrap_or_default(),
            description: metadata.description.clone().map(LocalizedText::new).unwrap_or_default(),
            authors: metadata.authors.clone(),
            keywords: keywords.split(separator).map(str::trim).filter(|keyword| !keyword.is_empty()).map(str::to_owned).collect(),
            languages: metadata.language.iter().cloned().collect(),
            creation_date: date(&metadata.create_date)?,
            modification_date: date(&metadata.modify_date)?,
            creator_tool: metadata.creator_tool.clone(),
            producer: metadata.producer.clone(),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(text: &str) -> Date {
        text.parse().unwrap()
    }

    #[test]
    fn dates_keep_their_precision() {
        for (xmp, pdf) in [
            ("2020", "D:2020"),
            ("2020-06", "D:202006"),
            ("2020-06-15", "D:20200615"),
            ("2020-06-15T14:30", "D:20200615143000"),
            ("2020-06-15T14:30Z", "D:20200615143000Z"),
            ("2020-06-15T14:30:07", "D:20200615143007"),
            ("2020-06-15T14:30:07.250+05:30", "D:20200615143007+05'30"),
            ("2020-06-15T14:30:07-00:30", "D:20200615143007-00'30"),
            ("2000-02-29", "D:20000229"),
            ("2024-02-29T00:00:00-23:59", "D:20240229000000-23'59"),
        ] {
            assert_eq!(date(xmp).to_string(), xmp);
            assert_eq!(date(xmp).to_pdf_date(), pdf);
        }
        assert_eq!(date("2020-06-15T14:30:07+00:00").to_string(), "2020-06-15T14:30:07Z");
    }

    #[test]
    fn what_is_not_a_date_is_refused() {
        for bad in [
            "", "20", "202", "20200615", "2020-", "2020-6", "2020-00", "2020-13", "2020-06-31", "2020-06-00", "2023-02-29",
            "1900-02-29", "2020-06T14:30", "2020-06-15 14:30", "2020-06-15T14", "2020-06-15T24:00", "2020-06-15T14:60",
            "2020-06-15T14:30:60", "2020-06-15T14:30:07.", "2020-06-15T14:30.5", "2020-06-15T14:30+0200", "2020-06-15T14:30+02",
            "2020-06-15T14:30+24:00", "2020-06-15T14:30Zx", " 2020", "2020-06-15Z", "+020-01", "2020-ü1", "ü020",
        ] {
            assert_eq!(bad.parse::<Date>(), Err(MetadataError::InvalidDate(bad.to_owned())), "{bad}");
        }
    }

    #[test]
    fn lists_are_joined_without_ambiguity() {
        assert_eq!(joined(&[]), None);
        assert_eq!(joined(&["a".into(), "b".into()]).unwrap(), "a, b");
        assert_eq!(joined(&["Doe, Ann".into(), "Bo".into()]).unwrap(), "Doe, Ann; Bo");
    }

    #[test]
    fn older_metadata_is_converted() {
        let old = XmpMetadata {
            title: Some("T".into()),
            keywords: Some("a, b c ,, d".into()),
            create_date: Some("2024-03-05T14:30:07Z".into()),
            ..Default::default()
        };
        let new = DocumentMetadata::try_from(&old).unwrap();
        assert_eq!(new.title, "T".into());
        assert_eq!(new.keywords, ["a", "b c", "d"]);
        assert_eq!(new.creation_date, Some(date("2024-03-05T14:30:07Z")));
        let bad = XmpMetadata { modify_date: Some("yesterday".into()), ..Default::default() };
        assert!(DocumentMetadata::try_from(&bad).is_err());
    }
}
