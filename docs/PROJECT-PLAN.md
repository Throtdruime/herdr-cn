# `herdr-cn` 项目总体规划与 Skill 执行路线图

本文档汇总 `herdr-cn` 在探索阶段（`/grill-with-docs`、`/prototype`、`/ask-matt`）敲定的全部设计基线、翻译规范与后续工程推进流程。

关联领域模型与架构决策：
- [GLOSSARY.md](../GLOSSARY.md)
- [0001-client-bottom-hover-bar.md](./adr/0001-client-bottom-hover-bar.md)
- [0002-external-synced-dictionaries.md](./adr/0002-external-synced-dictionaries.md)
- [0003-forkless-anchor-injection-and-split-workflows.md](./adr/0003-forkless-anchor-injection-and-split-workflows.md)

---

## 一、架构与交互设计基线

### 1. 客户端侧底部固定 `Hover Bar`
- **挂载位置**：置于 `herdr` TUI 客户端侧（本机使用及 `herdr --remote` 连接原版远端服务均生效），不改动原界面任何英文文案与列宽。
- **单行排版与窄屏降级**：
  - 标准格式：`[原词] ｜ 核心短译 ｜ 补充说明 ｜ 用法`（若选填字段为空，自动省略对应竖线分隔符）；
  - 宽度不足时从右往左按段省略：先省掉“用法”，再省掉“补充说明”，优先确保左侧 `[原词] ｜ 核心短译` 完整可见。
- **独立 `Hover Mode` 开关与配置隔离**：
  - 设两路独立布尔开关：`host`（控制 **Host Dictionary**）与 `agent`（统一控制所有 **Agent Dictionary**）；
  - 独立存于 `~/.config/herdr/herdr-cn.toml`（默认全开，不污染原版 `~/.config/herdr/config.toml`）；
  - 支持 `prefix` 快捷键实时切换并持久化写回配置文件；
  - 当两路**全关**时彻底收起 **Hover Bar** 归还 1 行屏幕高度；任一路**开启**时固定占底部 1 行，未命中词条时低调显示当前开启状态。
- **分区隔离（`Match Zone`）与防误触**：
  - **Host Dictionary** 仅匹配 `herdr` 自身 TUI 固定界面元素（侧边栏、状态词、`help`/`settings`/选择器弹层、确认提示）；
  - **Agent Dictionary** 绑定上游 `herdr` 内置识别的 `AgentKind`（首批覆盖 `agy`、`claude`、`codex` 的内置斜杠命令，排除用户自装的 Skill / Plugin；未来新增上游未收录的 Agent 时再按需补充识别逻辑）；
  - 终端面板内执行严格的 `/command` 前后词边界过滤（排除文件路径与 URL），并对识别出的斜杠命令补全菜单行开启**整行连续热区**。

### 2. 外置词典与公开仓库同步
- **零编译内嵌**：`herdr` 二进制内不打包任何词典文本，运行时仅从本地缓存目录 `~/.config/herdr/dicts/` 读取。
- **免鉴权热同步**：仓库采用 **Public 公开仓库（Apache-2.0 协议）**；内置同步子命令与 TUI 热重载快捷键，无需配置 `GITHUB_TOKEN` 即可拉取最新词典（`herdr-cn.toml` 预留 `sync_base_url` 支持自定义加速镜像前缀）。

### 3. 免 Fork 注入、版本保护与双工作流发布
- **源码组织**：仓库不保存 `herdrdev/herdr` 源码树，核心逻辑封装为独立的 `hover_cn` Rust 模块，对上游文件的少量挂载点采用基于唯一代码上下文片段的 **Hook Anchor** 脚本注入。
- **防误覆盖**：`herdr --version` 输出附带 `-cn` 标识，拦截 `herdr update` 自更新逻辑并给出友好提示，防止被官方原版覆盖。
- **双 GitHub Actions 工作流（均支持手动触发）**：
  1. **`build.yml`**（输入 `upstream_tag` + `cn_rev`，生成 Tag 如 `v0.9.5-cn.1`）：先执行严格的 `herdr` 源码 **Drift** 原文门禁与全词典 TOML 语法/唯一性静态校验，失配立即终止；通过后编译 `x86_64-unknown-linux-musl` 静态二进制。
  2. **`check-upstream.yml`**（云端与本地均可运行）：独立拉取 `codex` 开源源码及 `agy` / `claude` / `herdr` 官方机器可读文档巡检新增或变更命令，输出差异报告，不阻塞二进制构建。
