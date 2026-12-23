//! The logical structure of a tagged PDF document (ISO 32000-2, section 14.7).
//!
//! A tagged document has a tree of structure elements (`StructElem`) below the
//! `StructTreeRoot` of the document catalog. Structure elements point to the content they stand
//! for: marked-content sequences in the content streams of the pages (by their `MCID`) and
//! annotations (by object references). The `ParentTree` maps the other way, from the content to
//! its structure element.
//!
//! A structure element belongs to a namespace (`/NS`): without one it is in the default
//! standard structure namespace of PDF 1.7 (`http://iso.org/pdf/ssn`). PDF 2.0 adds the
//! standard structure namespace of PDF 2.0 (`http://iso.org/pdf2/ssn`, with its own roles and
//! `/RoleMapNS`), MathML (`http://www.w3.org/1998/Math/MathML`) and custom namespaces. They
//! are defined by `Namespace` dictionaries, which the writer writes with
//! `DocumentContext::write_namespace`, and the `namespaces` of the root has to list every
//! namespace that an element refers to with `/NS`.

use std::collections::BTreeMap;
use std::io::Result;

use crate as lemon_pdf;
use lemon_pdf_derive::PdfFormat;

use crate::annotation::Annotation;
use crate::conformance::Feature;
use crate::file_spec::AssociatedFileRef;
use crate::form::FormReference;
use crate::object::{ByteString, Formatter, IndirectReference, Name, PdfFormat, TextString};
use crate::Page;

/// The root of the structure tree, referenced from the document catalog (ISO 32000-2, Table
/// 354).
#[derive(Debug, Clone, PdfFormat)]
pub struct StructTreeRoot {
    /// The top-level structure elements (usually a single `Document` element).
    pub k: Vec<IndirectReference<StructElem>>,
    /// Maps the `StructParents` key of every page and form XObject and the `StructParent` key of every annotation
    /// to the structure element(s) that own its content.
    pub parent_tree: NumberTree<ParentTreeEntry>,
    /// The next unused key in the parent tree.
    pub parent_tree_next_key: i64,
    /// Maps non-standard structure types to standard ones. Used for the elements that have no
    /// namespace.
    #[skip_if("BTreeMap::is_empty")]
    pub role_map: BTreeMap<String, StructType>,
    /// The namespaces that the structure elements of the document use (`/Namespaces`, PDF
    /// 2.0). Every namespace that an element refers to with `/NS` has to be in this array.
    #[skip_if("Vec::is_empty")]
    #[requires(Feature::StructureNamespaces)]
    pub namespaces: Vec<NamespaceRef>,
    /// Maps the identifiers (`ID`) of the structure elements to the elements (`/IDTree`, PDF
    /// 1.3): an element identifier is only findable through it. The identifiers have to be
    /// unique in the tree.
    #[rename("IDTree")]
    pub id_tree: Option<StructureIdTree>,
}

/// The identifiers of the structure elements (`/IDTree` of the root): their `ID`, a byte
/// string, to the element.
pub type StructureIdTree = crate::names::NameTree<IndirectReference<StructElem>>;

impl StructTreeRoot {
    /// A root with the children `k`, the `parent_tree` and its next key, without a role map or
    /// namespaces.
    pub fn new(
        k: Vec<IndirectReference<StructElem>>,
        parent_tree: NumberTree<ParentTreeEntry>,
        parent_tree_next_key: i64,
    ) -> Self {
        StructTreeRoot {
            k,
            parent_tree,
            parent_tree_next_key,
            role_map: BTreeMap::new(),
            namespaces: Vec::new(),
            id_tree: None,
        }
    }
}

/// A number tree with all its entries in a single node (`<< /Nums [...] >>`).
#[derive(Debug, Clone, PartialEq)]
pub struct NumberTree<T> {
    pub nums: BTreeMap<i64, T>,
}

impl<T> Default for NumberTree<T> {
    fn default() -> Self {
        NumberTree {
            nums: BTreeMap::new(),
        }
    }
}

