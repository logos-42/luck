# Luck

[English](README.md) | [简体中文](README.zh-CN.md)

Luck 是一个面向**相位振动、引力控制与四力规范扇区**形式代数模型的语言与运行时：
用精确数值表达和验证代数关系，并编译到可静态验证的栈式汇编。

## 定位

Luck 用于数学建模、形式验证与语言实验，**不是**通用工程语言，也不是硬件控制器
或物理实验报告。它提供 `luck`（简称 `lk`）命令行工具，核心是确定性 VM 与
可验证的汇编后端。

## 硬件/软件方向（实验性）

长期方向是成为引力场硬件与软件的编程语言。目前 Luck **还不能**控制真实硬件；
第一步是确定性模拟器 ABI（`examples/hw_sim.lk`）：`hw_open("gravity-field-sim")`、
`hw_write`、`hw_read`、`hw_step`、`hw_close`，带 `HARDWARE` 效果位与 fail-closed
安全包线。路线见 [ROADMAP.md](ROADMAP.md)，接口见
[docs/HARDWARE_ABI.md](docs/HARDWARE_ABI.md)。模拟器只是合同测试，不是物理模型。

模拟器之上是持久 goal ABI：`goal_open` / `goal_set` / `goal_get` / `goal_step` /
`goal_reset` / `goal_save` / `goal_exists` / `goal_close` 把目标值、容差、状态和
步数写入 `lucky/goals/<name>.goal`，带 `PERSIST` 效果位。见
[docs/GOAL_ABI.md](docs/GOAL_ABI.md) 与 `examples/goal_sim.lk`。

能力与预算通过 `luck.caps` 声明（`hw`、`goal`、`budget hw_calls`、
`budget goal_steps`）；`luck check --effects --strict` 负责报告和检查。控制层标准库
在 `stdlib/control.lk`，示例是 `examples/control_loop.lk`，目标 profile 是
`profiles/gravity-field-sim.caps`。见 `docs/CAPABILITIES.md`、
`docs/HIL_PROTOCOL.md` 与 `docs/PRODUCTION.md`。

### 嵌入式 C 目标（Phase 2 验收）

`luck compile prog.lk --target c -o prog.c` 为控制子集生成自包含的 C99 文件：定点
Q32.32 数值（二进制有理数精确，其他按最近舍入）、字符串、数组、控制流、函数，
以及在 C 里按 `src/hw.rs` 相同安全包线与 fail-closed 语义重新实现的 `hw_*` 模拟器。
`goal_*` 持久化与物理/张量语句是显式编译错误（不静默降级）。这就是 ROADMAP
Phase 2 的「一个嵌入式目标」：`./scripts/phase2_accept.sh` 在 VM 与编译出的 C
二进制上运行 `examples/hw_sim.lk`（以及 `examples/c_target_control.lk`），要求输出
逐字节相同。

## 应用语言（Luck App，实验性）

`luck app` 是一个独立的 Web/PWA 前端：一个 `.lk` app 文件编译成 app shell
（`index.html`、`app.js`、`styles.css`、`manifest.webmanifest`、`sw.js` 和图标），
带严格 CSP，不需要 npm。

```sh
luck app new todo
luck app check todo/app.lk --json
luck app fmt todo/app.lk --check      # 规范格式化（--write 原地写；--force 才允许丢弃注释）
luck app build todo/app.lk --out todo/dist
luck app dev todo/app.lk --out todo/dist --port 8080
```

`luck lsp` 是实验性 stdio 语言服务器（诊断、格式化、hover、文档符号、补全），
同时覆盖核心 `.lk` 与 app 文件。

DSL 增加 `app`、`state`、`fn`、`screen`、`component` 以及 UI 节点
（`column`、`row`、`text`、`input`、`button`、`list`、`image`、`component`）；
运行时包含状态、hash 路由/history、storage、JSON、map helper、异步 HTTP
helper、PWA service worker 和离线 shell。`app check` 校验处理函数/路由/列表/
组件；`app dev` 轮询源码并自动刷新。示例：`examples/app/todo.lk`、
`examples/app/notes.lk`。见 `docs/APP_LANGUAGE.md`、`APP_ROADMAP.md` 与
`PRODUCTION_ROADMAP.md`。当前是加固后的 Web/PWA 运行时；原生 Android/iOS 打包与
完整应用生态仍属于后续阶段。

## 安装

