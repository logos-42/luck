# Luck

[English](README.md) | [简体中文](README.zh-CN.md)

Luck 是一个**相位振动引力控制与数学编程语言**，带有可验证的栈式汇编后端。
数值系统支持精确任意精度有理数、IEEE-754 浮点数和复数，并提供 `luck`
（简称 `lk`）命令行工具。

它是一个形式代数与数学编程语言，**不是**硬件控制器，也不是实验报告。

## 语言概览

- **引力控制语句**：`field`、`region`、`snapshot`、`mu`、`phase`、
  `param kappa`、`flatten R [on F]`、`update M using R from S [on F]`、
  `shift p by delta`、`repeat N { ... }`。
- **通用编程**：`let`/`set`（含 `+= -= *= /= %= **=`）、`if`/`else`、
  `while`、范围与可迭代对象上的 `for`、`break`/`continue`、递归函数、
  数组、字符串、结构体、张量、注释与断言。
- **模块系统**：`module`、`pub`、`use`/`pub use`、通配导入、
  `self`/`super`/`crate`，以及 `import "relative/file.luck"`。
- **数值系统**：精确任意精度有理数、浮点数、复数、超越函数及其混合提升。
- **数学能力**：几何、最高 32 阶行列式、任意秩张量、洛伦兹/Gordon 度规、
  相位振动查询、谱与质量计算、微分几何和场 PDE 辅助函数。
- **运行时**：静态分析、保持语义的优化器（含常量 P-NP / 扇区查询的编译期折叠）、
  可验证的栈式汇编后端与资源限制。

核心相位振动关系：

- `closure(t)`：玻色（`+1`）、费米（`-1`）或开放（`0`）相位闭合。
- `spinor_sign(t)`：半角旋量扇区（`U(2*pi) = -I`、`U(4*pi) = +I`）。
- `rci M = mu / (1 - mu)`、`pass3(mu, sigma)`、`defect_mu(base, coupling, D)`。
- `flow_deviation`、`proper_time`、`gordon_proper_time`、`gordon_tt`。
- `rank2_mass_sq`、`capacity`、`holo_ok`、`min_depth`、`freq_depth`、
  `energy_min`、`min_energy_budget`。

四力规范扇区层（四种基本相互作用都是单一流场 `C` 的读出扇区；高层内建与
Luck-ASM 操作码同时可用）：

- **引力 = 流动不均匀**：`tidal_gradient(v1, v2, d) = (v2 - v1)/d`，配合已有的
  `flatten`/`energy`/`mu`/`gordon_*` 层。
- **电磁 = U(1)**：`charge_flux(field)`；`flow_electric(prev, next, dt)` 给出
  `E = -∂t C`；`lorentz_force(q, ex,ey,ez, bx,by,bz, vx,vy,vz)`（3 元数组）、
  `lorentz_power(q, ex,ey,ez, vx,vy,vz)`、`wilson_loop(turns)`、
  `gauge_phase_sum(turns)`、`ab_phase(q, flux, hbar)`。
- **弱 = SU(2)**：`pauli(i)`、`su2_bracket(i, j) = [T_i, T_j]`（`T_i = σ_i/2`）、
  `hypercharge(q, t3) = 2*(q - t3)`、`weak_charge(t3, y)`。
- **强 = SU(3)**：`gell_mann(a)`（精确有理基，`T_8 = diag(1,1,-2) = √3·λ_8`）、
  `su3_bracket(a, b)`、`color_triality(r, g, b) = (r+g+b) mod 3`、
  `color_singlet(r, g, b)`。
- **耦合**：`running_coupling(alpha, beta0, log_mu)`、`coupling_ratio(g1, g2)`。
- **ASM 操作码**：`LORENTZ_FORCE`、`LORENTZ_POWER`、`CHARGE_FLUX`、
  `WILSON_LOOP`、`HYPERCHARGE`、`WEAK_CHARGE`、`COLOR_SINGLET`、
  `COLOR_TRIALITY`、`TIDAL_GRADIENT`（由 `verify-asm` 做栈检查）。

常量折叠：优化器对「纯函数 + 常量参数」的内建直接求值（P-NP 的 Walsh/NOR
有限格点质量与分支势、`ZMod` 周期相位、扇区代数），常量分支条件变成字面量跳转，
`repeat 0` 与 `while <常量 false>` 被消去，未折叠内建从 `--stats` 中消失；
求值失败（运行期本该报错的查询）保留原表达式不被吞掉，`print` 的标签文本保持原样。