// A basic container type like arrays and dictionaries: `/Nums` is a flat array of alternating
// keys and values.
impl<T: PdfFormat> PdfFormat for NumberTree<T> {
    fn write(&self, f: &mut Formatter) -> Result<()> {
        struct Nums<'a, T>(&'a BTreeMap<i64, T>);
        impl<'a, T: PdfFormat> std::fmt::Debug for Nums<'a, T> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("Nums")
            }
        }
        impl<'a, T: PdfFormat> PdfFormat for Nums<'a, T> {
            fn write(&self, f: &mut Formatter) -> Result<()> {
                let mut nums = f.format_array();
                for (key, value) in self.0 {
                    nums = nums.value(key).value(value);
                }
                nums.finish()
            }
        }
        f.format_dictionary()
            .key_value("Nums", &Nums(&self.nums))
            .finish()
    }
}

/// The value of an entry of the parent tree.
#[derive(Debug, Clone, PartialEq, PdfFormat)]
pub enum ParentTreeEntry {
    /// The entry of a page or of a form XObject with `StructParents`: the structure element of every
    /// marked-content sequence in its content stream, indexed by its MCID. `None` for MCIDs that are not used.
    Page(Vec<Option<IndirectReference<StructElem>>>),
    /// The entry of an object (annotation) that is the content of a structure element.
    Object(IndirectReference<StructElem>),
}

/// A structure type (ISO 32000-2, 14.8.4): a standard type, or a custom one (`Other`) that a
/// role map maps to a standard type (or that a namespace defines, like the MathML `math`).
///
/// The types that PDF 2.0 adds (`DocumentFragment`, `Aside`, `Title`, `Hn` above 6, `Em`,
/// `Strong`, `FENote`, `Sub`, `Artifact`) are only in the PDF 2.0 standard structure
/// namespace; an element with one of them has to be in a namespace (see
/// [`StructElem::ns`]). The writer refuses them in a file that does not allow them.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StructType {
    // grouping elements
    Document,
    /// `DocumentFragment` (PDF 2.0).
    DocumentFragment,
    Part,
    Art,
    Sect,
    Div,
    /// `Aside` (PDF 2.0).
    Aside,
    BlockQuote,
    Caption,
    TOC,
    TOCI,
    Index,
    NonStruct,
    Private,
    // block-level elements
    P,
    H,
    H1,
    H2,
    H3,
    H4,
    H5,
    H6,
    /// A heading with a level above 6 (`H7`, `H8`, ...; PDF 2.0). Levels 1 to 6 are `H1` to
    /// `H6`; a level below 7 is an error when the element is written.
    Hn(u8),
    /// `Title` (PDF 2.0).
    Title,
    L,
    LI,
    Lbl,
    LBody,
    Table,
    TR,
    TH,
    TD,
    THead,
    TBody,
    TFoot,
    // inline-level elements
    Span,
    Quote,
    Note,
    Reference,
    BibEntry,
    Code,
    Link,
    Annot,
    Ruby,
    RB,
    RT,
    RP,
    Warichu,
    WT,
    WP,
    /// Emphasis (`Em`, PDF 2.0).
    Em,
    /// Strong importance (`Strong`, PDF 2.0).
    Strong,
    /// A footnote (`FENote`, PDF 2.0).
    FENote,
    /// A subdivision of a block-level element (`Sub`, PDF 2.0).
    Sub,
    // illustration elements
    Figure,
    Formula,
    Form,
    /// An artifact (`Artifact`, PDF 2.0): content that processors skip, but that has its
    /// place in the structure tree.
    Artifact,
    /// A non-standard structure type: a name of the namespace of the element, or a name that
    /// the `role_map` of the root maps to a standard type (in an element without a namespace).
    Other(Name),
}

impl StructType {
    /// Whether the type is one that PDF 2.0 adds to the standard structure namespace.
    pub fn is_pdf2(&self) -> bool {
        matches!(
            self,
            StructType::DocumentFragment
                | StructType::Aside
                | StructType::Title
                | StructType::Hn(_)
                | StructType::Em
                | StructType::Strong
                | StructType::FENote
                | StructType::Sub
                | StructType::Artifact
        )
    }