- **精简 Release 附件命名**：
  - `herdr-linux-x64.tar.gz`（含定制编译的静态单文件 `herdr` 与 `LICENSE`）
  - `dicts.tar.gz`（发版当刻的离线词典快照包）
  - `SHA256SUMS`（校验和文件）

---

## 二、词典翻译规范与标准流程

### 1. 目标读者与文风标尺
- **读者定位**：对 Agent 有基础认知（理解上下文、模型、权限、Git 分支等概念）、但尚不熟悉具体工具命令的初学者。
- **文风要求**：核心名词优先对齐各工具官方简体中文文档；拒绝生硬机翻腔，也避免过度口语化，保持简练、通顺、准确的技术中文；通用技术专有名词（`Agent`、`MCP`、`Git`、`Worktree`、`Token`、`SSH` 等）保留英文原词。
- **字数约束**：
  - `zh`（核心短译，必填）：**4 ~ 10 个汉字**，不加句号，动宾直给，禁写“用于…”等冗余前缀；
  - `detail`（补充说明，选填）：**12 ~ 28 个汉字**，说明核心作用或生效场景；自解释词条直接留空；
  - `usage`（用法/快捷键，选填）：**25 列以内**，仅写最关键的参数签名或快捷键。

### 2. 标准参考样板
1. `[/add-dir] ｜ 向工作区添加目录 ｜ 允许当前会话读写项目目录之外的指定文件夹 ｜ /add-dir <路径>`
2. `[/compact] ｜ 压缩对话上下文 ｜ 将早期对话归纳为摘要以释放上下文空间，保留关键信息 ｜ /compact [保留重点]`
3. `[Blocked] ｜ 等待人工确认 ｜ Agent 已暂停，正在等待权限审批或问题回复 ｜ prefix+o 跳转处理`
4. `[New Worktree] ｜ 新建 Git Worktree ｜ 基于新分支创建独立工作目录，便于多任务并行开发 ｜ prefix+shift+g`
5. `[/exit] ｜ 退出当前程序 ｜ /exit`

### 3. 五步标准翻译流水线与仓库固化
1. **提取屏幕英文真值（定触发键）**：从源码或实机 TUI 提取真实屏幕英文原词（`herdr` 取指定版本源码，`codex` 取 `slash_command.rs`，`agy`/`claude` 结合实机菜单与英文文档确认）。
2. **查阅官方中英文文档**：
   - `herdr`：`herdr.dev/docs/` 与 `herdr.dev/zh-cn/docs/`（及仓库 `README.zh-CN.md`）；
   - `claude code`：`code.claude.com/docs/en/` 与 `code.claude.com/docs/zh-CN/`；
   - `agy`：`antigravity.google/docs/cli/reference.md` 英文镜像 + 仓库内置 `scripts/` 纯 Python 脚本直拉官网 `_astro/docs.<hash>.js` 静态中文语言包（WSL2 终端零浏览器依赖）；
   - `codex`：`github.com/openai/codex` 源码/文档 + `learn.chatgpt.com/zh-Hans/docs` 通用中文参考，无现成中文的斜杠命令理解后通顺自译。
3. **分层撰写译文**：按标准样板编写 `zh` / `detail` / `usage`。
4. **运行自动化门禁**：执行 TOML 语法、重复键及 `herdr` 源码 **Drift** 原文匹配校验。
5. **重点人工审阅**：初稿落盘后，单独提炼“无官方中文的自译项与多译法取舍项”集中把关。
- **防跳步固化**：将上述流程写入仓库 `AGENTS.md` 与专属技能 `.agents/skills/translate-dict/SKILL.md`，并在每个 `.toml` 词典头部记录参考文档 URL 与核验日期。

