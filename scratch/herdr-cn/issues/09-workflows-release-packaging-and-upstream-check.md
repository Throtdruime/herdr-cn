# 09: 双手动 GitHub Actions 工作流（构建发布 + 上游词条巡检）与精简产物集成验证

**What to build:** 将全套代码模块、门禁工具与四本外置词典整合为开箱即用的公开仓库交付闭环：提供独立的上游词条巡检工具与手动触发工作流（自动拉取 `codex` 开源源码及 `agy`、`claude`、`herdr` 官方机器可读文档，对比仓库现有词典输出新增未收录或已变更命令差异报告；单个站点网络受限仅记录跳过，绝不绕过反爬）；同时提供手动触发的构建发布工作流（输入目标 **Upstream Release** 标签与定制修订号，先跑通全量真实词典静态门禁与 `v0.9.5` 源码零 **Drift** 注入检查，再编译 Linux x64 静态单文件，打包精简固定命名的 `herdr-linux-x64.tar.gz`、`dicts.tar.gz` 与 `SHA256SUMS` 发布至 GitHub Releases），并补齐面向用户的安装、开关控制与词典同步说明文档。

**Blocked by:** 04: Upstream Release 源码 Drift 严格门禁与客户端 Hook Anchor 注入, 05: herdr Host Dictionary 宿主界面词典采集、官方文档对齐与落盘, 06: agy Agent Dictionary 采集、静态中文包提取工具与翻译, 07: claude Agent Dictionary 内置斜杠命令采集与官方文档对齐翻译, 08: codex Agent Dictionary 内置斜杠命令采集与自译校准

**Status:** ready-for-agent

- [ ] 全量四本真实词典与 **Hook Anchor** 在本地针对目标 **Upstream Release**（`v0.9.5`）完整跑通静态门禁与零 **Drift** 注入检查，全仓测试套件全部绿灯。
- [ ] 构建发布工作流配置为纯手动触发（接收上游版本标签与定制修订号），严格先执行 **Drift** 与词典门禁再编译 Linux x64 静态二进制，产出的发布附件严格命名为 `herdr-linux-x64.tar.gz`、`dicts.tar.gz` 与 `SHA256SUMS`。
- [ ] 上游词条巡检工作流与本地脚本与构建流程完全解耦，可对比线上机器可读源与本地四本词典输出清晰的差异报告，遇网络超时或限流安全降级跳过而不报错崩溃。
- [ ] 仓库根目录说明文档清晰给出精简固定链接下载安装、独立配置文件说明、**Hover Mode** 快捷键切换与免鉴权词典热同步指南。