    fn name(&self) -> Option<&'static str> {
        Some(match self {
            StructType::Document => "Document",
            StructType::DocumentFragment => "DocumentFragment",
            StructType::Part => "Part",
            StructType::Art => "Art",
            StructType::Sect => "Sect",
            StructType::Div => "Div",
            StructType::Aside => "Aside",
            StructType::BlockQuote => "BlockQuote",
            StructType::Caption => "Caption",
            StructType::TOC => "TOC",
            StructType::TOCI => "TOCI",
            StructType::Index => "Index",
            StructType::NonStruct => "NonStruct",
            StructType::Private => "Private",
            StructType::P => "P",
            StructType::H => "H",
            StructType::H1 => "H1",
            StructType::H2 => "H2",
            StructType::H3 => "H3",
            StructType::H4 => "H4",
            StructType::H5 => "H5",
            StructType::H6 => "H6",
            StructType::Title => "Title",
            StructType::L => "L",
            StructType::LI => "LI",
            StructType::Lbl => "Lbl",
            StructType::LBody => "LBody",
            StructType::Table => "Table",
            StructType::TR => "TR",
            StructType::TH => "TH",
            StructType::TD => "TD",
            StructType::THead => "THead",
            StructType::TBody => "TBody",
            StructType::TFoot => "TFoot",
            StructType::Span => "Span",
            StructType::Quote => "Quote",
            StructType::Note => "Note",
            StructType::Reference => "Reference",
            StructType::BibEntry => "BibEntry",
            StructType::Code => "Code",
            StructType::Link => "Link",
            StructType::Annot => "Annot",
            StructType::Ruby => "Ruby",
            StructType::RB => "RB",
            StructType::RT => "RT",
            StructType::RP => "RP",
            StructType::Warichu => "Warichu",
            StructType::WT => "WT",
            StructType::WP => "WP",
            StructType::Em => "Em",
            StructType::Strong => "Strong",
            StructType::FENote => "FENote",
            StructType::Sub => "Sub",
            StructType::Figure => "Figure",
            StructType::Formula => "Formula",
            StructType::Form => "Form",
            StructType::Artifact => "Artifact",
            StructType::Hn(_) | StructType::Other(_) => return None,
        })
    }
}

// Not derived: `Hn` is a name with a number (`/H7`), and the types of PDF 2.0 need the feature.
impl PdfFormat for StructType {
    fn write(&self, f: &mut Formatter) -> Result<()> {
        if self.is_pdf2() {
            f.require(Feature::StructureTypes2)?;
        }
        match self {
            StructType::Hn(level) => {
                if *level < 7 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        format!("`Hn({level})`: a heading above H6 has a level of at least 7 (H1 to H6 are their own types)"),
                    ));
                }
                lemon_pdf::object::write_name(f, &format!("H{level}"))
            }
            StructType::Other(name) => PdfFormat::write(name, f),
            other => lemon_pdf::object::write_name(f, other.name().expect("a name for every type but Hn and Other")),
        }
    }
}

/// The target of a role in a namespace's role map (`/RoleMapNS`): a role of the default
/// standard structure namespace (`/P`), or a role of another namespace (`[/H1 12 0 R]`, the
/// role and the reference to the namespace dictionary).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamespaceRoleTarget {
    /// A structure type of the default standard structure namespace.
    Default(StructType),
    /// A structure type of the namespace `namespace`.
    Qualified(StructType, NamespaceRef),
}

impl PdfFormat for NamespaceRoleTarget {
    fn write(&self, f: &mut Formatter) -> Result<()> {
        match self {
            NamespaceRoleTarget::Default(role) => role.write(f),
            NamespaceRoleTarget::Qualified(role, namespace) => {
                f.require(Feature::StructureNamespaces)?;
                f.format_array().value(role).value(namespace).finish()
            }
        }
    }
}

/// The reference to a namespace dictionary.
pub type NamespaceRef = IndirectReference<Namespace>;