一行 curl 安装（下载仓库 tarball、用 cargo release 编译、安装 `luck` 与 `lk`
别名；若 `/usr/local/bin` 可写则装到那里，否则装到 `~/.local/bin`，并自动把该目录
加入 shell PATH）：

```
curl -fsSL https://raw.githubusercontent.com/logos-42/luck/master/scripts/install.sh | sh
```

可用环境变量：

```
LUCK_INSTALL_DIR=$HOME/.local/bin  # 自定义安装目录
LUCK_REF=v0.1.4                    # 分支 / tag / commit（默认 master）
LUCK_REPO_URL=https://github.com/logos-42/luck
LUCK_NO_PATH_EDIT=1                # 不修改 shell rc 文件
```

若没有 `cargo`，安装脚本会自动通过 rustup 安装最小 Rust 工具链。依赖：POSIX sh、
curl（或 wget）、tar、Rust（纯标准库，无第三方 crate）。

## 自举编译器（`.lk`，编译期不需要 Rust/rustc/target）

Luck 源文件统一使用 `.lk` 后缀。用 Luck 写的编译器
`examples/selfhost/luckc.lk` 的引导汇编文件签入在
`bootstrap/luckc_boot.lasm`，不动点字节一致：

```
luck selfhost examples/selfhost/t_add.lk -o t_add.lasm   # 内置 Luck 编译器，不需要 rustc
luck selfhost examples/selfhost/luckc.lk -o /tmp/luckc_s1.lasm
cmp /tmp/luckc_s1.lasm bootstrap/luckc_boot.lasm    # 自举不动点
./scripts/luckc examples/selfhost/t_add.lk -o /tmp/t_add.lasm
luck run /tmp/t_add.lasm --no-summary
```

`luck selfhost` 在 Luck VM 上运行内置编译器 asm，不调用 `rustc`/`cargo`，
不需要 `target/` 目录或 Rust 工具链。

为什么某些路径还会用到 Rust 和 `target/`：

- `luck` CLI 和 VM 本身是用 Rust 写的（`Cargo.toml`、`src/*.rs`）。
  `cargo build --release` 把宿主二进制编译到 `target/release/luck`，这是一次性的
  构建/安装步骤（curl 安装脚本会自动做）；`target/` 只是 Cargo 的构建缓存，
  编译 `.lk` 程序不需要它。
- `luck compile prog.lk --target rust -o prog.rs` 是可选的 AOT 原生后端：
  它生成 Rust 源码，再让你运行 `rustc -O prog.rs -o prog`。这里出现 Rust 是因为
  把 Rust 当作原生代码生成器；`luck run`、`luck compile --target asm`、
  `luck run`、`luck build`、`luck selfhost` 都不需要它。
- 自举编译器覆盖的是 `luckc.lk` 使用的 Luck→Luck-ASM 片段（函数、递归、字符串、
  数组、控制流、内建）；片段之外的完整语言程序用 `luck compile --target asm`。

## 源码编译

```
git clone https://github.com/logos-42/luck.git
cd luck
./scripts/build.sh                 # cargo build --release
LUCK_BUILD_TESTS=1 ./scripts/build.sh   # 同时 cargo test（109 tests）
LUCK_BUILD_INSTALL=1 ./scripts/build.sh # 安装到 LUCK_INSTALL_DIR
```

等价手写命令：

```
cargo build --release
cargo test
install -m 0755 target/release/luck /usr/local/bin/luck
ln -sf luck /usr/local/bin/lk
```

运行 / 编译：

```
luck --version
luck run examples/hello.lk
luck test tests.lk
luck run lucky/opt_s1.lasm
luck compile prog.lk --target rust -o prog.rs && rustc -O prog.rs -o prog
luck build prog.lk --target rust --dir lucky
```

native 自举编译器：

```
LUCK_TYPED=1 luck compile examples/selfhost/luckc.lk --target rust -o /tmp/luckc.rs
rustc -O /tmp/luckc.rs -o /tmp/luckc
```

## 文档

- `QUICKSTART.md` — 安装 → 第一个 `.lk` → 编译 → selfhost → 数学示例（中英）
- `SPEC.md` — 语言/内建/Luck-ASM ISA/错误与版本规范（中英）
- `ARCHITECTURE.md` — 参考实现 vs 自举实现、后端与支持矩阵
- `COMPAT.md` — CLI 命令、别名与弃用契约
- `MAINTAINING.md` — 验证门、发布清单、维护节奏
- `docs/EXAMPLES.md` — 可运行 `.lk` 示例索引
- `docs/BENCHMARKS.md` — 可复现的用户可见编译基准
- `CHANGELOG.md`

