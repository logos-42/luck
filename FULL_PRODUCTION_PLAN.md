# Luck App 完整生产版计划

状态：完整版计划文档。当前仓库已完成 **P0（Web/PWA 安全运行时）**；P1–P5 为待实现阶段，本文给出完整目标、标准、任务和验收门槛，不把未实现项写成已完成。

## 1. 什么叫“完整生产版”

完整版不是“能生成一个 HTML 页面”，而是一个团队可以长期开发、测试、发布、运维的真实应用平台：

- 开发者可以写中等规模 APP：多页面、组件复用、表单、异步网络、状态管理、错误恢复、离线缓存。
- 编译器有类型检查、模块/包、清晰的错误定位，不会把错误推迟到运行时。
- 工具链完整：创建、开发服务器、热重载、格式化、lint、测试、LSP、调试器、包管理、可复现构建。
- 目标平台真实可用：Web/PWA、桌面（Tauri/Electron 级别）、移动端（Android/iOS），有签名、权限、隐私清单、商店发布流程。
- 有生产运维能力：崩溃/错误上报（可选）、性能预算、灰度/kill switch、版本兼容、回滚、SBOM、审计。
- 安全和可访问性是默认值：严格 CSP、无 `eval`/`innerHTML`、WCAG 2.2 AA、键盘/读屏、隐私默认最小化。
- 以上每一项都有自动化证据：测试、CI、浏览器实测、Lighthouse/Playwright、构建产物哈希和发布记录。

## 2. 标准基线与我们的更高要求

| 领域 | 业界基线 | 我们的更高要求 | 验收证据 |
|---|---|---|---|
| 语言与类型 | 主流应用语言有静态类型、模块、错误处理、异步 | 默认严格类型；空值/未处理错误显式；未使用变量/不可达分支报错；所有内建函数有 arity/类型检查；错误带文件/行/列 | 编译器测试、负例测试、类型错误快照 |
| 安全 | OWASP ASVS L1/L2、MASVS L1/L2 | 默认 L2；Web 端严格 CSP、无内联脚本/样式、无 `eval`/`innerHTML`；移动端安全存储、证书校验、权限最小化；依赖审计和 SBOM | 安全测试、SAST/依赖扫描、CSP 实测 |
| 可访问性 | WCAG 2.2 AA | AA 全量 + 键盘全流程 + 读屏 smoke + 焦点管理 + reduced-motion；组件级 a11y 测试 | axe/Playwright、手动读屏记录 |
| 性能 | Core Web Vitals 良好阈值（LCP 2.5s、INP 200ms、CLS 0.1） | LCP ≤ 1.5s、INP ≤ 100ms、CLS ≤ 0.02；首屏 JS ≤ 15KB、无第三方运行时；移动端冷启动预算 | Lighthouse CI、真机/模拟器 profiler |
| PWA | HTTPS、manifest、service worker、离线页、192/512 图标 | 离线可用、更新可见、缓存版本化、失败回退、安装后启动稳定；离线 E2E | Playwright 离线测试、manifest 校验 |
| 测试 | 单元 + 集成 + E2E | 单元/集成/E2E/fuzz/回归；覆盖率门槛；关键流程无 flaky；失败可复现 | CI 报告、覆盖率、失败样例 |
| 发布 | SemVer、签名、商店发布、回滚 | 可复现构建；每次发布记录 commit/产物哈希/测试门禁；签名与密钥分离；灰度与 kill switch | 发布清单、哈希、回滚演练 |
| 可观测性 | 崩溃/错误上报 | 默认无静默遥测；错误本地可见；上报走显式适配器；日志不含密钥/PII | 代码审计、隐私清单 |

## 3. 完整版能力矩阵

### 3.1 通用语言层

- 类型：`Int`、`Float`、`Bool`、`Str`、`Array<T>`、`Map<K,V>`、`Struct`、`Enum`、`Option`/`Result`（或等价错误模型）。
- 函数：闭包、高阶函数、默认参数、命名参数、递归、尾调用策略。
- 面向对象/抽象：`class`/`interface` 或等价 `struct + impl`；可见性；组合优先。
- 模块：`module`、`import`、包路径、循环依赖检测、私有导出。
- 控制流：`if/else`、`for`、`while`、`match`、`break/continue`、提前返回。
- 错误：`try/catch` 或 `Result` + `?`；错误类型、错误链、堆栈/位置。
- 异步：`async fn`、`await`、事件循环、取消/超时；不允许忘记处理 Promise。
- 元编程/边界：保持 Luck 的形式模型与控制层不被应用语法污染；应用层单独编译。

