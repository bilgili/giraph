//! Model selection, fingerprint, and embed text (add-embedding-store D9,
//! D10, D12, D14).
//!
//! The pure parts build without the feature `embed`. With it, [`Embedder`]
//! loads a built-in `fastembed` model from the bytes that it hashes, so
//! `model_fp` covers the model and tokenizer files as loaded.

use std::path::Path;

use crate::graph::model::Node;

pub const DEFAULT_MODEL: &str = "jinaai/jina-embeddings-v2-base-code";
pub const MODEL_ENV: &str = "GIRAPH_EMBED_MODEL";
pub const MODEL_KEY: &str = "giraph.embedModel";
pub const MAX_TOKENS_ENV: &str = "GIRAPH_EMBED_MAX_TOKENS";
pub const MAX_TOKENS_KEY: &str = "giraph.embedMaxTokens";
/// The default token limit; the embedder passes the limit to `fastembed` as
/// `max_length`, and it is an input of `model_fp` (D9, embed-memory-budget D7).
pub const DEFAULT_MAX_TOKENS: usize = 1536;
/// Version of the embed text template of [`embed_text`] (D10).
pub const TEMPLATE_VERSION: u32 = 1;
/// The `fastembed` version, which fixes pooling and normalization (D9).
/// Cargo.toml pins the crate to this exact version. A bump also bumps the
/// `ort` pin and repeats the one-model-call memory measurement of
/// fix-embed-token-batching (one text of 2048 tokens under `time -l`).
pub const FASTEMBED_VERSION: &str = "7.5.0";

/// Padded tokens per model call, one ONNX run (fix-embed-token-batching
/// D2). A model call of `n` texts padded to `L` tokens has attention scores
/// of `n × 12 heads × L × L × 4 bytes` per buffer with the default model;
/// with `n × L <= TOKEN_BUDGET` that is at most `TOKEN_BUDGET × L × 48`
/// bytes, 201 MB at `L = 2048`. Measured with the default model (fp32,
/// `ReshapeFusion` off): one text of 2048 tokens peaks at 1.4 GB above the
/// loaded model; four of them peak at 2.05 GB and take longer than four runs
/// of one. So the longest texts run alone, and a bigger budget buys nothing.
/// The default token limit fits one model call; a text over the budget,
/// under a larger limit that the user sets, runs alone ([`pack`]).
pub const TOKEN_BUDGET: usize = 2048;
const _: () = assert!(DEFAULT_MAX_TOKENS <= TOKEN_BUDGET);
/// Texts per model call at most, whatever the padded length (D2). Eight
/// texts of about 1000 tokens peak at 0.7 GB above the loaded model; more
/// texts per run gain little time and cost memory.
pub const MAX_BATCH: usize = 8;

/// The model name: the command option, else the environment variable, else
/// the git config key, else the default (MCP D6 order, D12).
pub fn select<'a>(flag: Option<&'a str>, env: Option<&'a str>, git_config: Option<&'a str>) -> &'a str {
    flag.or(env).or(git_config).unwrap_or(DEFAULT_MODEL)
}

/// [`select`] over `flag`, `GIRAPH_EMBED_MODEL`, and `giraph.embedModel`
/// of the source common config. Repository content (`.giraph.toml`) is
/// never an input, so a branch switch cannot change the model (finding E4).
pub fn resolve(source: &Path, flag: Option<&str>) -> crate::repo::Result<String> {
    let env = std::env::var(MODEL_ENV).ok().filter(|s| !s.is_empty());
    let git = match flag.or(env.as_deref()) {
        Some(_) => None,
        None => super::source_config(source, MODEL_KEY)?,
    };
    Ok(select(flag, env.as_deref(), git.as_deref()).to_owned())
}

pub const MAX_MEMORY_ENV: &str = "GIRAPH_EMBED_MAX_MEMORY";
pub const MAX_MEMORY_KEY: &str = "giraph.embedMaxMemory";
/// The default memory budget of one model call (embed-memory-budget D2).
pub const DEFAULT_MAX_MEMORY: u64 = 8 << 30;

/// `<n>[k|m|g|t][i][b]`, any case, in powers of 1024 (embed-memory-budget D2).
pub fn parse_size(s: &str) -> Result<u64, String> {
    let bad = || format!("bad memory size {s:?}: use for example 8g or 512m");
    let t = s.trim().to_ascii_lowercase();
    let (num, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len()));
    let unit = unit.trim_start();
    let unit = unit.strip_suffix('b').unwrap_or(unit);
    let shift = match unit.strip_suffix('i').unwrap_or(unit) {
        "" if !unit.ends_with('i') => 0,
        "k" => 10,
        "m" => 20,
        "g" => 30,
        "t" => 40,
        _ => return Err(bad()),
    };
    num.parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(1 << shift))
        .filter(|n| *n > 0)
        .ok_or_else(bad)
}