/// The namespace names that PDF defines (ISO 32000-2, 14.8.6).
pub mod namespace_name {
    /// The standard structure namespace of PDF 1.7, the default of elements without `/NS`.
    pub const PDF_1_7: &str = "http://iso.org/pdf/ssn";
    /// The standard structure namespace of PDF 2.0.
    pub const PDF_2_0: &str = "http://iso.org/pdf2/ssn";
    /// MathML 3.0.
    pub const MATHML: &str = "http://www.w3.org/1998/Math/MathML";
}

/// A namespace dictionary (ISO 32000-2, Table 356): a URI that identifies a set of structure
/// types and their attributes.
#[derive(Debug, Clone, PartialEq, PdfFormat)]
#[rename("Namespace")]
#[requires(Feature::StructureNamespaces)]
pub struct Namespace {
    /// The name of the namespace (`/NS`), conventionally a URI.
    #[rename("NS")]
    pub ns: TextString,
    /// Maps the structure types of this namespace to the structure types of another namespace
    /// (`/RoleMapNS`): a type of the default standard structure namespace, or a type and the
    /// reference to its namespace.
    #[rename("RoleMapNS")]
    #[skip_if("BTreeMap::is_empty")]
    pub role_map_ns: BTreeMap<String, NamespaceRoleTarget>,
    /// A file specification that identifies the schema of the namespace (`/Schema`), like
    /// the RELAX NG schema of MathML. The file is not attached by this; the caller writes it.
    pub schema: Option<crate::file_spec::FileSpecRef>,
}

impl Namespace {
    /// A namespace with the name `uri` (a URI) and no role map or schema.
    pub fn new(uri: impl Into<String>) -> Self {
        Namespace {
            ns: TextString(uri.into()),
            role_map_ns: BTreeMap::new(),
            schema: None,
        }
    }

    /// The standard structure namespace of PDF 1.7: `http://iso.org/pdf/ssn`. It is the
    /// namespace of elements without `/NS`.
    pub fn pdf17() -> Self {
        Self::new(namespace_name::PDF_1_7)
    }

    /// The standard structure namespace of PDF 2.0: `http://iso.org/pdf2/ssn`.
    pub fn pdf20() -> Self {
        Self::new(namespace_name::PDF_2_0)
    }

    /// The MathML namespace: `http://www.w3.org/1998/Math/MathML`.
    pub fn mathml() -> Self {
        Self::new(namespace_name::MATHML)
    }

    /// Adds the role mapping of `role` in this namespace to `target`.
    pub fn with_role_map(mut self, role: impl Into<String>, target: NamespaceRoleTarget) -> Self {
        self.role_map_ns.insert(role.into(), target);
        self
    }
}

/// The parent of a structure element.
#[derive(Debug, Clone, Copy, PartialEq, PdfFormat)]
pub enum StructParent {
    Root(IndirectReference<StructTreeRoot>),
    Elem(IndirectReference<StructElem>),
}

/// A child of a structure element.
#[derive(Debug, Clone, PartialEq, PdfFormat)]
pub enum StructKid {
    /// Another structure element.
    Elem(IndirectReference<StructElem>),
    /// A marked-content sequence on the page `Pg` of the parent element.
    Mcid(i64),
    /// A marked-content sequence, for example on another page than the `Pg` of the parent
    /// element.
    MarkedContent(MarkedContentReference),
    /// An annotation.
    Object(ObjectReference),
}

/// A marked-content reference dictionary (ISO 32000-2, Table 357).
#[derive(Debug, Clone, PartialEq, PdfFormat)]
#[rename("MCR")]
pub struct MarkedContentReference {
    /// The page of the marked content (default: the `Pg` of the parent element).
    pub pg: Option<IndirectReference<Page>>,
    /// The form XObject whose content stream has the marked content, if it is not the one of the
    /// page. The form has to be written with
    /// [`write_tagged_form`](crate::DocumentContext::write_tagged_form).
    pub stm: Option<FormReference>,
    #[rename("MCID")]
    pub mcid: i64,
}

/// An object reference dictionary (ISO 32000-2, Table 358).
#[derive(Debug, Clone, PartialEq, PdfFormat)]
#[rename("OBJR")]
pub struct ObjectReference {
    /// The page of the object (default: the `Pg` of the parent element).
    pub pg: Option<IndirectReference<Page>>,
    pub obj: IndirectReference<Annotation>,
}

