---
name: translate-dict
description: "按五步标准流水线采集、查证并翻译 Host Dictionary 与 Agent Dictionary 词典。适用于新增或修改 dicts/*.toml、翻译 herdr 宿主界面元素或外部编码代理 Built-in Slash Command、或审校词典译文与字数标尺时。"
---

# 词典五步翻译标准流程

本技能规定维护 **Host Dictionary**（`dicts/host.toml`）与 **Agent Dictionary**（`dicts/<agent>.toml`）的强制执行顺序与质量标尺。所有术语遵循仓库根目录 `GLOSSARY.md`。

## 执行步骤

按以下五步依次执行，每步必须满足其完成判据后方可进入下一步。

### 1. 提取屏幕英文真值（定触发键）
- 从目标工具的一手源码或实机 TUI 屏幕提取真实显示的英文原词作为 `en` 触发键：
  - `herdr`：从目标 **Upstream Release** 源码中提取 TUI 固定界面元素（侧边栏、状态词、弹层与确认提示），排除命令行 `--help` 与动态用户文本。
  - `codex`：从官方开源仓库 `slash_command.rs` 提取原生 **Built-in Slash Command** 及英文简介前缀。
  - `agy` / `claude`：结合实机 `/` 补全菜单与官方英文参考文档确认原生 **Built-in Slash Command** 与 `en_desc_prefix`，严格排除用户自装的 Skill、Plugin 与自定义命令。
- **完成判据**：每条待译 **Hover Entry** 的 `en` 均已追溯至源码行或实机屏幕原词，且已剔除非内置扩展命令。

### 2. 查阅官方中英文文档（对齐核心名词）
- 依据下方「官方文档参考源」查阅目标工具的英文文档与官方简体中文文档，先理解命令/状态实际行为与参数签名，再对齐官方核心名词。
- 若官方中文存在生硬机翻腔，保留其核心名词并按技术中文重写表达；若某条命令无官方中文参考，在彻底理解其英文文档/源码行为后自译，并记入第 5 步审阅清单。
- **完成判据**：词典 `[meta]` 头部已填齐 `en_doc_url`、`zh_doc_url` 与当日 `verified_at`，每条词条的核心名词均已完成官方文档核对或标记为自译项。

### 3. 分层撰写三段译文
- 按下方「文风、保留词与字数标尺」及「词典 TOML Schema」编写 `zh`、`detail`、`usage`（及 **Agent Dictionary** 可选的 `en_desc_prefix`）。
- 自解释基础词条（如退出、清屏）将 `detail` 留空，使 **Hover Bar** 自动省去冗余分隔符。
- **完成判据**：全部词条均符合三段式字数/列宽标尺、技术词保留原则与单行无换行格式。

### 4. 运行自动化校验门禁
- 执行词典静态门禁：
  ```bash
  python3 scripts/check_dicts.py <dict.toml>
  ```
- 若当前为 **Host Dictionary**，同时核验全部 `en` 触发键在目标 **Upstream Release** 源码中零 **Drift** 精确存在。
- **完成判据**：静态门禁返回退出码 `0`（无任何 Schema、元数据、重复键、斜杠格式或字数/列宽报错）；**Host Dictionary** 同步达到零 **Drift**。

### 5. 输出重点人工审阅清单
- 在完成词典落盘与门禁校验后，单独输出一份精简审阅清单，集中列出两类条目供人工拍板：
  1. **无官方中文的自译项**（附英文原意与译法依据）；
  2. **改写官方生硬译法或存在多译法取舍的条目**（附备选译法与最终取舍理由）。
- **完成判据**：清单覆盖本轮全部自译与改写/取舍条目，无遗漏。

---

## 官方文档参考源

