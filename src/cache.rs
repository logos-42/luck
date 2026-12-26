//! `lucky/` 构建包：内容寻址的增量编译缓存（Just Luck Build Cache）。
//!
//! 设计目标：
//! - 把编译产物（Luck-ASM 文本）落到一个可检查的目录 `lucky/`；
//! - 用内容哈希做缓存键：源文件（含相对 `import` 展开后的 AST 文本）+
//!   编译器版本 + 目标，任一变化都会命中新键；
//! - 缓存命中时只做产物校验（parse + verify_asm），跳过解析/展开/分析/
//!   优化/生成整条管线；
//! - 产物损坏（哈希对不上文本、验证失败）自动重编，绝不把坏产物当命中；
//! - 不依赖任何第三方 crate（SHA-256 为自带实现），与 `lucky/` 目录里的
//!   索引文件 `manifest.tsv` 一起构成最小的包结构。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::analyzer::analyze_or_error;
use crate::ast::{render_program, Stmt};
use crate::asm::{compile_program, parse_asm, render_asm, verify_asm};
use crate::optimizer;
use crate::LangError;

/// 默认构建目录名。
pub const DEFAULT_CACHE_DIR: &str = "lucky";
/// 产物目标（当前唯一产物是 Luck-ASM 文本）。
const TARGET: &str = "asm";
/// 索引文件名。
const MANIFEST_NAME: &str = "manifest.tsv";

/// 一次 `build` 的结果（供 CLI 与测试读取）。
#[derive(Clone, Debug)]
pub struct BuildOutcome {
    /// 源文件路径（入参原样）。
    pub source: String,
    /// 完整的缓存键哈希（十六进制）。
    pub hash: String,
    /// 产物文件的相对路径（相对构建目录），例如 `program-1a2b...lasm`。
    pub artifact: String,
    /// 是否命中缓存（命中时跳过编译管线）。
    pub cached: bool,
    /// 产物字节数。
    pub bytes: usize,
    /// 本次真正花在编译管线上的纳秒数（命中时为 0）。
    pub compile_ns: u128,
    /// 本次调用的总纳秒数（含解析源文件、哈希、校验）。
    pub total_ns: u128,
}

/// 缓存索引条目。
#[derive(Clone, Debug)]
struct Entry {
    hash: String,
    artifact: String,
    bytes: usize,
    compile_ns: u128,
}

/// 自带 SHA-256（FIPS 180-4），避免引入第三方 crate。
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

/// 内容指纹：版本 + 目标 + 解析后的完整程序文本（含已展开的相对 import）。
///
/// 注释、空白与格式差异不会改变指纹，因为它们也不改变产物；任何
/// 语句、字面量、模块结构或 import 内容的改动都会改变指纹。
pub fn program_fingerprint(program: &[Stmt]) -> String {
    let mut buf = String::new();
    buf.push_str("luck ");
    buf.push_str(env!("CARGO_PKG_VERSION"));
    buf.push('\n');
    buf.push_str(TARGET);
    buf.push('\n');
    buf.push_str(&render_program(program));
    sha256_hex(buf.as_bytes())
}

fn manifest_path(dir: &Path) -> PathBuf {
    dir.join(MANIFEST_NAME)
}

fn load_manifest(dir: &Path) -> BTreeMap<String, Entry> {
    let mut entries = BTreeMap::new();
    let Ok(text) = fs::read_to_string(manifest_path(dir)) else {
        return entries;
    };
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() != 5 {
            continue; // 索引行损坏：忽略该行，缓存视为未命中，绝不误用
        }
        let path = parts[0].replace("\\t", "\t").replace("\\n", "\n");
        let Ok(bytes) = parts[3].parse::<usize>() else {
            continue;
        };
        let Ok(compile_ns) = parts[4].parse::<u128>() else {
            continue;
        };
        entries.insert(
            path,
            Entry {
                hash: parts[1].to_string(),
                artifact: parts[2].to_string(),
                bytes,
                compile_ns,
            },
        );
    }
    entries
}

fn save_manifest(dir: &Path, entries: &BTreeMap<String, Entry>) -> Result<(), LangError> {
    let mut out = String::new();
    for (path, e) in entries {
        let p = path.replace('\t', "\\t").replace('\n', "\\n");
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            p, e.hash, e.artifact, e.bytes, e.compile_ns
        ));
    }
    let tmp = dir.join(format!("{MANIFEST_NAME}.tmp"));
    fs::write(&tmp, out).map_err(|e| LangError::new(format!("{}: {e}", tmp.display())))?;
    fs::rename(&tmp, manifest_path(dir))
        .map_err(|e| LangError::new(format!("{}: {e}", manifest_path(dir).display())))
}

