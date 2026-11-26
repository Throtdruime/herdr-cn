# Herdr 中文悬停增强版（herdr-cn）

本上下文负责在不分叉维护上游源码仓库、不改动原英文界面排版的前提下，为指定版本的 `herdr` TUI 注入底部实时中文悬停释义能力，同时覆盖 `herdr` 宿主界面与多款编码代理的内置斜杠命令。

## Language

### 构建与漂移控制

**Upstream Release（上游版本）**:
`herdrdev/herdr` 官方发布的特定版本标签及其源码快照，是每次构建的唯一基准输入。
_Avoid_: 原版, 基线分支, 上游主干

**Hook Anchor（挂钩锚点）**:
**Upstream Release** 源码中用于接入 **Hover Bar** 能力的预期上下文位置。
_Avoid_: 补丁点, 魔改处

**Drift（上游漂移）**:
目标 **Upstream Release** 的源码无法精确匹配全部 **Hook Anchor** 或 **Host Dictionary** 预期原文的状态；一旦发生 **Drift**，构建在编译前立即终止。
_Avoid_: 合并冲突, 编译失败

### 悬停释义与词典模型

**Hover Bar（悬停译文栏）**:
固定在 TUI 界面最底部的一行无遮挡提示区，实时展示鼠标当前所指 **Hover Entry** 的中文释义与用法，不改变原界面英文文案与列宽。
_Avoid_: 悬浮气泡, 弹窗提示

**Hover Mode（悬停模式）**:
控制 **Host Dictionary** 与 **Agent Dictionary** 各自是否参与实时匹配的独立开关组合状态；当两者均关闭时 **Hover Bar** 收起归还屏幕高度。
_Avoid_: 翻译开关, 全局启用状态

**Host Dictionary（宿主词典）**:
收录 `herdr` 自身 TUI 界面元素（状态词、操作项、提示语）中文释义的词典。
_Avoid_: 全局词典, 系统语言包

**Agent Dictionary（Agent 词典）**:
针对单一外部编码代理（如 `agy`、`codex`、`claude`，以及未来扩展的 `opencode`、`deepseek harness` 等）独立维护的词典，仅收录该代理的 **Built-in Slash Command** 及其原版英文简介。
_Avoid_: 混合词典, 插件词典

**Built-in Slash Command（内置斜杠命令）**:
编码代理官方原生自带的以 `/` 开头的交互命令，明确排除用户额外安装的 Skill、Plugin 或自定义命令。
_Avoid_: 技能命令, 自定义斜杠命令

**Hover Entry（悬停词条）**:
**Host Dictionary** 或 **Agent Dictionary** 中的最小释义单元，定义触发匹配的屏幕英文文本、生效的 **Match Zone** 以及对应的中文简明释义。
_Avoid_: 替换规则, 字符串补丁

**Match Zone（匹配区域）**:
限定某条 **Hover Entry** 允许被鼠标命中的屏幕分区（如 `herdr` 框架区 vs 特定编码代理所在的终端面板区），用于防止代码输出误触并消解跨代理同名命令歧义。
_Avoid_: 全局扫描, 坐标框
