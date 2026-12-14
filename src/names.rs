//! The name dictionary of the document catalog (ISO 32000-1, 7.7.4) and its name trees (7.9.6):
//! named destinations (12.3.2.3), which a viewer jumps to when a URL has the name as its
//! fragment (`document.pdf#chapter-2`), and embedded files (7.11.4).

use std::collections::BTreeMap;
use std::io::Result;

use crate as lemon_pdf;
use lemon_pdf_derive::PdfFormat;

use crate::annotation::Destination;
use crate::file_spec::FileSpecRef;
use crate::object::{ByteString, Formatter, PdfFormat};

/// The name dictionary of the catalog: the name trees of the document.
#[derive(Debug, Clone, Default, PdfFormat)]
#[omit_type(true)]
pub struct Names {
    pub dests: Option<DestinationTree>,
    pub embedded_files: Option<EmbeddedFilesTree>,
}

/// A name tree with all its entries in a single node (`<< /Names [...] >>`). The names are
/// byte strings in lexical order (the order of `Vec<u8>`, byte by byte).
#[derive(Debug, Clone, PartialEq)]
pub struct NameTree<T> {
    pub names: BTreeMap<Vec<u8>, T>,
}

impl<T> Default for NameTree<T> {
    fn default() -> Self {
        NameTree {
            names: BTreeMap::new(),
        }
    }
}

/// The named destinations of the document (`/Names /Dests`).
pub type DestinationTree = NameTree<Destination>;

/// The embedded files that viewers list as attachments of the document (`/Names
/// /EmbeddedFiles`). A file that is only associated with an element of the document (an `/AF`
/// array of a structure element or of the catalog) need not be in this tree.
pub type EmbeddedFilesTree = NameTree<FileSpecRef>;

// `/Names` is a flat array of alternating keys and values.
impl<T: PdfFormat> PdfFormat for NameTree<T> {
    fn write(&self, f: &mut Formatter) -> Result<()> {
        struct Entries<'a, T>(&'a BTreeMap<Vec<u8>, T>);
        impl<T> std::fmt::Debug for Entries<'_, T> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("Names")
            }
        }
        impl<T: PdfFormat> PdfFormat for Entries<'_, T> {
            fn write(&self, f: &mut Formatter) -> Result<()> {
                let mut array = f.format_array();
                for (name, value) in self.0 {
                    array = array.value(&ByteString(name.clone())).value(value);
                }
                array.finish()
            }
        }
        f.format_dictionary().key_value("Names", &Entries(&self.names)).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::IndirectReference;

    fn written(object: &dyn PdfFormat) -> String {
        let mut buffer = Vec::new();
        object
            .write(&mut Formatter::new(&mut buffer))
            .unwrap();
        String::from_utf8(buffer).unwrap()
    }

    #[test]
    fn name_trees_are_sorted_by_bytes() {
        let mut tree: NameTree<i64> = NameTree::default();
        tree.names.insert(b"b".to_vec(), 2);
        tree.names.insert(b"a".to_vec(), 1);
        tree.names.insert(b"ab".to_vec(), 3);
        tree.names.insert(vec![0xc3, 0xbc], 4);
        assert_eq!(
            written(&tree),
            "<< /Names [ (a) 1 (ab) 3 (b) 2 (\\303\\274) 4 ]\n>>"
        );
    }

    #[test]
    fn names_has_optional_trees() {
        assert_eq!(written(&Names::default()), "<< >>");
        let mut names = Names::default();
        names.embedded_files = Some(NameTree { names: BTreeMap::from([(b"x".to_vec(), IndirectReference::new(3, 0))]) });
        assert_eq!(written(&names), "<< /EmbeddedFiles << /Names [ (x) 3 0 R ]\n>>\n>>");
    }
}
