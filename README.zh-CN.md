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

底层公式与 Lean 引用可参阅 [`src/ops.rs`](src/ops.rs)、
[`src/asm.rs`](src/asm.rs) 以及源码目录。

## 性能

编译器与 VM 是确定性的；在 `LUCK_MAX_VALUE_BITS` 限制内精确算术保持精确。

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