/// The value of a structure attribute (ISO 32000-2, 14.7.6).
#[derive(Debug, Clone, PartialEq, PdfFormat)]
pub enum AttributeValue {
    Name(Name),
    Integer(i64),
    Number(f64),
    Text(TextString),
    Array(Vec<AttributeValue>),
    /// A boolean, for the attributes that PDF 2.0 adds to lists (`ContinuedList`).
    Boolean(bool),
    /// A byte string, for the attributes that PDF 2.0 adds to lists (`ContinuedFrom`, the
    /// `ID` of the list element).
    ByteString(ByteString),
}

/// The owner of an attribute object (ISO 32000-2, Table 360): the name of a standard owner,
/// like `Layout`, `List`, `Table`, `PrintField` or `Artifact`, or a namespace, whose attributes
/// are defined by that namespace (as MathML's are: `/O /NSO` and `/NS` the namespace).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttributeOwner {
    /// A standard owner, or a custom one of the document (`/O /Layout`).
    Standard(Name),
    /// A namespace (`/O /NSO`, `/NS` the namespace).
    Namespace(NamespaceRef),
}

/// The attributes of a structure element that belong to one owner (ISO 32000-2, Table 360).
///
/// The entries `O` and `NS` are written from `owner`, not from `attributes`: a map that has
/// them is an error when it is written.
#[derive(Debug, Clone, PartialEq)]
pub struct AttributeObject {
    pub owner: AttributeOwner,
    pub attributes: BTreeMap<String, AttributeValue>,
}

impl AttributeObject {
    /// An attribute object with the standard owner `owner`, like `Layout` or `Table`, and no
    /// attributes.
    pub fn new(owner: impl Into<Name>) -> Self {
        AttributeObject {
            owner: AttributeOwner::Standard(owner.into()),
            attributes: BTreeMap::new(),
        }
    }

    /// An attribute object whose attributes are owned by `namespace`.
    pub fn namespaced(namespace: NamespaceRef) -> Self {
        AttributeObject {
            owner: AttributeOwner::Namespace(namespace),
            attributes: BTreeMap::new(),
        }
    }

    /// Adds the attribute `name` with the value `value`.
    pub fn with(mut self, name: impl Into<String>, value: AttributeValue) -> Self {
        self.attributes.insert(name.into(), value);
        self
    }
}

// The owner is `/O /NSO` with `/NS`, which is not a struct of fields; and the map of attributes
// has to refuse the entries of the owner (`O` and `NS`).
impl PdfFormat for AttributeObject {
    fn write(&self, f: &mut Formatter) -> Result<()> {
        let mut dict = f.format_dictionary();
        match &self.owner {
            AttributeOwner::Standard(owner) => {
                dict = dict.key_value("O", owner);
            }
            AttributeOwner::Namespace(namespace) => {
                dict = dict
                    .has(Feature::StructureNamespaces)
                    .key_value("O", &Name::from_static("NSO"))
                    .key_value("NS", namespace);
            }
        }
        for (name, value) in &self.attributes {
            if matches!(name.as_str(), "O" | "NS") {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("the attribute object has an attribute `{name}`, which is the entry of its owner"),
                ));
            }
            dict = dict.key_value(name, value);
        }
        dict.finish()
    }
}

