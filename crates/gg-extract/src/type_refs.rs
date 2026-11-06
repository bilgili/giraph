//! The name accumulator of the `type_refs` hooks (`signature-type-edges` D4).
//! A hook walks the type positions of a def and pushes each name here; the
//! drop rules (type parameters, row keywords, the type-builtin list of the
//! language) and the "each name once" rule live in one place.

pub(crate) struct TypeNames {
    keywords: &'static [&'static str],
    builtins: &'static [&'static str],
    params: Vec<String>,
    out: Vec<String>,
}

impl TypeNames {
    pub(crate) fn new(keywords: &'static [&'static str], builtins: &'static [&'static str]) -> TypeNames {
        TypeNames {
            keywords,
            builtins,
            params: Vec::new(),
            out: Vec::new(),
        }
    }

    /// Declares a type parameter in scope: its name is dropped.
    pub(crate) fn param(&mut self, name: String) {
        self.params.push(name);
    }

    /// The scope depth of the type parameters, for [`TypeNames::reset`].
    pub(crate) fn mark(&self) -> usize {
        self.params.len()
    }

    /// Ends the scope of the type parameters declared after `mark`.
    pub(crate) fn reset(&mut self, mark: usize) {
        self.params.truncate(mark);
    }

    pub(crate) fn is_param(&self, name: &str) -> bool {
        self.params.iter().any(|p| p == name)
    }

    /// Keeps `name` unless a drop rule applies; a dotted name is matched
    /// against the lists by its last segment.
    pub(crate) fn push(&mut self, name: String) {
        let last = name.rsplit('.').next().unwrap_or(&name);
        if name.is_empty()
            || self.is_param(&name)
            || self.keywords.contains(&last)
            || self.builtins.contains(&last)
            || self.out.contains(&name)
        {
            return;
        }
        self.out.push(name);
    }

    pub(crate) fn finish(self) -> Vec<String> {
        self.out
    }
}