/// The memory budget: `flag`, else `GIRAPH_EMBED_MAX_MEMORY`, else
/// `giraph.embedMaxMemory` of the source common config, else
/// [`DEFAULT_MAX_MEMORY`] (MCP D6 order, embed-memory-budget D2).
pub fn resolve_max_memory(source: &Path, flag: Option<&str>) -> Result<u64, String> {
    let env = std::env::var(MAX_MEMORY_ENV).ok().filter(|s| !s.is_empty());
    let git = match flag.or(env.as_deref()) {
        Some(_) => None,
        None => super::source_config(source, MAX_MEMORY_KEY).map_err(|e| e.to_string())?,
    };
    flag.or(env.as_deref())
        .or(git.as_deref())
        .map_or(Ok(DEFAULT_MAX_MEMORY), parse_size)
}

/// A positive token count (embed-memory-budget D7).
pub fn parse_tokens(s: &str) -> Result<usize, String> {
    s.trim()
        .parse::<usize>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("bad token limit {s:?}: use a positive integer, for example 1536"))
}

/// [`resolve_max_memory`] for the token limit: `flag`, else
/// `GIRAPH_EMBED_MAX_TOKENS`, else `giraph.embedMaxTokens`, else
/// [`DEFAULT_MAX_TOKENS`].
pub fn resolve_max_tokens(source: &Path, flag: Option<&str>) -> Result<usize, String> {
    let env = std::env::var(MAX_TOKENS_ENV).ok().filter(|s| !s.is_empty());
    let git = match flag.or(env.as_deref()) {
        Some(_) => None,
        None => super::source_config(source, MAX_TOKENS_KEY).map_err(|e| e.to_string())?,
    };
    flag.or(env.as_deref())
        .or(git.as_deref())
        .map_or(Ok(DEFAULT_MAX_TOKENS), parse_tokens)
}

pub const PRECISION_ENV: &str = "GIRAPH_EMBED_PRECISION";
pub const PRECISION_KEY: &str = "giraph.embedPrecision";

/// The number format of the model file (embed-memory-budget D8). Each one is
/// a separate ONNX file of the model repository, so its bytes, and so
/// `model_fp`, differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precision {
    /// The file of the `fastembed` model list.
    Fp32,
    /// `model_fp16.onnx` beside it.
    Fp16,
    /// `model_quantized.onnx` beside it: dynamic quantization (D6).
    Int8,
}

impl Precision {
    pub fn parse(s: &str) -> Result<Precision, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "fp32" => Ok(Precision::Fp32),
            "fp16" => Ok(Precision::Fp16),
            "int8" => Ok(Precision::Int8),
            _ => Err(format!("bad precision {s:?}: use fp32, fp16, or int8")),
        }
    }

    /// The ONNX file of this precision, beside `listed`, the file of the
    /// `fastembed` model list.
    pub fn file(self, listed: &str) -> String {
        let name = match self {
            Precision::Fp32 => return listed.to_owned(),
            Precision::Fp16 => "model_fp16.onnx",
            Precision::Int8 => "model_quantized.onnx",
        };
        match listed.rsplit_once('/') {
            Some((dir, _)) => format!("{dir}/{name}"),
            None => name.to_owned(),
        }
    }
}

/// The default precision: fp16 for the default model, whose fp16 file was
/// measured, else fp32 (D8). It depends on the name only, never on the
/// network or the cache, so every process derives the same `model_fp`.
pub fn default_precision(name: &str) -> Precision {
    if name == DEFAULT_MODEL {
        Precision::Fp16
    } else {
        Precision::Fp32
    }
}

/// The precision: `flag`, else `GIRAPH_EMBED_PRECISION`, else
/// `giraph.embedPrecision`, else `None`: [`default_precision`] (D8).
pub fn resolve_precision(source: &Path, flag: Option<&str>) -> Result<Option<Precision>, String> {
    let env = std::env::var(PRECISION_ENV).ok().filter(|s| !s.is_empty());
    let git = match flag.or(env.as_deref()) {
        Some(_) => None,
        None => super::source_config(source, PRECISION_KEY).map_err(|e| e.to_string())?,
    };
    flag.or(env.as_deref())
        .or(git.as_deref())
        .map(Precision::parse)
        .transpose()
}