/// A structure element (ISO 32000-2, Table 355).
#[derive(Debug, Clone, PartialEq, PdfFormat)]
pub struct StructElem {
    /// The structure type.
    pub s: StructType,
    /// The parent element.
    pub p: StructParent,
    /// The element identifier (a byte string).
    #[rename("ID")]
    pub id: Option<ByteString>,
    /// The page that the `Mcid` children are on.
    pub pg: Option<IndirectReference<Page>>,
    /// The namespace of the element (`/NS`, PDF 2.0). Without it, the element is in the default
    /// standard structure namespace of PDF 1.7 (`http://iso.org/pdf/ssn`). The namespace has to
    /// be in the `namespaces` of the structure tree root as well.
    #[rename("NS")]
    #[requires(Feature::StructureNamespaces)]
    pub ns: Option<NamespaceRef>,
    /// The children, in logical (reading) order.
    #[skip_if("Vec::is_empty")]
    pub k: Vec<StructKid>,
    /// The attribute objects.
    #[skip_if("Vec::is_empty")]
    pub a: Vec<AttributeObject>,
    /// The title of the element.
    pub t: Option<TextString>,
    /// The language of the element if it differs from the language of its parent.
    pub lang: Option<TextString>,
    /// An alternate description, for example for figures and formulas.
    pub alt: Option<TextString>,
    /// The expanded form of an abbreviation.
    pub e: Option<TextString>,
    /// The text that is equivalent to the content of the element.
    pub actual_text: Option<TextString>,
    /// The associated files of the element (`/AF`, PDF 2.0): the files whose relationship is
    /// the element (the MathML of a formula, the data of a figure).
    #[rename("AF")]
    #[skip_if("Vec::is_empty")]
    #[requires(Feature::AssociatedFiles)]
    pub af: Vec<AssociatedFileRef>,
    /// The other structure elements that this one refers to (`/Ref`, PDF 2.0): a reference from
    /// a note in the text to a footnote, for example.
    #[rename("Ref")]
    #[skip_if("Vec::is_empty")]
    #[requires(Feature::StructureReferences)]
    pub references: Vec<IndirectReference<StructElem>>,
}

impl StructElem {
    pub fn new(s: StructType, p: StructParent) -> Self {
        StructElem {
            s,
            p,
            id: None,
            pg: None,
            ns: None,
            k: Vec::new(),
            a: Vec::new(),
            t: None,
            lang: None,
            alt: None,
            e: None,
            actual_text: None,
            af: Vec::new(),
            references: Vec::new(),
        }
    }