## 核心特征

- **精确数值**：任意精度有理数、IEEE-754 浮点与复数。
- **语言**：变量与控制流、函数、数组、结构体、张量、模块，以及引力控制与相位扇区语句。
  支持可选渐进类型标注（`let x: number = ...`、`fn f(x: T) -> U`）：静态可证时
  直接校验，静态未知时回退运行时检查。`some`/`none`/`ok`/`err` 构造带标签的
  `Option`/`Result` 值，语句级 `match` 将 `Some(v)`、`None`、`Ok(v)`、`Err(e)`、
  字面量、`_` 与绑定模式降糖为守卫分支；`test "name" { ... }` 测试块由
  `luck test` 执行并用普通 `assert` 校验。
- **数学**：几何、行列式、张量、度规、谱与质量计算、PDE、四力扇区、相位底层
  （`phase_canon`、`phase_winding`、`phase_order`、`phase_quantized`、
  `phase_majorana`、`phase_conj`、`phase_diff`、`flavor_osc`）、P-NP 有限结构，
  以及**整数=几何能量投影**层（`src/energy.rs`，全息尺度几何口径）：几何胞腔有
  尺度 `dim = k`、体积 `volume = 2^k`、能量条数 `bars`、相位 `p = bars / volume`，
  恒有 `能量 = 体积 × 相位`。`energy_of_int(n)` 把整数提升为最小尺度胞腔几何，
  `energy_project(g)` 投影回 `sign * bars`；`energy_add`/`energy_sub` 做不相交格点
  并合/反向抵消，`energy_tensor` 为张量积（能量相乘、尺度相加、相位相乘），
  `energy_branch` 为 P-NP 事件面劈分 `E = E_left + E_right`。成本按**全息尺度**
  而非欧氏距离：`energy_scale`/`energy_index_cost`/`energy_boundary_cost` 给出
  边界比特成本 `dim = log2(volume)`（P-NP `indexCost = |S| = log2 2^|S|`；
  `WireIndexRankBoundary` 下界 `log2 d >= |S|`），`energy_boundary_states` 给出
  `2^dim`，`energy_block_cut(g, m)` 降 m 维、体积除以 `2^m`（条数能被 2^m 整除、
  密度平坦时保持相位，否则显式报错），`energy_compose_cost(a, b, shared)` 把共享
  边界比特只计一次（`da + db - shared`）。
  边界：内部 `Number` 仍用精确有理数以保证速度，几何层是精确代数读出层
  （`examples/energy_projection.lk`），`dim <= 120`，不做开方/欧氏度量计算。
- **知识凸包**（`src/hull.rs`，来自 P-NP `PhaseFluxHull`/`PhaseBiasHull`/
  `PhaseHullSynthesis`/`PhaseBiasMartingale`/`PhaseBoundaryAverage`）：
  `hull_state(e_true, e_false)` 给出能量、带符号通量、偏差、凸包区间 `[-E,E]`、
  强制/平手/死标志；`hull_dictionary` 给出 1 bit 的五种等价读法（高能支/通量符号/
  频率比较/Walsh 符号/`q>=1/2`）；`hull_band(e,k)` 给出三条相位带（死/中间/上半）；
  `hull_flux_cell` 检验闭 1-形式恒等式；`hull_average` 是边界表平均。边界表/1-bit
  投影也用于 `next_token(s,i)` 词法原语（一次返回 `[下一位置, token]` 的边界查询），
  自编译 tokenizer 缩短（当前 VM 指令数等机器相关数字记录在 `docs/BENCHMARKS.md`）。
