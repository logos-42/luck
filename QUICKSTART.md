# Luck Quickstart

English | 简体中文

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/logos-42/luck/master/scripts/install.sh | sh
```

The installer first tries a prebuilt release asset (`luck-<os>-<arch>.tar.gz`)
verified against its `.sha256`; if unavailable it downloads the source tarball
and builds with cargo (bootstrapping rustup if needed). It installs `luck` and
the `lk` alias into `/usr/local/bin` (if writable) or `~/.local/bin`.

## First program

Create `hello.lk`:

```luck
let a = 6 * 7
print a
```

```sh
luck run hello.lk --no-summary          # a = 42
luck compile hello.lk -o hello.lasm     # default target: Luck-ASM
luck run hello.lasm --no-summary        # run the assembly
```

## Self-hosted compiler (no rustc/cargo/target needed)

```sh
luck selfhost examples/selfhost/t_add.lk -o /tmp/t_add.lasm
luck run /tmp/t_add.lasm --no-summary   # add ( 2 , 3 ) = 5

# self-host fixpoint (byte-identical)
luck selfhost examples/selfhost/luckc.lk -o /tmp/luckc_s1.lasm
cmp /tmp/luckc_s1.lasm bootstrap/luckc_boot.lasm
```

`luck selfhost` uses the checked-in Luck-written compiler asm on the VM. It
supports the self-hosting fragment (functions/recursion/strings/arrays/control
flow/`print`); for full-language programs (struct/tensor/module/for/phase/...)
use `luck compile --target asm`.

## Optional native AOT backend

```sh
luck compile hello.lk --target rust -o hello.rs
rustc -O hello.rs -o hello
./hello
```

Only this optional path invokes `rustc`. The host `luck` binary itself is a
Rust program; `target/` is Cargo's build cache created when installing/building
the host once — not needed to run or compile `.lk` afterwards.

## Math / research examples

Run any `.lk` example, e.g.:

```sh
luck run examples/energy_projection.lk --no-summary
luck run examples/knowledge_hull.lk --no-summary
luck run examples/phase_bottom.lk --no-summary
```

See `docs/EXAMPLES.md` for the full list with one-line descriptions. The
phase/sector/P-NP/energy/hull layers are exact algebraic readout layers, not
hardware controllers or claims of physical experiments (see `SPEC.md`).

---
# 中文速查

## 安装

```sh
curl -fsSL https://raw.githubusercontent.com/logos-42/luck/master/scripts/install.sh | sh
```

安装脚本先尝试下载预编译发布包（`luck-<os>-<arch>.tar.gz`，并用 `.sha256`
校验）；不可用时回退到源码 tarball，用 cargo 编译（缺 Rust 自动装 rustup）。
安装 `luck` 和 `lk` 别名到 `/usr/local/bin`（可写）或 `~/.local/bin`。

## 第一个程序

创建 `hello.lk`：

```luck
let a = 6 * 7
print a
```

```sh
luck run hello.lk --no-summary          # a = 42
luck compile hello.lk -o hello.lasm     # 默认目标：Luck-ASM
luck run hello.lasm --no-summary        # 运行汇编
```

## 自举编译器（不需要 rustc/cargo/target）

```sh
luck selfhost examples/selfhost/t_add.lk -o /tmp/t_add.lasm
luck run /tmp/t_add.lasm --no-summary
luck selfhost examples/selfhost/luckc.lk -o /tmp/luckc_s1.lasm
cmp /tmp/luckc_s1.lasm bootstrap/luckc_boot.lasm
```

`luck selfhost` 在 Luck VM 上运行签入的 Luck 编译器 asm，覆盖自举片段
（函数/递归/字符串/数组/控制流/print）；完整语言特性（struct/tensor/module/
for/phase 等）用 `luck compile --target asm`，不支持的构造会明确报错。

## 可选原生后端

```sh
luck compile hello.lk --target rust -o hello.rs
rustc -O hello.rs -o hello && ./hello
```

只有这个可选路径需要 `rustc`。`luck` 宿主本身是 Rust 程序，`target/` 是安装/构建
宿主时 Cargo 的缓存，之后运行/编译 `.lk` 不需要它。

## 数学/研究示例

`luck run examples/energy_projection.lk --no-summary` 等；完整列表见
`docs/EXAMPLES.md`。相位/扇区/P-NP/能量/凸包层是精确代数读出层，不是硬件控制器，
也不代表物理实验结论。