/// The command options of the model settings; `None` falls through to the
/// environment, the git config, and the default.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flags<'a> {
    pub model: Option<&'a str>,
    pub max_memory: Option<&'a str>,
    pub max_tokens: Option<&'a str>,
    pub precision: Option<&'a str>,
}

/// The resolved model settings that [`load`] takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub name: String,
    pub max_memory: u64,
    pub max_tokens: usize,
    pub precision: Precision,
}

impl Settings {
    /// Every setting of the model from `flags` and the source common config.
    pub fn resolve(source: &Path, flags: Flags<'_>) -> Result<Settings, String> {
        let name = resolve(source, flags.model).map_err(|e| e.to_string())?;
        Ok(Settings {
            max_memory: resolve_max_memory(source, flags.max_memory)?,
            max_tokens: resolve_max_tokens(source, flags.max_tokens)?,
            precision: resolve_precision(source, flags.precision)?.unwrap_or_else(|| default_precision(&name)),
            name,
        })
    }
}

/// The shape of a model that sets the working memory of a model call
/// (embed-memory-budget D3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arch {
    pub layers: u64,
    pub heads: u64,
    pub hidden: u64,
    /// Bytes per square token per head per layer.
    pub attn: u64,
    /// Bytes per token per hidden unit per layer.
    pub lin: u64,
}

impl Arch {
    /// From the `config.json` of the model; an absent field falls back to 12
    /// layers, `dims` as the hidden size, and `hidden / 64` heads. The
    /// constants of the fp16 file are much smaller: its export fuses the
    /// attention (D8).
    // ponytail: constants set above every row measured on
    // jina-embeddings-v2-base-code, ONNX Runtime CPU; the budget is the knob.
    // The fp32 rows were measured with `ReshapeFusion` on; with it off
    // (fix-embed-token-batching D3) the estimate is an upper bound, about 12x
    // at 2048 tokens. Recalibrate when fp16 and int8 are measured with it off.
    pub fn from_config(config: &[u8], dims: usize, precision: Precision) -> Arch {
        let v: serde_json::Value = serde_json::from_slice(config).unwrap_or_default();
        let field = |k: &str| v[k].as_u64().filter(|n| *n > 0);
        let hidden = field("hidden_size").unwrap_or(dims as u64).max(1);
        Arch {
            layers: field("num_hidden_layers").unwrap_or(12),
            heads: field("num_attention_heads").unwrap_or((hidden / 64).max(1)),
            hidden,
            attn: if precision == Precision::Fp16 { 1 } else { 28 },
            lin: if precision == Precision::Fp16 { 10 } else { 256 },
        }
    }

    /// The estimated bytes of one text padded to `tokens` in a model call.
    pub fn cost(&self, tokens: usize) -> u64 {
        let l = tokens as u64;
        self.layers * l * (self.attn * self.heads * l + self.lin * self.hidden)
    }
}

/// Splits texts of the token counts `lens` into groups of indices, one model
/// call each (embed-memory-budget D1). The texts go in ascending token count,
/// so a group holds texts of similar length. A group of `n` texts whose
/// longest has `l` tokens costs `n * cost(l)`, as the model pads each text to
/// the longest; a group grows while that stays at or below `cap`, while it
/// holds at most [`MAX_BATCH`] texts, and while `n * l` stays at or below
/// [`TOKEN_BUDGET`] (fix-embed-token-batching D2). A text over a bound on its
/// own gets a group of its own (D4).
pub fn pack(lens: &[usize], cap: u64, cost: impl Fn(usize) -> u64) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..lens.len()).collect();
    order.sort_by_key(|&i| lens[i]);
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in order {
        match groups.last_mut() {
            Some(g)
                if g.len() < MAX_BATCH
                    && (g.len() + 1).saturating_mul(lens[i].max(1)) <= TOKEN_BUDGET
                    && (g.len() as u64 + 1).saturating_mul(cost(lens[i])) <= cap =>
            {
                g.push(i)
            }
            _ => groups.push(vec![i]),
        }
    }
    groups
}

/// Writes the vectors of one [`pack`] group, in group order, to the input
/// positions of its texts.
pub fn place<T>(out: &mut [T], group: Vec<usize>, vecs: Vec<T>) -> Result<(), String> {
    if vecs.len() != group.len() {
        return Err("the model returned a wrong number of vectors".into());
    }
    for (i, v) in group.into_iter().zip(vecs) {
        out[i] = v;
    }
    Ok(())
}

