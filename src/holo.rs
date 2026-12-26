//! 全息尺度尾部合并（Holographic scale tail-merge）。
//!
//! 对应 P-NP 的 HoloScaleMeaning / HoloScaleCompressionRefute：
//! - 合并键 = (视野型 viewType, 作用域, 状态相位)：
//!   viewType  = 指令窗口的规范化渲染（深度-k 局部视野）；
//!   状态相位  = 进入窗口时的精确静态栈深（同时把 depth mod 3 记入层报告，
//!               对应 phaseOfEIState ∈ Z/3）。
//! - 只有自洽的平衡窗口（纯指令段前缀栈深 >= 0、净栈效果 0，且以
//!   JMP/RET/HALT 这类终止指令收尾）才允许合并：尾部之后不再回流，因此两个
//!   出现点可以共享同一份尾部；任何对栈下方值的依赖都会破坏等价性。
//! - 代价用因子化质量（factorized mass）：mass = Σ (出现次数-1)*(窗口长度-1)，
//!   即"合并后省下的指令数"。按长度层（scale）统计质量，质量 <= 0 的层不合并；
//!   按 mass 从大到小贪心落地，即多尺度 n-gram 字典的逐层选层。
//! - 不同作用域（顶层全局 vs 各函数局部名空间）绝不合并；同一函数内经
//!   Verify-asm 时要求入口栈深完全相等（不仅 mod 3 相等），保证验证通过。

use std::collections::BTreeMap;

use crate::asm::{fixed_stack_effect, render_asm, AsmInstr};

/// 允许参与窗口的"纯"指令：不改变控制流、不读写控制台/断言、不进出调用帧。
fn is_pure(ins: &AsmInstr) -> bool {
    use AsmInstr::*;
    matches!(
        ins,
        Push(_)
            | PushString(_)
            | LoadLocal(_)
            | LoadGlobal(_)
            | StoreLocal(_)
            | StoreGlobal(_)
            | AddGlobal(_)
            | AddLocal(_)
            | AppendGlobal(_)
            | AppendLocal(_)
            | CmpLocal(..)
            | CmpGlobal(..)
            | CmpLocalLocal(..)
            | CmpLocalLen(..)
            | LocalLen(..)
            | IndexLocalLocal(..)
            | IndexGlobalGlobal(..)
            | IndexLocalGlobal(..)
            | IndexGlobalLocal(..)
            | LocalEqStr(..)
            | GlobalEqStr(..)
            | EqStr(..)
            | Neg
            | Not
            | Add
            | Sub
            | Mul
            | Div
            | Mod
            | Eq
            | Ne
            | Lt
            | Le
            | Gt
            | Ge
            | Builtin(..)
            | MakeArray(_)
            | MakeStruct(..)
            | IndexGet
            | PhaseAlong
            | LoadField(_)
            | SetField(_)
    )
}

fn is_terminator(ins: &AsmInstr) -> bool {
    matches!(ins, AsmInstr::Jmp(_) | AsmInstr::Ret | AsmInstr::Halt)
}

#[derive(Default)]
struct LayerStat {
    windows: usize,
    merged: usize,
    saved: usize,
}

struct Candidate {
    key: String,
    start: usize,
    len: usize,
    scope: u32,
    depth: i64,
    phase3: i64,
}

