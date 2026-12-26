# Luck

[English](README.md) | [简体中文](README.zh-CN.md)

Luck 是一个小型 Rust 实现的**相位振动引力控制与数学编程语言**，带有可验证的
栈式汇编后端。它不依赖任何第三方 crate，数值系统同时支持精确任意精度有理数、
IEEE-754 浮点数和复数。

它是一个形式代数与数学编程语言，**不是**硬件控制器，也不是实验报告。

## 构建与运行

需要 Rust（仅标准库，无外部依赖）。

```bash
cargo build --release
cargo test

./target/release/luck run examples/program.luck
./target/release/luck check examples/overlap.luck
./target/release/luck compile examples/program.luck --target asm
./target/release/luck run-asm examples/assembly_demo.asm
./target/release/luck run examples/four_forces.luck
./target/release/luck run-asm examples/forces_demo.asm
./target/release/luck bench examples/program.luck --iterations 1000
```

### 命令行

| 命令 | 用途 |
|---|---|
| `run <file.luck> [--json] [--no-summary] [-v]` | 执行程序 |
| `check <file.luck> [--json]` | 静态分析与优化后的计划 |
| `compile <file.luck> [--target plan\|asm] [--json] [--stats] [-o <file>]` | 输出计划或 Luck-ASM |
| `run-asm <file.asm>` | 验证并执行 Luck-ASM |
| `verify-asm <file.asm>` | 静态验证 Luck-ASM |
| `asm-opt <file.asm> [-o <file>]` | 保持语义的 ASM 窥孔优化 |
| `fmt <file.luck> [--write\|--check]` | 格式化 / 往返一致性检查 |
| `bench <file.luck> [--iterations N] [--json]` | 基准测试编译与运行速度 |
| `repl` | 交互式 REPL（`:help`、`:reset`、`:show`、`:quit`） |
| `version` | 打印版本 |

运行时资源限制可通过环境变量配置：`LUCK_MAX_STEPS`、`LUCK_MAX_STACK`、
`LUCK_MAX_CALL_DEPTH`、`LUCK_MAX_OUTPUTS`、`LUCK_MAX_VALUE_BITS`。

## 快速示例

```luck
phase p = 0
mu m = 0

assert closure(p) == 1
shift p by 1/2
assert closure(p) == -1
assert spinor_sign(p) == 0
shift p by 1/2
assert spinor_sign(p) == -1      # U(2*pi) = -I
shift p by 1
assert spinor_sign(p) == 1       # U(4*pi) = +I

field flow = [0, 1, 0]
region A = {0, 1}
region B = {1, 2}
snapshot ref = flow

flatten A
update m using B from ref
assert mu m == 3/4
assert rci m == 3
```

## 语言概览

- **引力控制语句**：`field`、`region`、`snapshot`、`mu`、`phase`、
  `param kappa`、`flatten R [on F]`、`update M using R from S [on F]`、
  `shift p by delta`、`repeat N { ... }`。
- **通用编程**：`let`/`set`（含 `+= -= *= /= %= **=`）、`if`/`else`、
  `while`、范围与可迭代对象上的 `for`、`break`/`continue`、递归函数、
  数组、字符串、结构体、张量、注释与断言。
- **模块系统**：类 Rust 的 `module`、`pub`、`use`/`pub use`、通配导入、
  `self`/`super`/`crate`，以及 `import "relative/file.luck"`。
- **数值系统**：精确任意精度有理数、浮点数、复数、超越函数及其混合提升。
- **数学能力**：几何、最高 32 阶行列式、任意秩张量、洛伦兹/Gordon 度规、
  相位振动查询、谱与质量计算、微分几何和场 PDE 辅助函数。
- **运行时**：静态分析、保持语义的优化器（含常量 P-NP / 扇区查询的编译期折叠）、
  可验证的栈式汇编后端、资源限制，以及 `bench`/`compile --stats`。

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
`repeat 0` 与 `while <常量 false>` 被消去；求值失败（运行期本该报错的查询）
保留原表达式不被吞掉，`print` 的标签文本保持原样。

底层公式与 Lean 引用可参阅 [`src/ops.rs`](src/ops.rs)、
[`src/asm.rs`](src/asm.rs) 以及示例程序。

## 示例

| 文件 | 展示内容 |
|---|---|
| `examples/phase_vibration.luck` | 相位闭合、旋量、`R_ci`、3σ 线、缺陷窗口、度规与全息关系 |
| `examples/geometry_math.luck` | 精确数值、复数、向量、行列式、洛伦兹/Gordon 度规 |
| `examples/phase_fields.luck` | 方向相位、结构体、张量、PDE、曲率 |
| `examples/phase_spectrum.luck` | 特征多项式、谱、质量阶梯、流场平流 |
| `examples/pnp_structures.luck` | P-NP 极性、绕数、周期相位、Walsh/NOR 谱、有限网格质量 |
| `examples/modules/main.luck` | 模块、可见性、`use`、模块内 Luck 物理状态 |
| `examples/program.luck` | 函数、递归、循环、条件、精确数学、引力控制 |
| `examples/control_flow.luck` | `for` 范围、`break`/`continue`、嵌套循环、内建函数 |
| `examples/assembly_demo.asm` | 手写 Luck-ASM：循环、调用、断言、输出 |
| `examples/four_forces.luck` | 四力扇区：引力流动剪切、电磁洛伦兹力/规范回路、弱超荷、强对易子与颜色、耦合 |
| `examples/pnp_optimizer.luck` | P-NP 有限格点分支势与 `ZMod` 相位的编译期折叠与死分支消去 |
| `examples/forces_demo.asm` | 手写 Luck-ASM：四力扇区操作码 |

## 性能

在 release 模式下运行基准测试：

```bash
cargo build --release
./target/release/luck bench examples/program.luck --iterations 1000
```

编译器与 VM 是确定性的；在 `LUCK_MAX_VALUE_BITS` 限制内精确算术保持精确。
使用 `compile --stats` 可查看编译各阶段耗时。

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