fn lp(h: &mut blake3::Hasher, field: &[u8]) {
    h.update(&(field.len() as u64).to_le_bytes());
    h.update(field);
}

/// `model_fp` (D9): blake3 over length-prefixed fields, 64 lowercase hex.
/// `files` is the blake3 hash of the model and tokenizer files as loaded.
pub fn model_fp(
    name: &str,
    fastembed: &str,
    files: &[u8; 32],
    max_tokens: usize,
    dims: usize,
    template: u32,
) -> String {
    let mut h = blake3::Hasher::new();
    for f in [
        name.as_bytes(),
        fastembed.as_bytes(),
        files,
        &(max_tokens as u64).to_le_bytes(),
        &(dims as u64).to_le_bytes(),
        &template.to_le_bytes(),
    ] {
        lp(&mut h, f);
    }
    h.finalize().to_hex().to_string()
}

/// `"{kind} {qn}\n{sig}\n{body}"` (D10): `body` is lines `span[0]` to
/// `span[1]` (1-based) of the source blob, without the last newline.
pub fn embed_text(n: &Node, blob: &[u8]) -> String {
    let [first, last] = n.span;
    let lines: Vec<&[u8]> = blob
        .split(|b| *b == b'\n')
        .skip(first.saturating_sub(1) as usize)
        .take((last + 1).saturating_sub(first) as usize)
        .collect();
    format!(
        "{} {}\n{}\n{}",
        n.kind.as_str(),
        n.qn,
        n.sig,
        String::from_utf8_lossy(&lines.join(&b'\n'))
    )
}

/// A model as the embed step and search use it (D14). `embed` takes any
/// number of texts and returns one vector per text, in input order; the
/// model owns its batching (fix-embed-token-batching D1).
pub trait TextEmbed {
    fn fp(&self) -> &str;
    fn dims(&self) -> u32;
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String>;
}

/// The test model `test:<dims>` (feature `test-seams`, design note I4): a
/// bag of words, each word hashed into one of `dims` buckets.
pub struct TestModel {
    dims: u32,
    fp: String,
}

impl TestModel {
    pub fn new(name: &str, max_tokens: usize) -> Option<TestModel> {
        let dims: u32 = name.strip_prefix("test:")?.parse().ok().filter(|d| *d > 0)?;
        let files = *blake3::hash(name.as_bytes()).as_bytes();
        let fp = model_fp(
            name,
            FASTEMBED_VERSION,
            &files,
            max_tokens,
            dims as usize,
            TEMPLATE_VERSION,
        );
        Some(TestModel { dims, fp })
    }
}

impl TextEmbed for TestModel {
    fn fp(&self) -> &str {
        &self.fp
    }
    fn dims(&self) -> u32 {
        self.dims
    }
    fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        Ok(texts
            .iter()
            .map(|t| {
                let mut v = vec![1e-3f32; self.dims as usize];
                for w in t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
                    let h = blake3::hash(w.as_bytes()).as_bytes()[..8]
                        .try_into()
                        .map(u64::from_le_bytes);
                    v[(h.unwrap_or(0) % u64::from(self.dims)) as usize] += 1.0;
                }
                v
            })
            .collect())
    }
}

/// Loads the model `name`: `test:<dims>` with the feature `test-seams`,
/// else a built-in `fastembed` model (feature `embed`) whose model calls
/// stay within the memory budget (embed-memory-budget D1).
pub fn load(s: &Settings) -> Result<Box<dyn TextEmbed + Send>, String> {
    if cfg!(feature = "test-seams")
        && let Some(m) = TestModel::new(&s.name, s.max_tokens)
    {
        return Ok(Box::new(m));
    }
    #[cfg(feature = "embed")]
    return Ok(Box::new(Embedder::load(s)?));
    #[cfg(not(feature = "embed"))]
    {
        let _ = s;
        Err("embedding support not built".into())
    }
}

#[cfg(feature = "embed")]
pub use loader::Embedder;

#[cfg(feature = "embed")]
mod loader {
    use fastembed::{
        InitOptionsUserDefined, QuantizationMode, TextEmbedding, TokenizerFiles, UserDefinedEmbeddingModel,
    };

    use super::{Arch, FASTEMBED_VERSION, Precision, Settings, TEMPLATE_VERSION, lp, model_fp, pack, place};