---

## 三、项目实施流程与 Skill 编排规划

采用 **标准主流程 → 多会话工单分支（Main Flow → Multi-session build）**。

```mermaid
flowchart TD
    Done1["✅ 已完成: /grill-with-docs<br/>(GLOSSARY.md + 3 篇 ADR 已落盘)"] --> Done2["✅ 已完成: /prototype<br/>(prototype_tui_hover.py 验证选定方案 B)"]
    Done2 --> Step0["1️⃣ 前置配置: /setup-matt-pocock-skills<br/>(初始化 Git 与 Issue Tracker 配置)"]
    Step0 -->|"Continue (留在同一会话保留一手上下文)"| Step1["2️⃣ 生成规格: /to-spec<br/>(汇总全部共识 + 确认测试 Seam)"]
    Step1 -->|"Continue (留在同一会话)"| Step2["3️⃣ 拆分工单图: /to-tickets<br/>(拆为带依赖边的纵向切片工单)"]
    Step2 -->|"阶段边界: /clear 后执行"| Exec{"4️⃣ 选择执行模式"}
    Exec -->|"方式 A (推荐): 自动并发编排"| ImpSpec["/implement-spec<br/>(子代理在独立 worktree 并行跑就绪工单 -> 集成自分支)"]
    Exec -->|"方式 B: 逐单手工推进"| Imp["/implement <工单><br/>(每完成一单 /clear 一次)"]
    ImpSpec --> Sub["底层自动协同技能:<br/>tdd · codebase-design · writing-for-agents · research · code-review"]
    Imp --> Sub
    Sub --> Step5["5️⃣ 收尾复盘: /retro<br/>(把踩坑点沉淀为自动化门禁与导航指针)"]
```

### 1. 阶段边界（Phase Boundaries）策略
- **在 `/to-tickets` 结束前保持 `Continue`（不 `/clear`）**：使 `/to-spec` 与 `/to-tickets` 直接消费完整的追问一手上下文（若接近 ~150k tokens 上限再按阶段边界执行带指令的 `/compact`）。
- **原型留档**：Git 仓库初始化后，按 `/prototype` 规范将 `prototype_tui_hover.py` 归档至独立的 `prototype/tui-hover` 分支作为一手参考，保持 `main` 分支干净。
- **`/to-tickets` 完成后切换上下文**：进入实现阶段时，使用 `/implement-spec` 派发全新上下文子代理并发构建，或 `/clear` 后逐单执行 `/implement`。

### 2. 各阶段使用的 Skill 清单

#### 显式调用的主流程命令
1. **`/setup-matt-pocock-skills`**：初始化仓库 Git 远端/本地环境，配置 Issue Tracker（GitHub Issues 或本地 `scratch/` Markdown）、分诊标签与 `docs/agents/` 规则索引。
2. **`/to-spec`**：汇总全部设计决策、User Stories 与预确认的测试 **Seam（接缝）**，生成规格文档并标记 `ready-for-agent`。
3. **`/to-tickets`**：将规格拆分为带 **阻塞依赖边（blocking edges）** 的纵向切片工单，参考切片方向：
   - **基建切片**（无阻塞）：仓库骨架、`AGENTS.md`、`.agents/skills/translate-dict/SKILL.md`、词典 Schema 静态校验工具；
   - **注入与漂移切片**（依赖基建）：`Hook Anchor` 注入脚本与 `herdr` 源码 **Drift** 门禁；
   - **客户端引擎切片**（依赖基建与注入）：`hover_cn` Rust 模块（`herdr-cn.toml`、`Hover Mode`、词边界与整行热区匹配、`Hover Bar` 降级排版、远端同步与 `herdr update` 拦截）；
   - **工作流与提取工具切片**（依赖注入与客户端引擎）：`build.yml`、`check-upstream.yml` 与 `agy` `_astro` 中文包提取脚本；
   - **四本词典切片**（仅依赖基建，4 单可并行）：`host.toml`、`agy.toml`、`claude.toml`、`codex.toml` 采集、查证、翻译与重点审阅清单输出。
