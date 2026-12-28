//! 宿主 CLI `luck compile` 的持久化编译缓存（默认开启）。
//!
//! 口径：缓存键 = 编译器版本 + Luck-ASM ISA 版本 + 缓存格式版本 + target +
//! 归一化 token 流（注释/空白不参与，token 顺序/相位参与；来自 P-NP 负定理：
//! 同频不同相位不是同一个点，不能用 token 频率代替身份）。
//! 缓存内容复用 `lucky/` 下的带 MAC 头（;LUCK3 <len> <siphash128>）与原子写，
//! 密钥 `lucky/.cache_key`（0600）。

#[inline]
fn fnv_pair(bytes: &[u8]) -> (u64, u64) {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
        h2 ^= (*b as u64).wrapping_add(0x9e);
        h2 = h2.wrapping_mul(0x100000001b3);
    }
    (h, h2)
}

#[inline]
fn tk_upd(h: &mut u64, h2: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h ^= *b as u64;
        *h = h.wrapping_mul(0x100000001b3);
        *h2 ^= (*b as u64).wrapping_add(0x9e);
        *h2 = h2.wrapping_mul(0x100000001b3);
    }
}

/// 归一化 token 流键：忽略注释/空白/分号，但保留 token 顺序（相位）和种类。
/// 注释/字符串之外出现非 ASCII 时退回精确源哈希（仍安全，不把不同源混淆）。
pub fn normalized_token_key(src: &str) -> String {
    let b = src.as_bytes();
    let n = b.len();
    let mut h: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    let mut ntoks: u64 = 0;
    let mut i = 0usize;
    let is_word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    while i < n {
        let c = b[i];
        if c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || c == b';' {
            i += 1;
            continue;
        }
        if c == b'#' {
            while i < n && b[i] != b'\n' { i += 1; }
            continue;
        }
        if c == b'/' && i + 1 < n && b[i + 1] == b'/' {
            while i < n && b[i] != b'\n' { i += 1; }
            continue;
        }
        if c == b'"' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < n {
                if b[i] == b'\\' && i + 1 < n { i += 2; }
                else if b[i] == b'"' { i += 1; closed = true; break; }
                else { i += 1; }
            }
            if !closed {
                let (a, d) = fnv_pair(b);
                return format!("raw|{a:016x}{d:016x}");
            }
            tk_upd(&mut h, &mut h2, &b[start..i]);
            tk_upd(&mut h, &mut h2, &[0x1f]);
            ntoks += 1;
            continue;
        }
        if c >= 0x80 {
            let (a, d) = fnv_pair(b);
            return format!("raw|{a:016x}{d:016x}");
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < n && is_word(b[i]) { i += 1; }
            tk_upd(&mut h, &mut h2, &b[start..i]);
            tk_upd(&mut h, &mut h2, &[0x1f, b'i', 0x1e]);
            ntoks += 1;
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < n && b[i].is_ascii_digit() { i += 1; }
            tk_upd(&mut h, &mut h2, &b[start..i]);
            tk_upd(&mut h, &mut h2, &[0x1f, b'n', 0x1e]);
            ntoks += 1;
            continue;
        }
        if i + 1 < n {
            let pair = (c, b[i + 1]);
            let is_two = matches!(pair, (b'=', b'=') | (b'!', b'=') | (b'<', b'=') | (b'>', b'='));
            if is_two {
                tk_upd(&mut h, &mut h2, &b[i..i + 2]);
                tk_upd(&mut h, &mut h2, &[0x1f, b'o', 0x1e]);
                ntoks += 1;
                i += 2;
                continue;
            }
        }
        tk_upd(&mut h, &mut h2, &b[i..i + 1]);
        tk_upd(&mut h, &mut h2, &[0x1f, b'o', 0x1e]);
        ntoks += 1;
        i += 1;
    }
    tk_upd(&mut h, &mut h2, &ntoks.to_le_bytes());
    format!("tok|{h:016x}{h2:016x}")
}

pub fn compile_cache_key(target: &str, src: &str) -> String {
    format!(
        "v={}|isa={}|cf={}|cgen={}|t={}|{}",
        crate::LUCK_VERSION,
        crate::ASM_ISA_VERSION,
        crate::CACHE_FORMAT_VERSION,
        crate::cgen::CGEN_VERSION,
        target,
        normalized_token_key(src)
    )
}
