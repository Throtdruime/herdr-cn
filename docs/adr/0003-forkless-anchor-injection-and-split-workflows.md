---
status: accepted
---

# 免 Fork 锚点注入与构建/巡检双工作流拆分

公开仓库（Apache-2.0）不分叉维护 `herdrdev/herdr` 完整源码树，仅存放独立的 `hover_cn` Rust 模块、外置词典与自动化脚本；构建时拉取指定 **Upstream Release**，通过基于唯一代码片段的 **Hook Anchor** 脚本完成挂载注入（含版本号 `-cn` 标识与拦截 `herdr update` 防官方原版误覆盖），并将手动触发的 GitHub Actions 拆分为独立的 `build.yml` 与 `check-upstream.yml`。

## Considered Options

- **维护完整 Git Fork 或 `.patch` 行号补丁**：上游高频迭代时易因无关行号偏移产生大量合并噪音；**Hook Anchor** 仅在挂载上下文真实改变时触发快速失败。
- **单工作流串行捆绑外部文档抓取与编译**：外部 Agent 文档站点（`.md` 镜像 / `llms.txt`）若出现临时网络超时或云端 IP 限流，会无故阻断 `herdr` 二进制编译。

## Consequences

- `build.yml` 仅执行严格的 `herdr` 源码 **Drift** 门禁与词典静态语法校验，稳定产出 `x86_64-unknown-linux-musl` 静态二进制与 `dicts.tar.gz`。
- `check-upstream.yml`（及同名本地脚本）独立拉取 `codex` 源码与 `agy` / `claude` / `herdr` 官方机器可读文档输出词条差异报告，外部站点异常仅标记跳过而不影响二进制发布。
