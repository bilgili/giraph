//! Batch B9 language modules. One line per language; see `lang/mod.rs`.
//! `common` holds the helpers that several B9 languages share.

#[path = "b9_common.rs"]
#[allow(dead_code)] // a build with few `lang-*` features uses a part of it
mod common;

#[cfg(feature = "lang-capnp")]
#[path = "capnp.rs"]
mod capnp;
#[cfg(feature = "lang-csv")]
#[path = "csv.rs"]
mod csv;
#[cfg(feature = "lang-diff")]
#[path = "diff.rs"]
mod diff;
#[cfg(feature = "lang-dotenv")]
#[path = "dotenv.rs"]
mod dotenv;
#[cfg(feature = "lang-gitattributes")]
#[path = "gitattributes.rs"]
mod gitattributes;
#[cfg(feature = "lang-gitignore")]
#[path = "gitignore.rs"]
mod gitignore;
#[cfg(feature = "lang-graphql")]
#[path = "graphql.rs"]
mod graphql;
#[cfg(feature = "lang-hyprlang")]
#[path = "hyprlang.rs"]
mod hyprlang;
#[cfg(feature = "lang-ini")]
#[path = "ini.rs"]
mod ini;
#[cfg(feature = "lang-json")]
#[path = "json.rs"]
mod json;
#[cfg(feature = "lang-json5")]
#[path = "json5.rs"]
mod json5;
#[cfg(feature = "lang-jsonnet")]
#[path = "jsonnet.rs"]
mod jsonnet;
#[cfg(feature = "lang-kdl")]
#[path = "kdl.rs"]
mod kdl;
#[cfg(feature = "lang-pkl")]
#[path = "pkl.rs"]
mod pkl;
#[cfg(feature = "lang-prisma")]
#[path = "prisma.rs"]
mod prisma;
#[cfg(feature = "lang-properties")]
#[path = "properties.rs"]
mod properties;
#[cfg(feature = "lang-protobuf")]
#[path = "protobuf.rs"]
mod protobuf;
#[cfg(feature = "lang-requirements")]
#[path = "requirements.rs"]
mod requirements;
#[cfg(feature = "lang-ron")]
#[path = "ron.rs"]
mod ron;
#[cfg(feature = "lang-smithy")]
#[path = "smithy.rs"]
mod smithy;
#[cfg(feature = "lang-sshconfig")]
#[path = "sshconfig.rs"]
mod sshconfig;
#[cfg(feature = "lang-thrift")]
#[path = "thrift.rs"]
mod thrift;
#[cfg(feature = "lang-toml")]
#[path = "toml.rs"]
mod toml;
#[cfg(feature = "lang-wit")]
#[path = "wit.rs"]
mod wit;
#[cfg(feature = "lang-yaml")]
#[path = "yaml.rs"]
mod yaml;
