# 07: claude Agent Dictionary 内置斜杠命令采集与官方文档对齐翻译

**What to build:** 严格遵循仓库固化的五步翻译标准流程，产出 `claude code` 的 **Agent Dictionary**：采集 `claude code` 全部官方原生 **Built-in Slash Command**（排除自定义 Markdown 命令、技能与插件）的真实触发键与英文简介前缀，查阅 `claude code` 官方英文与简体中文文档核对每个命令的准确语义、参数格式及官方中文叫法，按面向具备基础代理概念初学者的简练技术中文完成三段式编写，通过词典静态门禁校验并输出重点审阅清单。

**Blocked by:** 01: 仓库基线、五步翻译规范技能与词典静态门禁

**Status:** ready-for-agent

- [ ] `claude` **Agent Dictionary** 准确绑定上游内置的 `claude` 代理类型标识，完整收录其官方原生 **Built-in Slash Command** 及英文简介前缀，不含用户自定义技能或插件命令。
- [ ] 头部完整记录官方英/中文文档地址与核验日期；所有译文对齐官方简体中文核心名词，遵守单行字数标尺与“自解释项免冗余补充说明”规则，100% 通过词典静态门禁校验。
- [ ] 产出清晰的重点审阅清单，列出官方中文尚未覆盖的新命令自译项或存在译法取舍的条目。