- **运行时**：静态分析、保守效果分析（`src/effects.rs`）、效果感知 DCE/CSE 与
  常量折叠优化（`src/optimizer.rs`、`src/constfold.rs`）、可验证 Luck-ASM 后端与
  预解析链接执行 IR（`LinkedAsm`、`link_asm`、`run_linked`）、资源限制。DCE/CSE
  只删除或复用 total 表达式；I/O、断言、状态写与任何可能失败的求值（包括可能触发
  资源限制的函数调用）一律保留。字符串与数组
  引用计数共享（克隆 O(1)）；字符串下标首次访问后 O(1)；编译器把 `x = x + ...`
  链下降为就地 `ADD_GLOBAL`/`ADD_LOCAL`。在栈式 VM 上自编译 `luckc.lk` 的耗时/指令数见 `docs/BENCHMARKS.md`（不写死机器相关数字）。两个编译器都使用分支式布尔代码生成、
  超级指令（`LOCAL_CMP_*`、`LOCAL_LEN_CMP_*`、`INDEX_LL/GG/LG/GL`、`EQ_STR` 等）、
  就地字符串/数组累加（`ADD_*`、`APPEND_*`，写时复制安全），VM 运行时跳过
  `LABEL` 伪指令。词法原语 `scan_span`/`scan_until`/`index_of` 为原生内建。
  优化器带状态相位的全息尾部合并（`src/holo.rs`：键 = 视野型 + 作用域 + 静态栈深，
  代价 = 因子化质量，只合并以终止指令收尾的平衡纯窗口）。
  诊断：`LUCK_PROFILE=1`（指令计数）、`LUCK_SAMPLE=1`（按 pc 的墙钟采样）、
  `LUCK_HOLO=1`（各尺度层合并统计与相位 Z3 分桶）。
  原生后端（AOT）：`lk compile prog.lk --target rust -o prog.rs` 对整数/字符串/
  数组/控制流子集（覆盖 `luckc.lk`）生成 Rust 源码，`rustc -O prog.rs -o prog`
  编译成原生二进制；原生 `luckc` 编译 `luckc.lk` 约 7–9 ms 墙钟，产物与
  `lk` 驱动自编译字节一致。
- **工程**：纯安全 Rust，无 `unsafe`（`#![forbid(unsafe_code)]`）、无第三方依赖；
  构建产物为文本汇编。
- **I/O**：`read_file(path)`（≤ 64 MB）、`write_file(path, text)` → 字节数（自动创建父目录）、
  `file_exists(path)`、`env(name)`。`pi`/`tau`/`e` 是保留常量，不能用作变量名或
  参数名（直接报静态错误）。

## 构建包（`lucky/`）与自举

`luck build <file.lk> [--dir lucky] [--target asm|rust]` 把编译产物以内容寻址
方式写进 `lucky/`（相当于 Rust 的 `target/`）：Luck-ASM 产物为
`<stem>-<hash16>.lasm`，原生 Rust 目标为 `<stem>-<hash16>.rs`，并写索引
`manifest.tsv`。缓存键 = SHA-256（编译器版本 + 目标 + 源文件字节 + 递归扫描到的
`import` 依赖文件字节）。命中时跳过解析与编译，但仍校验索引中的产物摘要，且
Luck-ASM 仍重新执行 `parse_asm` + `verify_asm`；产物损坏会重编。写入是原子的，
`luck clean [--dir lucky]` 删除构建包。`lucky/` 下整数缓存加固文件
（`hull_v3_*.lasm`）与该构建包相互独立。

`examples/selfhost/luckc.lk` 是用 Luck 写的编译器（函数与递归、字符串、数组、
`and`/`or`/`not`、内建、文件 I/O），把 Luck 的一个片段编译成 Luck-ASM。
服务器上的自举不动点：

```
LUCK_SRC=examples/selfhost/luckc.lk LUCK_OUT=lucky/luckc_s1.lasm LUCK_MAX_STEPS=200000000 \
  lk run examples/selfhost/luckc.lk
LUCK_SRC=examples/selfhost/luckc.lk LUCK_OUT=lucky/luckc_s2.lasm LUCK_MAX_STEPS=500000000 \
  lk run lucky/luckc_s1.lasm
cmp lucky/luckc_s1.lasm lucky/luckc_s2.lasm   # 字节相同的不动点
```

该片段不含 struct、张量、模块、`for`/`break`/`continue`、`repeat`、相位/场/引力
语句以及 P-NP/扇区内建；函数内声明按函数作用域处理；`luckc` 是单趟代码
生成器，没有 Rust 管线的分析与优化器，且在栈式 VM 上自编译约 5 秒（所以要调高
`LUCK_MAX_STEPS`）。`examples/luck_in_luck.lk` 是更小的 level 0 自举（源码嵌字符串）。

## 边界

- 公式与扇区层是精确代数模型检查，不声称实现物理实验或硬件控制。
- 浮点/复数结果为近似值；大矩阵特征值使用带残差报告的数值 Jacobi 近似。
- 汇编后端是可移植栈式 VM，不生成原生机器码。
- P-NP 与有限网格结构在有限代数范围内保持精确，超限时显式报错。

## 许可

MIT — 见 [LICENSE](LICENSE)。
