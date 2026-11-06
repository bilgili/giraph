//! Helpers that several batch B7 languages share (codebase-memory-mcp @
//! d4980ad7570b, MIT): the shell `source` import walk. The generic walks
//! and import pushers live in the core (`helpers`, `imports`).

use crate::ExtractCtx;
use crate::helpers::{node_text, walk_all};
use crate::imports::{push_import, strip_quotes};

/// `parse_shell_source_imports` (extract_imports.c:2924): Bash and Zsh. A
/// `command` named `source` or `.` imports its argument; every other command
/// is a call.
pub(super) fn shell_source_imports(ctx: &mut ExtractCtx) {
    let mut found = Vec::new();
    walk_all(ctx.root, |node| {
        if node.kind() == "command"
            && let Some(name) = node.child_by_field_name("name")
        {
            let nm = node_text(name, ctx.src);
            if nm == "source" || nm == "." {
                let arg = node
                    .child_by_field_name("argument")
                    .or_else(|| node.child_by_field_name("arguments"));
                if let Some(arg) = arg {
                    let text = node_text(arg, ctx.src);
                    let path = strip_quotes(&text);
                    if !path.is_empty() {
                        found.push(path.to_owned());
                    }
                }
            }
        }
        false
    });
    for p in found {
        push_import(ctx, p);
    }
}