/// 对已融合的指令流做全息尾部合并；返回新的指令流（不带标签冲突）。
pub fn holographic_tail_merge(instrs: &[AsmInstr]) -> Vec<AsmInstr> {
    let n = instrs.len();
    if n < 8 {
        return instrs.to_vec();
    }

    // ── pass 1: 作用域与静态栈深（每个纯指令段开头重新从 0 计）
    let mut depth = vec![0i64; n];
    let mut scope = vec![0u32; n];
    let mut cur_scope = 0u32;
    let mut d = 0i64;
    for i in 0..n {
        if !is_pure(&instrs[i]) {
            d = 0;
        }
        depth[i] = d;
        scope[i] = cur_scope;
        if matches!(instrs[i], AsmInstr::Func(..)) {
            cur_scope += 1;
        }
        if is_pure(&instrs[i]) {
            if let Some((pops, pushes)) = fixed_stack_effect(&instrs[i]) {
                d += pushes as i64 - pops as i64;
                if d < 0 {
                    d = 0;
                }
            } else {
                d = 0;
            }
        }
    }

    // ── pass 2: 收集候选尾部窗口（纯平衡后缀 + 终止指令）
    const MAX_K: usize = 10;
    let mut candidates: Vec<Candidate> = Vec::new();
    for p in 0..n {
        if !is_terminator(&instrs[p]) {
            continue;
        }
        // 计算终止符之前连续纯指令段的起点
        let mut seg_start = p;
        while seg_start > 0 && is_pure(&instrs[seg_start - 1]) {
            seg_start -= 1;
        }
        let seg_len = p - seg_start;
        let maxk = seg_len.min(MAX_K);
        for k in (2..=maxk).rev() {
            let s = p - k;
            // 窗口 [s, p) 必须自洽：前缀深度 >= depth[s]，且末端回到 depth[s]
            if depth[p] != depth[s] {
                continue;
            }
            let mut ok = true;
            for t in s..p {
                if depth[t] < depth[s] {
                    ok = false;
                    break;
                }
            }
            if !ok {
                continue;
            }
            let text = render_asm(&instrs[s..=p]);
            let key = format!("{}|{}|{}", scope[s], depth[s], text);
            candidates.push(Candidate {
                key,
                start: s,
                len: k + 1,
                scope: scope[s],
                depth: depth[s],
                phase3: depth[s].rem_euclid(3),
            });
        }
    }
    if candidates.is_empty() {
        return instrs.to_vec();
    }

    // ── pass 3: 按尺度层统计因子化质量（mass = (count-1)*(len-1)）
    let mut layers: BTreeMap<usize, LayerStat> = BTreeMap::new();
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, c) in candidates.iter().enumerate() {
        groups.entry(c.key.clone()).or_default().push(idx);
    }
    // 每个 key 只取最长（已按 k 降序生成，先出现者最长）——同一位置的不同 k 归组
    let mut chosen: Vec<usize> = Vec::new();
    for members in groups.values() {
        let first_len = candidates[members[0]].len;
        let same_len: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&m| candidates[m].len == first_len)
            .collect();
        if same_len.len() < 2 {
            continue;
        }
        let mass = (same_len.len() - 1) * (first_len - 1);
        if mass == 0 {
            continue;
        }
        layers.entry(first_len).or_default().windows += same_len.len();
        layers.entry(first_len).or_default().merged += same_len.len() - 1;
        layers.entry(first_len).or_default().saved += mass;
        for m in same_len {
            chosen.push(m);
        }
    }
    if chosen.is_empty() {
        return instrs.to_vec();
    }

    // ── pass 4: 贪心落地（按 mass 降序、较长窗口优先；区间不重叠）
    chosen.sort_by(|&a, &b| {
        let ma = candidates[b].len.cmp(&candidates[a].len);
        if ma != std::cmp::Ordering::Equal {
            return ma;
        }
        candidates[a]
            .key
            .cmp(&candidates[b].key)
            .then(candidates[a].start.cmp(&candidates[b].start))
    });

    let mut used = vec![false; n];
    // 按 key 分组后组内第一个位置做 canonical，其余替换为 JMP
    let mut canon: BTreeMap<String, Option<(String, usize, usize)>> = BTreeMap::new();
    let mut replacement: BTreeMap<usize, (usize, String)> = BTreeMap::new();
    let mut label_at: BTreeMap<usize, String> = BTreeMap::new();
    let mut label_counter = 0usize;

    // 先按 (key) 组处理，组内按 start 排序
    let mut by_key: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &idx in &chosen {
        by_key.entry(candidates[idx].key.clone()).or_default().push(idx);
    }
    let mut pending: Vec<(String, Vec<usize>)> = by_key.into_iter().collect();
    // 长窗口优先：用长度降序稳定的方式处理（chosen 已按长度排序，但 by_key 重排了，
    // 这里按组内长度重新排序）
    pending.sort_by(|a, b| {
        let la = candidates[a.1[0]].len;
        let lb = candidates[b.1[0]].len;
        lb.cmp(&la).then(a.0.cmp(&b.0))
    });

    for (key, mut members) in pending {
        members.sort_by_key(|&m| candidates[m].start);
        let mut anchor: Option<(String, usize, usize)> = None;
        for m in members {
            let c = &candidates[m];
            let end = c.start + c.len;
            if end > n {
                continue;
            }
            if used[c.start..end].iter().any(|&u| u) {
                continue;
            }
            match &anchor {
                None => {
                    // 生成唯一标签
                    loop {
                        let cand_lbl = format!("holo_tail_{label_counter}");
                        label_counter += 1;
                        if !instrs.iter().any(|i| matches!(i, AsmInstr::Label(l) if l == &cand_lbl)) {
                            label_at.insert(c.start, cand_lbl.clone());
                            anchor = Some((cand_lbl, c.start, end));
                            break;
                        }
                    }
                    for u in &mut used[c.start..end] {
                        *u = true;
                    }
                }
                Some((lbl, _, _)) => {
                    replacement.insert(c.start, (end, lbl.clone()));
                    for u in &mut used[c.start..end] {
                        *u = true;
                    }
                }
            }
        }
        canon.insert(key, anchor);
    }

    // ── pass 5: 重建指令流
    let mut out: Vec<AsmInstr> = Vec::with_capacity(instrs.len());
    let mut i = 0usize;
    while i < n {
        if let Some((end, lbl)) = replacement.get(&i) {
            out.push(AsmInstr::Jmp(lbl.clone()));
            i = *end; // end 为 exclusive
            continue;
        }
        if let Some(lbl) = label_at.get(&i) {
            out.push(AsmInstr::Label(lbl.clone()));
        }
        out.push(instrs[i].clone());
        i += 1;
    }

    if std::env::var("LUCK_HOLO").is_ok() {
        let total: usize = layers.values().map(|l| l.saved).sum();
        let mut msg = format!("-- LUCK_HOLO tail-merge: saved {total} instrs across {} layers --", layers.len());
        for (len, st) in &layers {
            msg.push_str(&format!(
                "\n  scale k={len} windows={} merged={} saved={}",
                st.windows, st.merged, st.saved
            ));
        }
        // 记录相位分桶（Z3）：仅用于观测
        let mut phases = [0usize; 3];
        for &idx in &chosen {
            phases[candidates[idx].phase3 as usize] += 1;
        }
        msg.push_str(&format!("\n  phaseOfEIState(Z3) buckets: {:?}", phases));
        eprintln!("{msg}");
    }
    out
}