### 3.2 APP 层

- `app`、`screen`、`component`、`state`、`props`、`slot`/children。
- 路由：声明式路由、参数、历史记录、404、返回/前进、深链接。
- 表单：受控输入、校验、错误提示、禁用提交、防重复提交。
- 数据：异步查询、loading/error/empty 三态、缓存、重试、取消。
- 网络：`fetch` 封装、超时、JSON、认证头、错误分类、离线队列。
- 存储：localStorage/IndexedDB/原生安全存储适配；命名空间；迁移。
- 认证/授权：登录态、刷新 token、权限守卫；密钥不进入前端 bundle。
- i18n：文案表、复数、日期/数字格式、RTL 预留。
- 可访问性：组件默认语义、焦点管理、键盘、ARIA、读屏测试。
- 离线：service worker 版本化、离线页、后台同步策略。
- 错误边界：页面级/组件级错误恢复，不白屏。

### 3.3 工具链

- `luck app new`：模板、目录结构、版本清单。
- `luck app dev`：文件监听、增量构建、热重载/热更新、错误 overlay。
- `luck app build`：`--target web|tauri|capacitor|react-native`；`--release`；可复现输出。
- `luck app check`：类型/语法/lint/可访问性静态检查。
- `luck app fmt`：幂等格式化。
- `luck app test`：单元/组件/E2E 入口。
- LSP：诊断、跳转、补全、重命名、格式化（LSP 3.17）。
- DAP：断点、单步、变量、调用栈。
- 包管理：`luck.app.json`、lockfile、语义化版本、完整性哈希、依赖审计、离线 vendoring。
- 构建可复现：固定工具链版本、内容寻址缓存、产物哈希、SBOM。

### 3.4 目标平台

- Web/PWA：当前已有；继续补 TypeScript/React 或等价严格前端后端、SSR/静态预渲染可选。
- 桌面：Tauri（Rust 壳）优先；文件系统、菜单、自动更新、签名。
- 移动：Capacitor 或 React Native 优先；Android/iOS 权限、隐私清单、推送、安全存储、商店构建。
- 不建议同时维护多套渲染后端；先固定 Web 运行时，再按平台适配层扩展。

### 3.5 运维与发布

- CI：格式、lint、类型、单元、E2E、Lighthouse、a11y、依赖审计。
- 发布：SemVer、CHANGELOG、产物哈希、签名、商店上传、灰度、回滚。
- 运行时：可选 Sentry/OpenTelemetry 适配器、feature flag/kill switch、最低版本检查。
- 隐私：无静默遥测；权限申请说明；数据删除路径；日志脱敏。

## 4. 分阶段计划

### P0：安全 Web/PWA 运行时（已完成）

交付：多文件 app shell、严格 CSP、外部 JS/CSS、无 `eval`/`innerHTML`、异步 `fetch` 超时、PWA manifest/service worker/离线 shell、192/512 图标、错误 live region、安全响应头、Node/Chromium/headers 验证。

验收：`cargo test`、`node --check`、Chromium 渲染+交互、dev server 响应头、manifest JSON。

### P1：通用语言生产核心

目标：让 APP 代码具备真实工程语言能力。

任务：
1. 扩展 AST/解析器：`Map`、闭包、`class`/`interface`、`try/catch`、`async/await`、`match`、模块 `import`。
2. 类型检查器：类型推断、空值、函数签名、未处理错误、不可达代码、未使用变量。
3. 错误诊断：文件/行/列、错误码、修复建议、快照测试。
4. 标准集合：数组/Map/字符串/JSON/日期/正则；统一的数组/Map helper。
5. 模块系统：路径解析、循环依赖、可见性、增量编译。
6. 单元测试覆盖：正例/负例/边界/fuzz；编译错误不能 panic。