4. **`/implement-spec`**（推荐）或 **`/implement`**：按工单依赖图执行实现。
5. **`/retro`**：首版跑通后复盘会话，优化仓库自动化检查、导航指针与 `CODING_STANDARDS.md`。

#### 实现阶段底层协同调用的专项 Skill
- **`writing-for-agents`**：指导 `AGENTS.md` 与内置翻译 Skill 的编写（控制常驻上下文开销、渐进式披露、明确可检查的完成判据）。
- **`codebase-design` + `tdd`**：围绕深模块接口与预确认 **Seam** 驱动词典解析、热区匹配、单行截断排版与锚点注入的红-绿测试循环。
- **`research`**：在词典工单中派发后台干净上下文子代理抓取一手源码与四家官方中英文档并落盘带引用的对照笔记。
- **`code-review`**：开启并行子代理从 **Standards**（编码规范与坏味道基线）和 **Spec**（规格符合度）双轴独立审查改动。
- **`pr` / `wizard`**：提 PR 时由 `pr` 组织变更说明；若遇仅人工可在网页端完成的配置步骤，按需触发 `wizard` 生成交互向导脚本。

---

## 四、已落盘工单图与模型分配策略

规格文档与 9 个纵向切片工单已发布于 `scratch/herdr-cn/`：
- 规格文档：[spec.md](../scratch/herdr-cn/spec.md)
- 工单目录：`scratch/herdr-cn/issues/01-*.md` ~ `09-*.md`

```mermaid
flowchart LR
    T01["01: 仓库基线与词典静态门禁<br/>Neon (Medium)"] --> T02["02: 悬停引擎核心曳光弹<br/>Carbon (High)"]
    T02 --> T03["03: Hover Mode 开关与远端同步<br/>Neon (Medium)"]
    T03 --> T04["04: Drift 门禁与 Hook Anchor 注入<br/>Carbon (High)"]
    T01 --> T05["05: Host Dictionary: herdr<br/>Argon (Medium)"]
    T01 --> T06["06: Agent Dictionary: agy<br/>Neon (Medium)"]
    T01 --> T07["07: Agent Dictionary: claude<br/>Neon (Medium)"]
    T01 --> T08["08: Agent Dictionary: codex<br/>Neon (High)"]
    T04 & T05 & T06 & T07 & T08 --> T09["09: 双工作流打包发布与巡检<br/>Neon (Medium)"]
```

### 1. 模型官方定位与思考强度原则
- **Gemini 4 Carbon（顶级旗舰推理攻坚，`agy` 最高支持 `High`）**：最强 Agentic Coding 与深度推理能力，专用于啃陌生第三方大型 Rust 源码挂载与高密度边界算法底座。
- **Gemini 4 Neon（前沿智能 + 快速端到端主力，支持至 `XHigh`）**：深度与效率的黄金平衡，作为默认主力模型承担绝大多数生产级工程模块、提取脚本、CI 工作流与中等规模词典翻译。
- **Gemini 4 Argon（100 万 Token Long decode 超长输出，`agy` 最高支持 `High`）**：专为多步骤工程与超长完整输出设计，用于全量扫描并一次性生成百余词条的大体积宿主词典，防止长输出中途省略或漏收。
- **思考强度选择**：全流程不使用 `Low`（避免漏看字数标尺与边界验收项）；常规明确规约工单统一用 **`Medium`**（共 6 单，配合静态门禁与自动化测试兜底，速度最快）；仅在硬核 Rust 算法/源码挂载（`02`、`04`）与无参考全量技术自译（`08`）上开启 **`High`**（共 3 单）；仅当无法使用 Carbon、改用 Neon 替代执行 `04` 时才需开启 **`XHigh`**。

### 2. 各工单「模型 + 思考强度」匹配表

