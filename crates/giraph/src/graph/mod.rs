//! Pure graph engine (design D1): model, delta codec, fold, diff, the full
//! build with `TreeView` (slice 2), and the incremental pieces (slice 8):
//! `affected`, `lineage`, `cache`; `changes` for the `commit_changes` tool;
//! `domain` for the tree domain and `.giraphignore`.

pub mod affected;
pub mod analysis;
pub mod build;
pub mod cache;
pub mod changes;
pub mod codec;
pub mod community;
pub mod diff;
pub mod domain;
pub mod fold;
pub mod lineage;
pub mod model;

pub use build::TreeView;

#[cfg(test)]
mod incremental_tests;
#[cfg(test)]
mod tests;