验收：
- 一个 500+ 行多模块 APP 示例可编译、可测试、可运行。
- 所有类型错误有定位；未知标识符/错误 arity 在编译期失败。
- `cargo test` 新增语言测试全绿；fuzz 10 万次无 panic。

### P2：工具链生产化

目标：开发者体验达到可日常使用。

任务：
1. `luck app check`：语法/类型/lint/a11y 静态检查，CI 可用 JSON 输出。
2. `luck app fmt`：幂等格式化；CI 检查。
3. `luck app dev`：文件监听、增量构建、浏览器自动刷新/热替换、错误 overlay。
4. `luck app test`：单元/组件测试入口，输出失败位置。
5. LSP 3.17：诊断、补全、跳转、查找引用、重命名、格式化。
6. DAP：断点、单步、变量、调用栈；与 dev server 协同。
7. 包管理：manifest、lockfile、semver、完整性校验、审计、离线缓存。
8. 可复现构建：固定工具链、内容寻址缓存、产物哈希、SBOM。

验收：
- 修改一行后热更新 < 500ms（本地基准）；错误 overlay 指向准确行。
- VS Code/Neovim 通过 LSP 获得诊断/补全/跳转。
- 无网络环境下由 lockfile + vendor 完整重建。
- 两个干净环境构建产物哈希一致。

### P3：APP 运行时与框架能力

目标：从“能写页面”到“能写生产应用”。

任务：
1. 组件系统：props、children、slot、生命周期/清理、列表 key。
2. 状态管理：局部/全局状态、派生状态、不可变更新、持久化迁移。
3. 路由：history、参数、嵌套路由、404、深链接、滚动恢复。
4. 表单：校验、错误展示、禁用提交、防重复、无障碍错误关联。
5. 异步数据：loading/error/empty 三态、重试、取消、竞态保护。
6. 网络层：超时、重试、认证头、错误分类、离线队列。
7. 存储层：localStorage/IndexedDB 适配、命名空间、版本迁移。
8. 认证：登录态、刷新、权限守卫；token 不落明文日志。
9. i18n、日期/数字格式、RTL 预留。
10. 错误边界与恢复；可访问性组件默认值；离线同步。
11. 性能：代码分割、懒加载、图片优化、预算检查。

验收：
- 一个真实 Todo/笔记/聊天/登录多页 APP 通过 E2E：登录、列表、详情、提交、离线恢复、错误提示。
- 键盘全流程可用；axe 0 critical；Lighthouse 性能/可访问性/最佳实践达标。
- 无白屏：任一 API 失败都有可见错误与重试路径。

### P4：桌面与移动端发布

目标：真正能在桌面和手机上安装、签名、更新。

任务：
1. 桌面：Tauri 壳、文件系统/菜单/托盘、自动更新、签名。
2. 移动：Capacitor 或 React Native 适配层；Android/iOS 工程模板。
3. 权限与隐私：相机/定位/通知/存储权限说明；iOS 隐私清单；Android manifest 最小权限。
4. 安全存储：Keychain/Keystore；证书校验；禁止明文凭据。
5. 打包与签名：Android keystore/AAB、iOS provisioning/profile、桌面签名。
6. 商店发布：截图/元数据/隐私政策/审核说明；版本号/build number 单调递增。
7. 运行时：最低版本检查、强制更新/灰度/kill switch、崩溃与性能符号归档。
8. 真机/模拟器测试矩阵；离线/弱网/权限拒绝测试。

验收：
- Android AAB 与 iOS Archive 在干净 CI 可复现构建并签名。
- 内部测试轨道安装成功；权限拒绝时应用不崩溃且有解释。
- 商店审核清单、隐私清单、回滚包齐备。

### P5：生态、认证与长期运维

目标：从“能发布”到“可维护、可审计、可规模化”。

任务：
1. 标准库与模板：认证、列表/详情、表单、聊天、离线同步、设置页。
2. 文档：语言参考、迁移指南、故障排查、安全指南、发布手册。
3. 测试体系：Playwright E2E、Lighthouse CI、axe、视觉回归、真机矩阵。
4. 安全：SAST、依赖扫描、SECURITY.md、漏洞响应流程、SBOM。
5. 发布治理：SemVer 策略、弃用周期、回滚演练、事故复盘模板。
6. 社区/支持：问题模板、示例库、版本兼容矩阵。
7. 可选商业能力：托管构建、签名服务、崩溃平台适配（显式启用）。