| 工单文件 | 推荐模型 | 思考强度 | 匹配依据 |
| :--- | :--- | :--- | :--- |
| [01-repo-foundation-and-dict-static-gate.md](../scratch/herdr-cn/issues/01-repo-foundation-and-dict-static-gate.md) | **Gemini 4 Neon** | **`Medium`** | 规则已在规格中定死，多步端到端建仓、原型归档、`writing-for-agents` 翻译技能与静态门禁 TDD 用 `Medium` 兼顾精度与速度。 |
| [02-hover-engine-core-tracer-bullet.md](../scratch/herdr-cn/issues/02-hover-engine-core-tracer-bullet.md) | **Gemini 4 Carbon** | **`High`** | 核心算法底座（2D 东亚宽字符列映射、`Match Zone` 隔离、斜杠词边界防误触、整行热区、右起分段防半字截断），拉满 `High` 一次推演严密所有索引边界。 |
| [03-hover-mode-persistence-and-remote-sync.md](../scratch/herdr-cn/issues/03-hover-mode-persistence-and-remote-sync.md) | **Gemini 4 Neon** | **`Medium`** | 在 02 定型的接口上完成四态切换、独立配置持久化与免鉴权 HTTP 同步闭环，规约清晰，`Medium` 速度最快。 |
| [04-drift-gate-and-hook-anchor-injection.md](../scratch/herdr-cn/issues/04-drift-gate-and-hook-anchor-injection.md) | **Gemini 4 Carbon** | **`High`** *(若换 Neon 则 `XHigh`)* | 全项目最硬核工单：需通读陌生的 `herdr v0.9.5` 上游源码树，跨模块推演渲染帧、面板高度扣减、鼠标流与 `herdr update` 拦截锚点。 |
| [05-herdr-host-dictionary.md](../scratch/herdr-cn/issues/05-herdr-host-dictionary.md) | **Gemini 4 Argon** | **`Medium`** *(严筛 UI 串可 `High`)* | 词条体量最大，有 01 静态门禁检查字数，重点发挥 Argon 1M Token Long decode 一次性完整输出百余词条零遗漏。 |
| [06-agy-agent-dictionary-and-locale-fetcher.md](../scratch/herdr-cn/issues/06-agy-agent-dictionary-and-locale-fetcher.md) | **Gemini 4 Neon** *(备选 Argon)* | **`Medium`** | `_astro` 静态语言包提取路径已验证，编写提取脚本 + 二三十条内置命令机翻腔润色，`Medium` 游刃有余。 |
| [07-claude-agent-dictionary.md](../scratch/herdr-cn/issues/07-claude-agent-dictionary.md) | **Gemini 4 Neon** | **`Medium`** | 二十余条内置命令且有现成 `/docs/zh-CN/` 官方中文站直接对照，信息透明，`Medium` 最省时间。 |
| [08-codex-agent-dictionary.md](../scratch/herdr-cn/issues/08-codex-agent-dictionary.md) | **Gemini 4 Neon** | **`High`** | 唯一无斜杠命令官方中文的词典：需结合 Rust 源码行为全量自译，升至 `High` 更好拿捏初学者易懂、不口水且严合字数的分寸。 |
| [09-workflows-release-packaging-and-upstream-check.md](../scratch/herdr-cn/issues/09-workflows-release-packaging-and-upstream-check.md) | **Gemini 4 Neon** | **`Medium`** *(排错再切 `High`)* | 双手动 GitHub Actions 工作流（`build.yml` + `check-upstream.yml`）、精简包打包校验与使用文档收尾，规约明确。 |

### 3. 执行方式速查
- **逐单精准混用模型与强度**：`/clear` 后，每单用 `/model` 与 `/effort` 切至上表对应配置，执行 `/implement scratch/herdr-cn/issues/<NN>-....md`（`01` 完成后可在 `herdr` 多面板并发跑 `02` 与 `05`~`08`）。
- **一键自动并发编排**：若使用 `/implement-spec scratch/herdr-cn/spec.md`（子代理默认继承当前会话配置），建议主会话挂 **Gemini 4 Neon (`High`)** 或 **`Medium`**（如遇 `04` 复杂挂载瓶颈再单独切 **Gemini 4 Carbon (`High`)** 处理）。

