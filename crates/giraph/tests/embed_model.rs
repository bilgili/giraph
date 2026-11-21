//! add-embedding-store task 2.4: model selection (D12, finding E4).
#![cfg(unix)]

mod common;

use common::{Env, write};
use giraph::embed::config::{VectorUrl, vector_url};
use giraph::embed::model::{DEFAULT_MODEL, resolve};

#[test]
fn model_comes_from_the_option_or_the_common_config_never_the_tree() {
    // SAFETY: the only test in this binary; no other thread reads the env.
    unsafe {
        std::env::remove_var("GIRAPH_EMBED_MODEL");
        std::env::remove_var("GIRAPH_VECTOR_URL");
        std::env::set_var("GIRAPH_DATABASE_URL", "sqlite:/nowhere");
    }
    let e = Env::new();
    let src = e.bare_source();
    write(&src, "a.py", "def f():\n    return 1\n");
    e.commit_nohook(&src, "one");
    assert_eq!(resolve(&src, None).unwrap(), DEFAULT_MODEL);
    e.git(&src, &["config", "giraph.embedModel", "BAAI/bge-small-en-v1.5"]);
    assert_eq!(resolve(&src, None).unwrap(), "BAAI/bge-small-en-v1.5");
    assert_eq!(resolve(&src, Some("x/y")).unwrap(), "x/y");
    // A branch with another `.giraph.toml` does not change the model.
    e.git(&src, &["checkout", "-q", "-b", "other"]);
    write(&src, ".giraph.toml", "[embedding]\nmodel = \"evil/model\"\n");
    e.commit_nohook(&src, "toml");
    assert_eq!(resolve(&src, None).unwrap(), "BAAI/bge-small-en-v1.5");
    // A per-worktree config cannot set it either.
    e.git(&src, &["config", "extensions.worktreeConfig", "true"]);
    e.git(&src, &["config", "--worktree", "giraph.embedModel", "evil/model"]);
    assert_eq!(resolve(&src, None).unwrap(), "BAAI/bge-small-en-v1.5");
    // Vector URL: `GIRAPH_DATABASE_URL` has no effect; the git key does.
    assert_eq!(vector_url(&src, None).unwrap(), None);
    e.git(&src, &["config", "giraph.vectorUrl", "sqlite:/v.sqlite"]);
    assert_eq!(
        vector_url(&src, None).unwrap(),
        Some(VectorUrl::Sqlite {
            path: Some("/v.sqlite".into())
        })
    );
}