验收：
- 至少 3 个完整模板应用通过全部发布门禁。
- 安全审计无高危未修复；依赖审计和 SBOM 每次发布生成。
- 任意一次发布可在 30 分钟内回滚到上一稳定版。
- 新开发者按文档 30 分钟内跑通 `new → dev → test → build`。

## 5. 全阶段 Definition of Done（发布门禁）

任何版本发布前必须同时满足：

1. `luck app check` 无 error；`fmt` 无 diff。
2. 单元/集成/E2E 全绿；关键流程覆盖；无已知 P0/P1 缺陷。
3. 类型检查无 error；无未处理 Promise；错误路径有 UI 反馈。
4. 安全：CSP/响应头/无内联/无 `eval`/无 `innerHTML`；依赖审计通过；无密钥入包。
5. 可访问性：WCAG 2.2 AA 检查通过；键盘全流程；读屏 smoke。
6. 性能：LCP/INP/CLS 与包体积预算达标。
7. PWA/离线（Web）或安装/更新（桌面/移动）实测通过。
8. 构建可复现，产物哈希、SBOM、CHANGELOG、版本号齐全。
9. 发布/回滚演练完成；商店材料与隐私清单齐备。
10. 记录 commit、工具链版本、测试证据、已知限制。

## 6. 架构与仓库落点

- 编译器/语言：`src/`（AST、解析、类型、代码生成、诊断）；应用层独立模块，避免污染形式/控制 VM。
- APP 前端：`src/app.rs`（解析、JS 生成、app shell）；后续拆分 `src/app/{parser,typecheck,codegen,runtime,targets}`。
- 运行时：生成的 `app.js` 为 Web 目标；桌面/移动通过适配层复用同一语言与状态模型。
- 工具链：`src/main.rs` 的 `luck app ...` 子命令；LSP/DAP 独立二进制或子命令。
- 资源：`app_assets/`（图标）；模板：`examples/app/`；文档：`docs/APP_LANGUAGE.md`、`APP_ROADMAP.md`、`PRODUCTION_ROADMAP.md`、本文。
- 测试：`tests/app.rs`、`tests/cli_app.rs`；后续 `tests/app_language.rs`、`tests/app_e2e.rs`、`e2e/`。

## 7. 风险、边界与不做的事

- 完整版跨语言/跨平台工作量是持续工程，不是单轮能全部交付；本计划把阶段和验收写死，避免“看起来完成”。
- 原生商店发布依赖开发者账号、证书和签名密钥；仓库只提供可复现脚本和清单，不伪造签名结果。
- 不把 Luck 形式模型/控制层塞进 App 语法；应用层是独立前端，避免破坏形式语义。
- 不追求与 Flutter/React Native 功能逐项对齐；优先保证 Web/PWA 质量，再按 Tauri/Capacitor/React Native 顺序扩平台。
- 默认不引入第三方运行时和静默遥测；需要时用显式适配器。

## 8. 当前状态

- **P0 已完成并推送**：Web/PWA 安全运行时、PWA、异步 HTTP、可访问性基础、安全响应头、测试与实测。
- **P1 部分实现**：异步函数自动生成、`Map` helper、`component` UI 组件、模块化检查；闭包/class/interface/try-catch/模块 import 仍未实现。
- **P2 部分实现**：`luck app check`（含 `--json`）、dev 轮询热重载、路由 history；`fmt`/`test`、LSP、DAP、包管理器/lockfile、可复现构建/SBOM 未实现。
- **P3 部分实现**：组件、hash 路由、错误边界、异步数据基础、可访问性基础；认证/i18n/离线同步/多页 E2E 未实现。
- **P4–P5 未实现**：桌面/移动端打包签名与商店发布、生态认证、CI/Lighthouse/Playwright、SBOM/回滚等。
- 推荐下一步：继续 P1 语言核心，再做 P2 工具链；P4 移动端发布必须在 P1–P3 稳定后启动。
