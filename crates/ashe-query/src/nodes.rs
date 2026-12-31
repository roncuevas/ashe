//! The syntax nodes of one file of a snapshot (AI-4C), and handles to them.
//!
//! A handle names a node of one file as the snapshot read it: the module, the
//! digest of its text and the node's place. Another file, even with the same
//! text, or other text of the same file, refuses it. It is not a symbol id and
//! does not survive an edit.

use ashe_modules::ModuleId;
use ashe_parser::{Node, NodeId, NodeIndex};

use crate::Snapshot;
use crate::references::file_digest;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct NodeHandle {
    module: (String, Vec<String>),
    digest: String,
    node: NodeId,
}

/// Why a handle names no node here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HandleError {
    /// It is a node of another file.
    OtherFile,
    /// The file's text is not the one the handle was made from.
    Stale,
}

/// One file's node index, able to make and check handles.
pub struct FileNodes<'a> {
    module: &'a ModuleId,
    digest: String,
    index: NodeIndex<'a>,
}

impl<'a> FileNodes<'a> {
    fn new(module: &'a ModuleId, source: &'a str) -> Self {
        Self {
            module,
            digest: file_digest(source),
            index: NodeIndex::parse(source)
                .expect("a resolved module parses")
                .1,
        }
    }

    pub fn index(&self) -> &NodeIndex<'a> {
        &self.index
    }

    /// `None` for an id that is not of this index.
    pub fn handle(&self, node: NodeId) -> Option<NodeHandle> {
        self.index.node(node).map(|_| NodeHandle {
            module: (
                self.module.package.clone(),
                self.module.logical_path.clone(),
            ),
            digest: self.digest.clone(),
            node,
        })
    }

    pub fn resolve(&self, handle: &NodeHandle) -> Result<&Node, HandleError> {
        let (package, path) = &handle.module;
        if *package != self.module.package || *path != self.module.logical_path {
            return Err(HandleError::OtherFile);
        }
        if handle.digest != self.digest {
            return Err(HandleError::Stale);
        }
        // The same text gives the same index, so the node is there.
        Ok(self
            .index
            .node(handle.node)
            .expect("a handle was made from this text"))
    }
}

impl Snapshot {
    /// The node index of `file`, named as query results name it, built now from
    /// the text the snapshot read. `None` for a file that was not loaded.
    pub fn nodes(&self, file: &str) -> Option<FileNodes<'_>> {
        self.module(file)
            .map(|module| FileNodes::new(&module.id, &module.source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(name: &str) -> ModuleId {
        ModuleId {
            package: "Pkg".to_owned(),
            logical_path: vec![name.to_owned()],
        }
    }

    #[test]
    fn a_handle_is_of_one_file_and_one_text() {
        let (a, b) = (module("a"), module("b"));
        let source = "fn f() { g() }";
        let first = FileNodes::new(&a, source);
        let (id, node) = first.index().iter().last().expect("nodes");
        let (handle, node) = (first.handle(id).expect("a node of this index"), *node);

        // The same file, read again with the same text.
        assert_eq!(FileNodes::new(&a, source).resolve(&handle), Ok(&node));
        // Another file with the same text.
        assert_eq!(
            FileNodes::new(&b, source).resolve(&handle),
            Err(HandleError::OtherFile)
        );
        // The same file after a change that keeps every node where it was.
        assert_eq!(
            FileNodes::new(&a, "fn f() { h() }").resolve(&handle),
            Err(HandleError::Stale)
        );
    }
}