    /// The element in the namespace `namespace` (`/NS`, PDF 2.0).
    pub fn in_namespace(mut self, namespace: NamespaceRef) -> Self {
        self.ns = Some(namespace);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(object: &dyn PdfFormat) -> String {
        let mut buffer = Vec::new();
        object
            .write(&mut Formatter::new(&mut buffer))
            .unwrap();
        String::from_utf8(buffer).unwrap()
    }

    #[test]
    fn struct_elem_is_written() {
        let mut elem = StructElem::new(
            StructType::P,
            StructParent::Root(IndirectReference::new(1, 0)),
        );
        elem.pg = Some(IndirectReference::new(5, 0));
        elem.k = vec![
            StructKid::Mcid(0),
            StructKid::MarkedContent(MarkedContentReference {
                pg: Some(IndirectReference::new(6, 0)),
                stm: None,
                mcid: 3,
            }),
        ];
        elem.lang = Some(TextString("de".to_owned()));
        let output = written(&elem);
        assert_eq!(
            output,
            "<< /Type /StructElem\n/S /P\n/P 1 0 R\n/Pg 5 0 R\n\
             /K [ 0 << /Type /MCR\n/Pg 6 0 R\n/MCID 3\n>> ]\n/Lang (de)\n>>"
        );
    }

    #[test]
    fn custom_struct_type_and_attributes_are_written() {
        let mut elem = StructElem::new(
            StructType::Other(Name::from("Aside")),
            StructParent::Root(IndirectReference::new(1, 0)),
        );
        let mut attributes = BTreeMap::new();
        attributes.insert("Placement".to_owned(), AttributeValue::Name(Name::from("Block")));
        elem.a = vec![AttributeObject {
            owner: AttributeOwner::Standard(Name::from("Layout")),
            attributes,
        }];
        let output = written(&elem);
        assert!(output.contains("/S /Aside\n"), "{}", output);
        assert!(
            output.contains("/A [ << /O /Layout\n/Placement /Block\n>> ]"),
            "{}",
            output
        );
    }

    #[test]
    fn parent_tree_is_written() {
        let mut tree = NumberTree::default();
        tree.nums.insert(1, ParentTreeEntry::Object(IndirectReference::new(8, 0)));
        tree.nums.insert(
            0,
            ParentTreeEntry::Page(vec![Some(IndirectReference::new(7, 0)), None]),
        );
        let output = written(&tree);
        assert_eq!(output, "<< /Nums [ 0 [ 7 0 R null ] 1 8 0 R ]\n>>");
    }

    fn written_public(object: &dyn PdfFormat) -> String {
        let mut buffer = Vec::new();
        object
            .write(&mut Formatter::new(&mut buffer))
            .unwrap();
        String::from_utf8(buffer).unwrap()
    }

    #[test]
    fn namespaces_and_namespaced_attributes_serialize() {
        let namespace = Namespace::pdf20();
        assert_eq!(written_public(&namespace), "<< /Type /Namespace\n/NS (http://iso.org/pdf2/ssn)\n>>");
        let mathml = Namespace::mathml().with_role_map("math", NamespaceRoleTarget::Default(StructType::Formula));
        assert_eq!(
            written_public(&mathml),
            "<< /Type /Namespace\n/NS (http://www.w3.org/1998/Math/MathML)\n/RoleMapNS << /math /Formula\n>>\n>>"
        );
        let qualified = Namespace::new("urn:example").with_role_map(
            "section",
            NamespaceRoleTarget::Qualified(StructType::Sect, IndirectReference::new(7, 0)),
        );
        assert!(
            written_public(&qualified).contains("/RoleMapNS << /section [ /Sect 7 0 R ]\n>>\n"),
            "{}",
            written_public(&qualified)
        );
        assert_eq!(written_public(&Namespace::pdf17()), "<< /Type /Namespace\n/NS (http://iso.org/pdf/ssn)\n>>");

        let mut attributes = AttributeObject::namespaced(IndirectReference::new(8, 0));
        attributes
            .attributes
            .insert("lspace".to_owned(), AttributeValue::Text(TextString("2pt".to_owned())));
        assert_eq!(written_public(&attributes), "<< /O /NSO\n/NS 8 0 R\n/lspace (2pt)\n>>");
        assert_eq!(
            written_public(&AttributeObject::new("Layout").with("Placement", AttributeValue::Name(Name::from("Block")))),
            "<< /O /Layout\n/Placement /Block\n>>"
        );
        // a map with the entries of the owner is an error
        let mut bad = AttributeObject::new("Layout");
        bad.attributes.insert("O".to_owned(), AttributeValue::Name(Name::from("Table")));
        assert!(bad.write(&mut Formatter::new(&mut Vec::new())).is_err());
    }

    #[test]
    fn pdf2_structure_types_serialize() {
        assert_eq!(written(&StructType::Title), "/Title");
        assert_eq!(written(&StructType::Artifact), "/Artifact");
        assert_eq!(written(&StructType::Hn(7)), "/H7");
        assert_eq!(written(&StructType::Other(Name::from("mfrac"))), "/mfrac");
        assert_eq!(written(&StructType::Formula), "/Formula");
        // `Hn` below 7 is not a heading type
        assert!(StructType::Hn(6).write(&mut Formatter::new(&mut Vec::new())).is_err());
    }

    #[test]
    fn struct_elem_with_namespace_af_and_ref_is_written() {
        let mut elem = StructElem::new(StructType::Other(Name::from("mo")), StructParent::Elem(IndirectReference::new(2, 0)));
        elem.ns = Some(IndirectReference::new(3, 0));
        elem.af = vec![crate::file_spec::AssociatedFileRef::new(IndirectReference::new(4, 0))];
        elem.references = vec![IndirectReference::new(5, 0)];
        let output = written(&elem);
        assert!(output.contains("/NS 3 0 R\n"), "{output}");
        assert!(output.contains("/AF [ 4 0 R ]\n"), "{output}");
        assert!(output.contains("/Ref [ 5 0 R ]\n"), "{output}");
        // the namespace names are the URIs of the standard
        assert_eq!(namespace_name::PDF_1_7, "http://iso.org/pdf/ssn");
        assert_eq!(namespace_name::PDF_2_0, "http://iso.org/pdf2/ssn");
        assert_eq!(namespace_name::MATHML, "http://www.w3.org/1998/Math/MathML");
    }
}