    /// A loaded model with its fingerprint and dimension count.
    pub struct Embedder {
        model: TextEmbedding,
        pub dims: usize,
        pub fp: String,
        arch: Arch,
        /// The budget of one model call: the memory budget less the peak of
        /// the process after the load (embed-memory-budget D2).
        call_budget: u64,
        /// Dynamic quantization ranges over the whole call, so each text
        /// gets a call of its own (D6).
        dynamic: bool,
    }

    /// The peak memory of this process, in bytes. On macOS `ru_maxrss` leaves
    /// out compressed pages, so it reads low; the lifetime peak footprint
    /// counts them.
    #[cfg(target_os = "macos")]
    fn peak_rss() -> u64 {
        // SAFETY: `proc_pid_rusage` writes a `rusage_info_v4` into the zeroed
        // struct it gets.
        let mut u: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
        let rc = unsafe {
            libc::proc_pid_rusage(
                libc::getpid(),
                libc::RUSAGE_INFO_V4,
                (&raw mut u).cast::<libc::rusage_info_t>(),
            )
        };
        if rc == 0 { u.ri_lifetime_max_phys_footprint } else { 0 }
    }

    /// The peak resident memory of this process, in bytes.
    #[cfg(not(target_os = "macos"))]
    fn peak_rss() -> u64 {
        // SAFETY: `getrusage` writes into the zeroed struct it gets.
        let mut u: libc::rusage = unsafe { std::mem::zeroed() };
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
        u.ru_maxrss.max(0) as u64 * 1024
    }

    /// Reads `file` of the model repository (download on first use, then the
    /// Hugging Face cache) and adds its name and bytes to `files`.
    fn read(repo: &hf_hub::api::sync::ApiRepo, files: &mut blake3::Hasher, file: &str) -> Result<Vec<u8>, String> {
        let path = repo.get(file).map_err(|e| format!("model file {file}: {e}"))?;
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        lp(files, file.as_bytes());
        lp(files, &bytes);
        Ok(bytes)
    }

    impl Embedder {
        /// Loads `name`, which must be in the built-in list of `fastembed`
        /// (D12). An unknown name fails before any download. Some names have
        /// several variants (for example a quantized one) in a list of
        /// hash-map order; the first `model_file` in byte order wins, so every
        /// process picks the same files.
        pub fn load(s: &Settings) -> Result<Embedder, String> {
            let (name, max_memory, max_tokens) = (s.name.as_str(), s.max_memory, s.max_tokens);
            let info = TextEmbedding::list_supported_models()
                .into_iter()
                .filter(|m| m.model_code == name)
                .min_by(|a, b| a.model_file.cmp(&b.model_file))
                .ok_or_else(|| format!("unknown embedding model {name:?}: not in the fastembed built-in list"))?;
            let repo = hf_hub::api::sync::ApiBuilder::from_env()
                .with_progress(false)
                .build()
                .map_err(|e| e.to_string())?
                .model(info.model_code.clone());
            let mut files = blake3::Hasher::new();
            // A file with external data has no variant beside it (D8).
            let precision = s.precision;
            if precision != Precision::Fp32 && !info.additional_files.is_empty() {
                return Err(format!(
                    "{name} keeps its weights in external data; use --precision fp32"
                ));
            }
            let onnx = read(&repo, &mut files, &precision.file(&info.model_file))?;
            let mut extra = Vec::new();
            for f in &info.additional_files {
                let base = f.rsplit('/').next().unwrap_or(f).to_owned();
                extra.push((base, read(&repo, &mut files, f)?));
            }
            // The read order is the hash order of `model_fp`: keep it.
            let tokenizer_file = read(&repo, &mut files, "tokenizer.json")?;
            let config = read(&repo, &mut files, "config.json")?;
            let arch = Arch::from_config(&config, info.dim, precision);
            let tokenizer = TokenizerFiles {
                tokenizer_file,
                config_file: config,
                special_tokens_map_file: read(&repo, &mut files, "special_tokens_map.json")?,
                tokenizer_config_file: read(&repo, &mut files, "tokenizer_config.json")?,
            };
            let quantization = TextEmbedding::get_quantization_mode(&info.model);
            let mut m = UserDefinedEmbeddingModel::new(onnx, tokenizer).with_quantization(quantization);
            if let Some(p) = TextEmbedding::get_default_pooling_method(&info.model) {
                m = m.with_pooling(p);
            }
            for (base, bytes) in extra {
                m = m.with_external_initializer(base, bytes);
            }
            m.output_key = info.output_key.clone();
            // fix-embed-token-batching D3: the `ReshapeFusion` graph optimizer
            // of the bundled ONNX Runtime build makes one run of this model
            // need about 4 KB per token pair (17 GB at 2048 tokens in fp32);
            // without it a run needs about 1 GB. No memory arena: the arena
            // grows by doubling and never shrinks, so the process would keep
            // the peak of every run. Neither option is an input of `model_fp`.
            let options = InitOptionsUserDefined::new()
                .with_max_length(max_tokens)
                .with_session_config("optimization.disable_specified_optimizers", "ReshapeFusion")
                .with_execution_providers(vec![ort::ep::CPU::default().with_arena_allocator(false).build()]);
            let model = TextEmbedding::try_new_from_user_defined(m, options).map_err(|e| e.to_string())?;
            let fp = model_fp(
                name,
                FASTEMBED_VERSION,
                files.finalize().as_bytes(),
                max_tokens,
                info.dim,
                TEMPLATE_VERSION,
            );
            Ok(Embedder {
                model,
                dims: info.dim,
                fp,
                arch,
                call_budget: max_memory.saturating_sub(peak_rss()),
                dynamic: quantization == QuantizationMode::Dynamic || precision == Precision::Int8,
            })
        }
    }

