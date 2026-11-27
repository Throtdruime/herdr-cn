# herdr-cn

`herdr-cn` 是面向中文开发者的 `herdr` TUI 悬停释义增强版：在不分叉维护上游源码、不改动官方上游英文排版的前提下，在客户端最底部注入固定 1 行的 **Hover Bar（悬停译文栏）**，实时展示鼠标指向的 `herdr` 宿主界面元素与多款编码代理（`agy`、`claude`、`codex`）**Built-in Slash Command（内置斜杠命令）**的简明中文释义与用法。

## 核心特性

- **零版面破坏**：保留 `herdr` 官方上游英文文案与列宽，底部固定 1 行按 `[原词] ｜ 核心短译 ｜ 补充说明 ｜ 用法` 渲染，窄屏自动从右往左按段省略。
- **分区隔离防误触**：通过 **Match Zone** 严格隔离宿主框架区（**Host Dictionary**）与各编码代理终端面板区（**Agent Dictionary**），斜杠命令补全菜单行支持整行连续热区，普通代码路径与网址不会误触。
- **双路独立 Hover Mode**：宿主与代理两路开关独立控制；两路全关时 **Hover Bar** 彻底收起并归还 1 行屏幕高度。
- **零内嵌外置词典 + 免鉴权热同步**：二进制内不打包词典，运行时读取 `~/.config/herdr/dicts/`，支持一键免鉴权同步与自定义镜像前缀，也提供离线词典包 `dicts.tar.gz`。
- **客户端侧原生兼容远程连接**：使用 `herdr --remote` 连接官方上游远端服务时，无需改造远端即可在本机正常显示中文 **Hover Bar**。
- **防误覆盖保护**：版本号带有 `-cn` 定制标识，并拦截 `herdr update` 自更新子命令，防止误覆盖回官方上游英文版本。

---

## 快速安装（Linux x64 静态单文件）

每次 GitHub Release 均提供精简固定命名的三个附件：

- `herdr-linux-x64.tar.gz` — Linux x64 静态链接单文件 `herdr`
- `dicts.tar.gz` — 四本外置词典离线快照包（`host.toml`、`agy.toml`、`claude.toml`、`codex.toml`、`manifest.txt`）
- `SHA256SUMS` — 校验和文件

### 1. 下载并校验二进制

```bash
mkdir -p /tmp/herdr-cn-install && cd /tmp/herdr-cn-install

curl -fsSLO https://github.com/Throtdruime/herdr-cn/releases/latest/download/herdr-linux-x64.tar.gz
curl -fsSLO https://github.com/Throtdruime/herdr-cn/releases/latest/download/dicts.tar.gz
curl -fsSLO https://github.com/Throtdruime/herdr-cn/releases/latest/download/SHA256SUMS

sha256sum -c SHA256SUMS
```

### 2. 安装二进制与离线词典

```bash
# 安装至 ~/.local/bin（确保该目录在 PATH 中）
mkdir -p ~/.local/bin
tar -xzf herdr-linux-x64.tar.gz -C ~/.local/bin
chmod +x ~/.local/bin/herdr

# 解压离线词典至本地缓存目录（也可跳过此步，改用下方 herdr sync-dicts 在线同步）
mkdir -p ~/.config/herdr/dicts
tar -xzf dicts.tar.gz -C ~/.config/herdr/dicts

# 验证定制版本标识
herdr --version
```

---

## Hover Mode 快捷键与运行期控制

在 `herdr` TUI 中，使用 `herdr` 前缀键（默认 `prefix`）触发以下专属快捷键：

| 快捷键（默认） | 动作 | 说明 |
| :--- | :--- | :--- |
| `prefix + t` | 切换 **Hover Mode** | 按「宿主+代理 → 仅宿主 → 仅代理 → 全关」四态循环切换，自动持久化；**全关时底栏高度归零，归还全部终端行数** |
| `prefix + S` | 热同步并重载词典 | 免鉴权从公开仓库（或自定义镜像前缀）拉取最新词典并立即热重载到内存 |