| 工具 | 词典类型与 `target` | 官方英文参考 | 官方中文参考方式 |
| :--- | :--- | :--- | :--- |
| `herdr` | `host` / `herdr` | `https://herdr.dev/docs/` 与指定版本源码 | `https://herdr.dev/zh-cn/docs/` 与仓库 `README.zh-CN.md` |
| `claude` | `agent` / `claude` | `https://code.claude.com/docs/en/` | `https://code.claude.com/docs/zh-CN/` |
| `agy` | `agent` / `agy` | `https://antigravity.google/docs/cli/reference.md` | 仓库 `scripts/` 纯 Python 脚本直拉官网 `_astro/docs.<hash>.js` 静态中文语言包（WSL2 纯终端，零浏览器依赖） |
| `codex` | `agent` / `codex` | `https://github.com/openai/codex` 源码（`slash_command.rs`）与文档 | `https://learn.chatgpt.com/zh-Hans/docs` 通用中文参考；无现成中文的斜杠命令理解后通顺自译 |

---

## 文风、保留词与字数标尺

- **目标读者**：具备基础 Agent 概念（理解上下文、模型、权限、Git 分支等），但刚上手具体工具命令的中文初学者。
- **文风**：简练、通顺、准确的技术中文；动宾直给，避免口水话与生硬机翻腔。
- **通用技术词保留英文**：`Agent`、`MCP`、`Git`、`Worktree`、`Token`、`SSH`、`PTY`、`TUI`、`CLI`、`PR`、`Diff`、`IDE` 等行业通用词直接保留英文原词，英文与汉字之间按常规留半角空格。
- **三段式字数与列宽标尺**（按东亚显示列宽计：全角/汉字占 2 列，半角 ASCII 占 1 列，对应 **Hover Bar** 单行预算）：
  - `zh`（核心短译，**必填**）：**4 ~ 10 个汉字**（8 ~ 20 显示列），包含汉字，结尾不加句号，直接给核心动作或含义（如 `压缩对话上下文`、`新建 Git Worktree`）。
  - `detail`（补充说明，**选填**）：**12 ~ 28 个汉字**（24 ~ 56 显示列），说明核心作用或生效场景；自解释词条留空或省略。
  - `usage`（用法/快捷键，**选填**）：**不超过 25 显示列**，仅写最关键的参数签名或快捷键。

### 标准参考样板
1. `[/add-dir] ｜ 向工作区添加目录 ｜ 允许当前会话读写项目目录之外的指定文件夹 ｜ /add-dir <路径>`
2. `[/compact] ｜ 压缩对话上下文 ｜ 将早期对话归纳为摘要以释放上下文空间，保留关键信息 ｜ /compact [保留重点]`
3. `[Blocked] ｜ 等待人工确认 ｜ Agent 已暂停，正在等待权限审批或问题回复 ｜ prefix+o 跳转处理`
4. `[New Worktree] ｜ 新建 Git Worktree ｜ 基于新分支创建独立工作目录，便于多任务并行开发 ｜ prefix+shift+g`
5. `[/exit] ｜ 退出当前程序 ｜ /exit`（自解释项省略 `detail`）

---

## 词典 TOML Schema

```toml
[meta]
kind = "host"                                # "host" | "agent"
target = "herdr"                             # host 为 "herdr"；agent 为上游 AgentKind（如 "agy" / "claude" / "codex"）
upstream_version = "v0.9.5"                  # kind = "host" 时必填；agent 可选
en_doc_url = "https://herdr.dev/docs/"       # 必填，http(s) URL
zh_doc_url = "https://herdr.dev/zh-cn/docs/" # 必填，http(s) URL（若确无官方中文填 "none"）
verified_at = "2026-11-26"                   # 必填，YYYY-MM-DD

[[entries]]
en = "Blocked"                               # 必填，词典内唯一；agent 词典必须为合法 /command
zh = "等待人工确认"                           # 必填，8..=20 显示列（4~10 汉字宽），含汉字，无结尾句号
detail = "Agent 已暂停，正在等待权限审批或问题回复" # 选填；非空时 24..=56 显示列（12~28 汉字宽）
usage = "prefix+o 跳转处理"                  # 选填；非空时 <= 25 显示列
# en_desc_prefix = "..."                     # 选填，仅 agent 词典用于斜杠补全菜单整行连续热区判定
```