相位底层（流动空间本体最底层是相位振动——中微子相位；统一以圈数
`turns = θ/2π` 计）：`phase_canon(t)`（`t mod 1`）、`phase_winding(t)`
（`floor(t)`）、`phase_order(t)`（U(1) 中的精确阶 = 最简有理分母，非有理浮点
为 0）、`phase_quantized(t, q)`（`q·t ∈ ℤ`，接 P-NP 的 `ZMod q`）、
`phase_majorana(t)`（自共轭相位 `2t ∈ ℤ`）、`phase_conj(t)`（`-t mod 1`）、
`phase_diff(a, b)`、`flavor_osc(mixing, phase)` =
`sin²(2π·mixing)·sin²(2π·phase)`（两味中微子振荡，1/8 圈倍数上精确）。
ASM 操作码：`PHASE_CANON`、`PHASE_WINDING`、`PHASE_ORDER`、`PHASE_CONJ`、
`PHASE_MAJORANA`、`PHASE_DIFF`、`PHASE_QUANTIZED`、`FLAVOR_OSC`。
见 `examples/phase_bottom.luck`。

底层公式与 Lean 引用可参阅 [`src/ops.rs`](src/ops.rs)、
[`src/asm.rs`](src/asm.rs) 以及源码目录。

## 构建包（`lucky/`）与内存安全

`luck build <file.luck> [--dir lucky] [--json]` 把编译产物以内容寻址方式写进
`lucky/`（相当于 Rust 的 `target/`）：

- 缓存键 = SHA-256（编译器版本 + 目标 + 解析并展开 import 后的程序文本）；
  注释/空白不影响键，任何语句、字面量、模块或 import 的改动都会改变键；
- 产物 = `<stem>-<hash16>.lasm`（已验证的 Luck-ASM 文本），索引 =
  `lucky/manifest.tsv`；
- 命中缓存前会重新校验产物（`parse_asm` + `verify_asm`）；产物被改坏或损坏
  会重编，绝不当作命中；写入是原子的（临时文件 + rename）；
- `luck clean [--dir lucky]` 删除构建包，并拒绝删除不像构建包的目录；
- 内存安全：`luck` 是纯安全 Rust——库与二进制都写了 `#![forbid(unsafe_code)]`，
  且不依赖任何第三方 crate，因此没有 `unsafe` 就不可能出现越界/释放后使用。
  用户输入导致的错误（除零、定义域/尺寸错误、栈下溢、`LUCK_MAX_*` 预算）都是
  `Result` 错误而不是 panic。编译器二进制约 2.4 MB，每个 `.lasm` 产物是几 KB 到
  几十 KB 的文本（不生成原生机器码），构建包很小。

## 自举（level 0）

`examples/luck_in_luck.luck` 是用 Luck 写的编译器，把 mini-Luck 子集
（`let`/`set`/`print`/`assert`/`if`/`while`；整数字面量、变量、
`+ - * / %`、比较、括号、一元负号）编译成 Luck-ASM 文本。在 Luck VM 里运行它，
取出 `===LUCKASM_BEGIN===` / `===LUCKASM_END===` 之间的文本，再验证并执行：

```
luck run examples/luck_in_luck.luck --no-summary
luck verify-asm out.lasm
luck run-asm out.lasm
```

内嵌 Fibonacci 程序生成的 ASM 会打印 `a = 55` 与 `b + a = 144`。这是自举
level 0：编译器本体是普通 Luck（函数、数组、字符串），而它编译的子集是严格
片段；要做到完整自举，需要子集覆盖字符串/数组/函数，并且语言暴露文件 I/O。
它验证的是完整链路：Luck 源码 → 在 Luck VM 上运行的 Luck 写编译器 → 文本
Luck-ASM → 同一个 VM 验证并执行。

## 性能

编译器与 VM 是确定性的；在 `LUCK_MAX_VALUE_BITS` 限制内精确算术保持精确。
程序内容哈希不变时，`luck build` 把重建变成一次缓存命中（只做产物校验）。

## 边界

- 相位振动与引力控制公式是精确代数模型检查，不声称物理实验或硬件控制器
  实现了该模型。
- 浮点/复数结果是近似 IEEE-754 值；大于 2×2 的对称特征值问题使用带残差
  报告的数值 Jacobi 近似。
- 四力扇区层是模型读出层下的精确矩阵/向量代数，不是控制器：`charge_flux` 是
  一维离散高斯通量，`flow_electric` 是 `-∂t C` 的有限差分，`tidal_gradient` 是
  一维剪切，SU(3) 采用未归一基（`T_8 = √3·λ_8`），`color_singlet` 是重子型三色
  等量条件，含 `i` 的项走复数 IEEE-754 分支。
- 汇编后端是可移植栈式 VM，不生成原生机器码。
- P-NP 与有限网格结构在有限代数适用处保持精确，并带有显式规模限制与错误，
  不会静默截断。

## 许可

MIT — 见 [LICENSE](LICENSE)。