    impl super::TextEmbed for Embedder {
        fn fp(&self) -> &str {
            &self.fp
        }
        fn dims(&self) -> u32 {
            self.dims as u32
        }
        /// One model call (one ONNX run) per group of [`pack`]; the vectors go
        /// back to input order. The tokenizer pads to the longest text of a
        /// model call, so `encode` of one text gives its unpadded count after
        /// the truncation (embed-memory-budget D1).
        fn embed(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
            let lens = texts
                .iter()
                .map(|t| self.model.tokenizer.encode(t.as_str(), true).map(|e| e.len()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            let cost = |l| self.arch.cost(l);
            let cap = if self.dynamic { 0 } else { self.call_budget };
            let over = lens.iter().filter(|l| cost(**l) > self.call_budget).count();
            if over > 0 {
                eprintln!(
                    "giraph embed: {over} texts whose estimated cost is over the memory budget ({} MiB after the model) run alone",
                    self.call_budget >> 20
                );
            }
            let mut out = vec![Vec::new(); texts.len()];
            for g in pack(&lens, cap, cost) {
                let batch: Vec<&str> = g.iter().map(|&i| texts[i].as_str()).collect();
                let vecs = self.model.embed(&batch, Some(batch.len())).map_err(|e| e.to_string())?;
                place(&mut out, g, vecs)?;
            }
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use gg_extract::{Kind, NodeKey};

    use super::*;

    #[test]
    fn select_order() {
        assert_eq!(select(Some("a"), Some("b"), Some("c")), "a");
        assert_eq!(select(None, Some("b"), Some("c")), "b");
        assert_eq!(select(None, None, Some("c")), "c");
        assert_eq!(select(None, None, None), DEFAULT_MODEL);
    }

    #[test]
    fn parse_size_units() {
        assert_eq!(parse_size("8g"), Ok(8 << 30));
        assert_eq!(parse_size("8GB"), Ok(8 << 30));
        assert_eq!(parse_size(" 8 GiB "), Ok(8 << 30));
        assert_eq!(parse_size("512m"), Ok(512 << 20));
        assert_eq!(parse_size("1024"), Ok(1024));
        assert_eq!(parse_size("1kb"), Ok(1024));
        for bad in ["", "0", "lots", "8x", "g", "8i", "-1g", "1.5g", "99999999999t"] {
            assert!(parse_size(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn parse_tokens_needs_a_positive_integer() {
        assert_eq!(parse_tokens(" 1536 "), Ok(1536));
        for bad in ["", "0", "-1", "1.5k", "lots"] {
            assert!(parse_tokens(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn token_limit_is_in_the_test_model_fp() {
        let a = TestModel::new("test:8", 1536).unwrap();
        let b = TestModel::new("test:8", 1024).unwrap();
        assert_ne!(a.fp(), b.fp());
    }

    #[test]
    fn default_precision_depends_on_the_name_only() {
        assert_eq!(default_precision(DEFAULT_MODEL), Precision::Fp16);
        assert_eq!(default_precision("BAAI/bge-small-en-v1.5"), Precision::Fp32);
    }

    #[test]
    fn precision_files_sit_beside_the_listed_file() {
        assert_eq!(Precision::Fp32.file("onnx/model.onnx"), "onnx/model.onnx");
        assert_eq!(Precision::Fp16.file("onnx/model.onnx"), "onnx/model_fp16.onnx");
        assert_eq!(Precision::Int8.file("model.onnx"), "model_quantized.onnx");
        assert_eq!(Precision::parse(" FP16 "), Ok(Precision::Fp16));
        assert!(Precision::parse("fp8").is_err());
    }

    #[test]
    fn arch_reads_config_and_falls_back() {
        let jina = br#"{"hidden_size":768,"num_attention_heads":12,"num_hidden_layers":12}"#;
        let a = Arch::from_config(jina, 768, Precision::Fp32);
        assert_eq!((a.layers, a.heads, a.hidden), (12, 12, 768));
        // At or above each measured peak footprint above the load, in MiB:
        // (texts, tokens, peak).
        for (n, l, mib) in [
            (1, 512, 1044),
            (1, 1024, 4594),
            (1, 1200, 6299),
            (1, 2048, 16720),
            (8, 512, 12345),
            (81, 50, 9590),
        ] {
            assert!(n * a.cost(l) >= mib << 20, "{n} x {l}: {} MiB", (n * a.cost(l)) >> 20);
        }
        let h = Arch::from_config(jina, 768, Precision::Fp16);
        for (n, l, mib) in [(1, 1536, 359), (8, 1536, 2672), (32, 1024, 5313), (256, 50, 1036)] {
            assert!(
                n * h.cost(l) >= mib << 20,
                "fp16 {n} x {l}: {} MiB",
                (n * h.cost(l)) >> 20
            );
        }
        let f = Arch::from_config(b"not json", 384, Precision::Fp32);
        assert_eq!((f.layers, f.heads, f.hidden), (12, 6, 384));
    }

    #[test]
    fn pack_keeps_each_group_under_the_cap() {
        let cost = |l: usize| (l * l) as u64;
        // Lengths under the token budget, so the cap is the bound here.
        let lens = [200, 10, 200, 12, 50, 11, 9, 200];
        let cap = 3 * 200 * 200;
        let groups = pack(&lens, cap, cost);
        let mut seen = groups.concat();
        seen.sort();
        assert_eq!(seen, (0..lens.len()).collect::<Vec<_>>());
        for g in &groups {
            let max = g.iter().map(|&i| lens[i]).max().unwrap();
            assert!(g.len() as u64 * cost(max) <= cap, "{g:?}");
        }
        // Short texts share a group in ascending order; long ones stay apart.
        assert_eq!(groups, [vec![6, 1, 5, 3, 4], vec![0, 2, 7]]);
        // Dynamic quantization passes a cap of 0: each text runs alone (D6).
        assert_eq!(pack(&[10, 10, 10], 0, cost), [vec![0], vec![1], vec![2]]);
        // A text over the cap on its own still gets a group.
        assert_eq!(pack(&[100, 1], 50, cost), [vec![1], vec![0]]);
        assert!(pack(&[], 1, cost).is_empty());
    }

    #[test]
    fn place_puts_vectors_back_in_input_order() {
        let lens = [200, 10, 200, 12, 50, 11, 9, 200];
        let mut out = vec![usize::MAX; lens.len()];
        // The groups of `pack` are out of input order; each vector names its text.
        for g in pack(&lens, 3 * 200 * 200, |l| (l * l) as u64) {
            let vecs = g.iter().map(|&i| i * 10).collect();
            place(&mut out, g, vecs).unwrap();
        }
        assert_eq!(out, (0..lens.len()).map(|i| i * 10).collect::<Vec<_>>());
        assert!(place(&mut out, vec![0, 1], vec![7]).is_err());
    }

    proptest::proptest! {
        #[test]
        fn pack_is_a_partition_under_the_cap(lens in proptest::collection::vec(1usize..3000, 0..200), cap in 1u64..40_000_000) {
            let cost = |l: usize| (l * l) as u64;
            let groups = pack(&lens, cap, cost);
            let mut seen = groups.concat();
            seen.sort();
            proptest::prop_assert_eq!(seen, (0..lens.len()).collect::<Vec<_>>());
            let mut prev = 0;
            for g in &groups {
                let max = g.iter().map(|&i| lens[i]).max().unwrap();
                proptest::prop_assert!(g.len() == 1 || g.len() as u64 * cost(max) <= cap);
                // Both bounds hold together (fix-embed-token-batching D2).
                proptest::prop_assert!(g.len() == 1 || (g.len() <= MAX_BATCH && g.len() * max <= TOKEN_BUDGET));
                proptest::prop_assert!(g.windows(2).all(|w| lens[w[0]] <= lens[w[1]]));
                proptest::prop_assert!(lens[g[0]] >= prev);
                prev = max;
            }
        }
    }

    #[test]
    fn model_fp_changes_on_each_input() {
        let f = [7u8; 32];
        let base = model_fp("m", "7.5.0", &f, DEFAULT_MAX_TOKENS, 768, TEMPLATE_VERSION);
        assert_eq!(base.len(), 64);
        assert!(base.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        assert_eq!(
            base,
            model_fp("m", "7.5.0", &f, DEFAULT_MAX_TOKENS, 768, TEMPLATE_VERSION)
        );
        for other in [
            model_fp("n", "7.5.0", &f, DEFAULT_MAX_TOKENS, 768, TEMPLATE_VERSION),
            model_fp("m", "7.5.1", &f, DEFAULT_MAX_TOKENS, 768, TEMPLATE_VERSION),
            model_fp("m", "7.5.0", &[8u8; 32], DEFAULT_MAX_TOKENS, 768, TEMPLATE_VERSION),
            model_fp("m", "7.5.0", &f, 512, 768, TEMPLATE_VERSION),
            model_fp("m", "7.5.0", &f, DEFAULT_MAX_TOKENS, 384, TEMPLATE_VERSION),
            model_fp("m", "7.5.0", &f, DEFAULT_MAX_TOKENS, 768, 2),
            // Field boundaries: moving a byte between fields changes the hash.
            model_fp("m7", ".5.0", &f, DEFAULT_MAX_TOKENS, 768, TEMPLATE_VERSION),
        ] {
            assert_ne!(base, other);
        }
    }

    /// fix-embed-token-batching D2: no model call over the token budget or
    /// over `MAX_BATCH`, every text in exactly one model call, with the
    /// memory cap out of the way.
    #[test]
    fn plan_bounds_every_batch_by_the_token_budget() {
        let plan = |lens: &[usize]| pack(lens, u64::MAX, |_| 0);
        let cases: Vec<Vec<usize>> = vec![
            vec![],
            vec![1],
            vec![2048; 9],
            vec![129, 128, 2048, 0, 1024, 1025, 3, 513],
            (0..3000).map(|i| (i * 37) % (TOKEN_BUDGET + 1)).collect(),
        ];
        for lens in cases {
            let plan = plan(&lens);
            let mut seen = vec![0usize; lens.len()];
            for b in &plan {
                assert!(!b.is_empty() && b.len() <= MAX_BATCH, "{b:?}");
                let longest = b.iter().map(|i| lens[*i]).max().unwrap();
                assert!(b.len() * longest <= TOKEN_BUDGET, "{b:?} pads to {longest}");
                for &i in b {
                    seen[i] += 1;
                }
            }
            assert!(seen.iter().all(|c| *c == 1), "{seen:?}");
        }
        // Nine long texts: one per batch; nine of 1024: two per batch; nine
        // short ones: one batch of MAX_BATCH and one of the rest.
        let long = plan(&[2048; 9]);
        assert_eq!(long.iter().map(Vec::len).collect::<Vec<_>>(), [1; 9]);
        let half = plan(&[1024; 9]);
        assert_eq!(half.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2, 2, 1]);
        let short = plan(&[10; 9]);
        assert_eq!(
            short.iter().map(Vec::len).collect::<Vec<_>>(),
            [MAX_BATCH, 9 - MAX_BATCH]
        );
        // Sorted: the long text does not pad the short ones.
        assert_eq!(plan(&[2048, 5, 5]), [vec![1, 2], vec![0]]);
    }

    #[test]
    fn embed_text_matches_the_template() {
        let n = Node::new(
            NodeKey::new(Kind::Function, "a.py", "a.f", "(x)"),
            "f".into(),
            "Function".into(),
            [2, 3],
            [0; 16],
            true,
        );
        let blob = b"import os\ndef f(x):\n    return x\n\ndef g():\n";
        assert_eq!(embed_text(&n, blob), "Function a.f\n(x)\ndef f(x):\n    return x");
    }

    #[cfg(feature = "embed")]
    #[test]
    fn unknown_model_fails_before_a_download() {
        let s = Settings {
            name: "nobody/no-such-model".into(),
            max_memory: DEFAULT_MAX_MEMORY,
            max_tokens: DEFAULT_MAX_TOKENS,
            precision: Precision::Fp32,
        };
        let e = Embedder::load(&s).err().unwrap();
        assert!(e.contains("not in the fastembed built-in list"), "{e}");
    }
}
