# herdr-cn 使用指南

[← 返回项目介绍（README.md）](./README.md)

---

## 1. 快速安装（Linux x64 静态单文件）

每次 GitHub Release 均提供三个固定名称的附件：

- `herdr-linux-x64.tar.gz` — Linux x64 静态链接单文件 `herdr`
- `dicts.tar.gz` — 四本外置词典离线快照包（`host.toml`、`agy.toml`、`claude.toml`、`codex.toml`、`manifest.txt`）
- `SHA256SUMS` — 校验和文件

### 下载并校验

```bash
mkdir -p /tmp/herdr-cn-install && cd /tmp/herdr-cn-install

curl -fsSLO https://github.com/Throtdruime/herdr-cn/releases/latest/download/herdr-linux-x64.tar.gz
curl -fsSLO https://github.com/Throtdruime/herdr-cn/releases/latest/download/dicts.tar.gz
curl -fsSLO https://github.com/Throtdruime/herdr-cn/releases/latest/download/SHA256SUMS

sha256sum -c SHA256SUMS
```

### 安装二进制与离线词典

```bash
# 安装至 ~/.local/bin（确保该目录在 PATH 中）
mkdir -p ~/.local/bin
tar -xzf herdr-linux-x64.tar.gz -C ~/.local/bin
chmod +x ~/.local/bin/herdr

# 解压离线词典至本地缓存目录（也可跳过此步，改用下方 herdr sync-dicts 在线同步）
mkdir -p ~/.config/herdr/dicts
tar -xzf dicts.tar.gz -C ~/.config/herdr/dicts

# 验证定制版本标识（应包含 -cn 后缀）
herdr --version
```

---

## 2. 运行期快捷键与开关控制

在 `herdr` TUI 中，使用 `herdr` 前缀键（默认 `prefix`）触发以下专属快捷键：

| 快捷键（默认） | 动作 | 说明 |
| :--- | :--- | :--- |
| `prefix + t` | 切换 **Hover Mode** | 按「宿主+代理 → 仅宿主 → 仅代理 → 全关」四态循环切换，自动持久化；**全关时底栏高度归零，归还全部终端行数** |
| `prefix + S` | 热同步并重载词典 | 免鉴权从公开仓库（或自定义镜像前缀）拉取最新词典并立即热重载到内存 |

> 提示：若开启了至少一路开关，鼠标未命中词条时底栏保持 1 行并低调展示当前模式，避免终端高度频繁抖动；首次未同步词典时底栏会给出同步指引。

---

## 3. 免鉴权词典同步（在线 / 镜像 / 离线）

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

## 4. 独立配置文件说明

`herdr-cn` 使用完全独立的客户端配置文件 `~/.config/herdr/herdr-cn.toml`，**不会向官方原版 `herdr` 的 `config.toml` 写入任何自定义字段**（切回官方原版无任何配置告警）。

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

## 5. 手动添加或覆盖自定义词条

你可以随时在 `~/.config/herdr/dicts/` 目录下新建以 **`00-`** 开头的个人补充词典（例如 `00-custom-agy.toml`），`[meta]` 写明对应的 `kind` 与 `target`：

- 远端同步只更新 `manifest.txt` 中列出的官方词典文件，**不会删除或覆盖你的 `00-custom-*.toml`**；
- 因为引擎按文件名字母序加载，`00-` 开头的词条既可以补充自定义命令，也可以优先覆盖官方已有译文。

---

## 6. 维护与本地验证命令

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
