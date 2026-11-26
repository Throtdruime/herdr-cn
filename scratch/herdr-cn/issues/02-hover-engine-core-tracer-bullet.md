# 02: 客户端悬停引擎核心曳光弹（外置词典加载、Match Zone 命中与 Hover Bar 降级渲染）

**What to build:** 打通客户端悬停引擎高层接缝的首条端到端纵向链路：支持从本地外置词典目录读取 **Host Dictionary** 与各 **Agent Dictionary**（当词典目录为空时在 **Hover Bar** 给出清晰的同步指引）；给定一帧二维屏幕字符网格（含东亚双列宽字符、宿主框架区及关联了不同代理类型的终端面板区）与鼠标坐标，引擎严格按 **Match Zone** 分区检索对应词典，长词条优先于短子词，执行普通词汇标识符边界与 **Built-in Slash Command** 防路径/网址误触过滤，对识别出的斜杠命令补全菜单行开启整行连续热区，并按 `[原词] ｜ 核心短译 ｜ 补充说明 ｜ 用法` 输出根据终端列宽从右往左分段省略的单行 **Hover Bar** 文本。

原型已验证的核心宽字符列宽与词边界不变量如下（摘自交互原型）：
```python
char_cols = 2 if east_asian_width in ("W", "F") else 1
left_ok_for_word = pos == 0 or not (prev_char.isalnum() or prev_char in "_-/")
left_ok_for_slash_cmd = pos == 0 or prev_char.isspace() or prev_char in BOX_CHARS
right_ok_for_slash_cmd = end == len(line) or next_char.isspace() or next_char in BOX_CHARS
```

**Blocked by:** 01: 仓库基线、五步翻译规范技能与词典静态门禁

**Status:** ready-for-agent

- [ ] 引擎不包含任何编译期内嵌词条，完全从指定的外置词典目录加载 **Host Dictionary** 与各 **Agent Dictionary**；目录缺失或为空时 **Hover Bar** 输出明确的词典同步提示。
- [ ] **Match Zone** 严格隔离：鼠标位于宿主界面区域时仅匹配 **Host Dictionary**；位于终端面板区域时仅匹配该面板当前识别出的代理类型所对应的 **Agent Dictionary**。
- [ ] 防误触与整行热区准确生效：面板内的文件路径、网址与代码标识符不会误触发释义；斜杠命令补全菜单行在整行有效列区间（含左侧命令、中间对齐空白与右侧简介）横向移动鼠标均稳定命中同一 **Hover Entry**。
- [ ] 单行 **Hover Bar** 严格按 `[原词] ｜ 核心短译 ｜ 补充说明 ｜ 用法` 排版，空可选段自动省去分隔符；列宽不足时依次整段省去“用法”、“补充说明”，极端窄屏下按东亚宽字符边界安全截断且无半字乱码。
- [ ] 客户端悬停引擎接缝上的自动化测试完整覆盖上述全部行为并全部通过。