fn artifact_is_valid(dir: &Path, artifact: &str) -> bool {
    if artifact.contains('/') || artifact.contains('\\') || artifact.contains("..") {
        return false;
    }
    let Ok(text) = fs::read_to_string(dir.join(artifact)) else {
        return false;
    };
    match parse_asm(&text) {
        Ok(instrs) => verify_asm(&instrs).is_ok(),
        Err(_) => false,
    }
}

/// 编译单个 Luck 源文件到 `dir`（默认 `lucky/`）下的 Luck-ASM 产物，带增量缓存。
pub fn build_file(source_path: &str, dir: &Path) -> Result<BuildOutcome, LangError> {
    let total_start = Instant::now();
    let program = crate::parse_file(source_path)?;
    let hash = program_fingerprint(&program);
    fs::create_dir_all(dir).map_err(|e| LangError::new(format!("{}: {e}", dir.display())))?;

    let mut manifest = load_manifest(dir);
    let key = canonical_key(source_path);
    if let Some(entry) = manifest.get(&key) {
        if entry.hash == hash && artifact_is_valid(dir, &entry.artifact) {
            let bytes = entry.bytes;
            return Ok(BuildOutcome {
                source: source_path.to_string(),
                hash,
                artifact: entry.artifact.clone(),
                cached: true,
                bytes,
                compile_ns: 0,
                total_ns: total_start.elapsed().as_nanos(),
            });
        }
    }

    let compile_start = Instant::now();
    let analysis = analyze_or_error(&program)?;
    let optimized = optimizer::optimize_program(&program);
    let instrs = compile_program(&optimized, &analysis)?;
    let asm_text = render_asm(&instrs);
    let compile_ns = compile_start.elapsed().as_nanos();

    let stem = Path::new(source_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("main");
    let safe_stem: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    let artifact = format!("{safe_stem}-{}.lasm", &hash[..16]);
    let target = dir.join(&artifact);
    let tmp = dir.join(format!("{artifact}.tmp"));
    fs::write(&tmp, asm_text.as_bytes())
        .map_err(|e| LangError::new(format!("{}: {e}", tmp.display())))?;
    fs::rename(&tmp, &target).map_err(|e| LangError::new(format!("{}: {e}", target.display())))?;
    let bytes = asm_text.len();

    manifest.insert(
        key,
        Entry {
            hash: hash.clone(),
            artifact: artifact.clone(),
            bytes,
            compile_ns,
        },
    );
    save_manifest(dir, &manifest)?;

    Ok(BuildOutcome {
        source: source_path.to_string(),
        hash,
        artifact,
        cached: false,
        bytes,
        compile_ns,
        total_ns: total_start.elapsed().as_nanos(),
    })
}

/// 读取已构建产物文本（若不在缓存中先构建）。
pub fn build_artifact_text(source_path: &str, dir: &Path) -> Result<String, LangError> {
    let outcome = build_file(source_path, dir)?;
    let p = dir.join(&outcome.artifact);
    fs::read_to_string(&p).map_err(|e| LangError::new(format!("{}: {e}", p.display())))
}

/// 清空构建目录；只删除看起来像构建目录的目录（含 manifest 或名为 lucky）。
pub fn clean_cache(dir: &Path) -> Result<bool, LangError> {
    if !dir.exists() {
        return Ok(false);
    }
    let looks_like_cache = manifest_path(dir).exists()
        || dir
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s == DEFAULT_CACHE_DIR)
            .unwrap_or(false);
    if !looks_like_cache {
        return Err(LangError::new(format!(
            "refusing to remove {}: not a luck build directory (expected manifest or name '{}')",
            dir.display(),
            DEFAULT_CACHE_DIR
        )));
    }
    fs::remove_dir_all(dir).map_err(|e| LangError::new(format!("{}: {e}", dir.display())))?;
    Ok(true)
}

/// 把源路径规范化为索引键：存在时取绝对路径，避免相对路径写法不同导致重复条目。
fn canonical_key(source_path: &str) -> String {
    fs::canonicalize(source_path)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| source_path.to_string())
}