> 提示：若开启了至少一路 **Hover Mode**，鼠标未命中词条时底栏保持 1 行并低调展示当前模式，避免终端高度频繁抖动；首次未同步词典时底栏会给出同步指引。

---

## 免鉴权词典同步（在线 / 自定义镜像 / 离线）

词典与程序完全解耦，日常补充新斜杠命令或润色译文无需重装二进制：

### 方式 A：CLI 子命令同步

```bash
# 默认从公开仓库 raw 地址免鉴权同步
herdr sync-dicts

# 临时指定国内镜像或自建静态地址前缀（目录需包含 manifest.txt 与 *.toml）
herdr sync-dicts --url https://your-mirror.example.com/herdr-cn/dicts
```

### 方式 B：TUI 内热同步

在 `herdr` 运行期间直接按 `prefix + S`，拉取校验通过后原子替换 `~/.config/herdr/dicts/` 并即时生效；若网络失败或远端文件校验不通过，自动保留现有本地词典缓存。

### 方式 C：纯离线环境部署

从 Release 页面下载 `dicts.tar.gz`，拷贝到目标机器后解压至 `~/.config/herdr/dicts/` 即可：

```bash
mkdir -p ~/.config/herdr/dicts
tar -xzf dicts.tar.gz -C ~/.config/herdr/dicts
```

---

## 独立配置文件说明

`herdr-cn` 使用完全独立的客户端配置文件 `~/.config/herdr/herdr-cn.toml`，**不会向官方上游 `herdr` 配置文件写入任何自定义字段**（切回官方上游 `herdr` 无任何配置告警）。

完整配置示例（均为默认值，按需修改）：

```toml
# 是否启用 herdr 宿主界面元素悬停释义
host_enabled = true

# 是否启用外部编码代理（agy / claude / codex 等）内置斜杠命令悬停释义
agent_enabled = true

# 在 herdr prefix 后按此键循环切换 Hover Mode（默认 "t"）
toggle_key = "t"

# 在 herdr prefix 后按此键热同步外置词典（默认 "S"）
sync_key = "S"

# 可选：自定义远端词典同步基础地址前缀（留空或注释则使用公开仓库默认地址）
# sync_base_url = "https://raw.githubusercontent.com/Throtdruime/herdr-cn/main/dicts"
```

---

## 维护与工作流说明

本仓库采用**免分叉锚点注入 + 双手动工作流拆分**架构（详见 [ADR-0003](docs/adr/0003-forkless-anchor-injection-and-split-workflows.md)）：

1. **构建发布工作流（`.github/workflows/build.yml`）**：纯手动触发（`workflow_dispatch`），输入 `upstream_version`（如 `v0.9.5`）与 `cn_rev`（如 `1`）。先跑通词典静态门禁与目标 **Upstream Release** 源码零 **Drift** 注入检查，全部通过后才编译 Linux x64 静态二进制并打包发布 `herdr-linux-x64.tar.gz`、`dicts.tar.gz` 与 `SHA256SUMS`。
2. **上游词条巡检工作流（`.github/workflows/check-upstream.yml`）**：纯手动触发，与二进制编译完全解耦。拉取 `codex` 开源源码及 `agy`、`claude`、`herdr` 官方机器可读文档，对比本地四本词典输出差异报告；单个站点超时或限流安全降级记录 `SKIPPED`，不阻塞其他站点巡检。

### 本地验证命令

```bash
# 1. 全量词典静态门禁
python3 scripts/check_dicts.py dicts

# 2. 针对本地上游源码快照执行零 Drift 检查（不修改源码目录）
python3 scripts/inject_upstream.py --upstream-dir /path/to/herdr-v0.9.5 --dicts-dir dicts --check-only

# 3. 运行全仓 Rust 与 Python 测试套件
cargo test
python3 -m unittest discover -s tests -v

# 4. 本地手动执行上游词条巡检
python3 scripts/check_upstream.py --dicts-dir dicts
```

## License

Apache-2.0
