//! The document domain (add-document-ingest D2). Pure over the blob map of
//! a committed tree, so a unit test needs no git.

use std::collections::BTreeMap;

/// The size limit of a document: larger blobs are skipped.
pub const DOC_MAX_BYTES: u64 = 8 << 20;

/// The first bytes of a Git LFS pointer blob.
const LFS_HEADER: &[u8] = b"version https://git-lfs.github.com/spec/v1";

/// One document of a tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub path: String,
    pub blob: String,
    pub media_type: &'static str,
}

/// The media type of `path` by its extension, without ASCII case.
pub fn media_type(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let (_, ext) = name.rsplit_once('.')?;
    Some(match ext.to_ascii_lowercase().as_str() {
        "md" | "markdown" => "text/markdown",
        "mdx" => "text/mdx",
        "rst" => "text/x-rst",
        "txt" => "text/plain",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// The documents of a tree, in path order. `blobs` holds only regular
/// blobs (`GitTree::open` applies the mode rule). The exclude predicate of
/// `add-index-exclude-file` goes in as a parameter at merge time; this is
/// its one call site of the rule.
pub fn documents(blobs: &BTreeMap<String, String>) -> Vec<Doc> {
    blobs
        .iter()
        .filter_map(|(path, blob)| {
            media_type(path).map(|media_type| Doc {
                path: path.clone(),
                blob: blob.clone(),
                media_type,
            })
        })
        .collect()
}

/// Whether `bytes` is a Git LFS pointer, not the document.
pub fn is_lfs_pointer(bytes: &[u8]) -> bool {
    bytes.starts_with(LFS_HEADER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extension_table_without_case() {
        for (p, t) in [
            ("a.md", "text/markdown"),
            ("d/b.MARKDOWN", "text/markdown"),
            ("x.mdx", "text/mdx"),
            ("x.rst", "text/x-rst"),
            ("x.TXT", "text/plain"),
            ("x.pdf", "application/pdf"),
            ("x.png", "image/png"),
            ("x.jpg", "image/jpeg"),
            ("x.JPEG", "image/jpeg"),
            ("x.svg", "image/svg+xml"),
        ] {
            assert_eq!(media_type(p), Some(t), "{p}");
        }
        for p in ["a.rs", "md", "a.md/b", "README", "x.gif", ".md.bak"] {
            assert_eq!(media_type(p), None, "{p}");
        }
    }

    #[test]
    fn documents_are_in_path_order_with_their_blob() {
        let blobs: BTreeMap<String, String> = [("z.md", "1"), ("a.rs", "2"), ("b/c.pdf", "3")]
            .into_iter()
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .collect();
        let d = documents(&blobs);
        assert_eq!(
            d.iter().map(|d| (d.path.as_str(), d.blob.as_str())).collect::<Vec<_>>(),
            [("b/c.pdf", "3"), ("z.md", "1")]
        );
    }

    #[test]
    fn lfs_pointer_header() {
        assert!(is_lfs_pointer(
            b"version https://git-lfs.github.com/spec/v1\noid sha256:ab\nsize 12\n"
        ));
        assert!(!is_lfs_pointer(b"# version https://git-lfs.github.com/spec/v1"));
        assert_eq!(DOC_MAX_BYTES, 8 * 1024 * 1024);
    }
}
