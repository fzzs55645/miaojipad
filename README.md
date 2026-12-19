# 秒记（MiaoJiPad）v1.0.0

轻量原生 Windows 记事本替代品：**Rust + OpenGL（GPU 渲染）**，单文件 exe（约 7 MB），无控制台窗口、无需安装任何运行库，双击秒开。

> 选型说明：采用与 Arke 一致的 “Rust + GPU 渲染” 路线（eframe / egui 0.38 + glow OpenGL）。未直接嵌入 Arke 的 GPUI 集成，因为 GPUI 的 Windows 后端依赖 D3D/DirectWrite，无法在交付前做模拟运行验证；OpenGL 版已在 Wine + Xvfb 下完成自动化模拟点击/输入/截图验收。

## 功能一览

| 分类 | 内容 |
| --- | --- |
| 文件 | 新建 `Ctrl+N`、打开 `Ctrl+O`（Windows 原生对话框）、保存 `Ctrl+S`、另存为 `Ctrl+Shift+S`、拖放文件打开、命令行传文件路径打开、退出 `Alt+F4` |
| 编辑 | 撤销 `Ctrl+Z`、重做 `Ctrl+Y` / `Ctrl+Shift+Z`、剪切/复制/粘贴/全选、`F5` 插入时间日期；连续打字 0.7 秒内自动合并为一次撤销，跨行不合并 |
| 查找替换 | `Ctrl+F` / `Ctrl+H` 呼出底部查找栏，`Enter` 循环下一个、`F3` / `Shift+F3` 上下跳转、单步替换、全部替换、区分大小写、`Esc` 关闭并回到编辑区；命中文字高亮显示并自动滚动到可见位置 |
| 编码 | 自动识别并保持原样保存：UTF-8、UTF-8 BOM、UTF-16 LE、UTF-16 BE、GB18030（含 GBK / GB2312）；无 BOM 的 UTF-16 也能启发式识别；GBK/GB18030 文件自动按 GB18030 解码，不乱码 |
| 换行符 | 自动识别 CRLF / LF 并保持原样保存，可在「文件 → 换行符」手动切换 |
| 格式 | 自动换行开关（关闭后单行横向滚动）、放大 `Ctrl+=`、缩小 `Ctrl+-`、恢复默认字号 `Ctrl+0`（10–40 号） |
| 视图 | 深色模式 |
| 安全 | 未保存更改时新建 / 打开 / 关闭窗口 / 退出都会弹出「保存更改？」确认；保存采用同目录临时文件 + 原子替换，避免写坏原文件；保存失败弹窗提示且不丢内容 |
| 状态栏 | 行列号、字符总数、编码、换行符、缩放比例、已修改标记、操作提示 |
| 字体 | 优先使用系统微软雅黑 / 等线 / 宋体，找不到则自动回退到内置的中文字体子集，中文永远可显示 |

## 快捷键速查

- `Ctrl+N` 新建　`Ctrl+O` 打开　`Ctrl+S` 保存　`Ctrl+Shift+S` 另存为
- `Ctrl+Z` 撤销　`Ctrl+Y` / `Ctrl+Shift+Z` 重做　`Ctrl+A` 全选
- `Ctrl+X` / `Ctrl+C` / `Ctrl+V` 剪切 / 复制 / 粘贴
- `Ctrl+F` 查找　`Ctrl+H` 替换　`F3` 下一个　`Shift+F3` 上一个　`Esc` 关闭查找栏
- `F5` 时间日期　`Ctrl+=` 放大　`Ctrl+-` 缩小　`Ctrl+0` 默认字号

## 自测记录（Wine 6.0 + Xvfb 模拟 Windows 环境，自动化点击/键盘/截图）

- 核心库 20 项单元测试全部通过（编码探测/编解码、换行、查找、替换、字符索引、撤销栈、原子写入等）
- GUI 实测通过：中英文输入、分段撤销/重做、全选/删除/撤销恢复、复制粘贴、F5 时间日期、查找循环跳转（含换行不泄漏成回车）、单步替换与全部替换、Esc 关闭查找栏后继续输入、菜单全部展开（文件/编辑/格式/视图/帮助/编码子菜单/换行符子菜单）、关于弹窗、深色模式、字号缩放、自动换行开关与横向滚动、未保存确认弹窗（保存/不保存/取消）、只读/路径失效时的错误弹窗、`Alt+F4` 拦截与退出、文件菜单退出
- 五种编码文件（UTF-8 / UTF-8 BOM / UTF-16 LE / UTF-16 BE / GB18030）打开、显示、编辑后保存的磁盘字节逐一核对无误
- 2.7 MB（3 万行 / 232 万字）大文件：字体初始化后加载仅约 40 ms，输入、撤销、查找并滚动定位均正常

自测中发现并已修复的问题：
1. 时区数据库异常时 `chrono::Local` 会 panic → 改用 Win32 `GetLocalTime`，纯算术兜底，绝不崩溃
2. 查找栏按回车后残留回车事件泄漏到编辑器，把刚找到的选中文本替换成空行 → 清除残留事件，并让焦点留在查找栏支持连按回车循环
3. 从查找栏跳转时 egui 不绘制选区 → 自行绘制半透明命中高亮
4. 焦点在查找栏时命中位置不滚动 → 增加自动滚动到选区
5. `Ctrl+Shift+S`、`Shift+F3`、`Ctrl+Shift+Z` 被不带 Shift 的匹配抢先触发 → 调整快捷键匹配顺序
6. 编辑区按 `Esc` 导致焦点丢失、快捷键失效 → 接管 Esc 并恢复焦点
7. 菜单打开时 Esc 被编辑器吞掉 → 弹出层打开时不再拦截快捷键
8. 关闭“自动换行”后仍然折行 → 自定义排版器在关闭换行时强制无限宽排版
9. 撤销把跨行输入合并成一大步 → 跨换行不再合并

## 已知说明

- 打开 / 另存为对话框使用系统原生文件对话框（rfd / IFileDialog）。Wine 6.0 的该对话框组件不完整，无法在模拟环境完成“点确定返回路径”的闭环；对话框弹出与取消返回已在模拟环境验证，确定后的读写逻辑由命令行打开 + `Ctrl+S` 直接保存路径完整验证。
- 运行需要系统具备 OpenGL 2.0+ 显卡驱动（Windows 10/11 正常显卡驱动均满足，你的 RTX 4080 无压力）。

## 从源码构建

```powershell
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# 产物：target/x86_64-pc-windows-gnu/release/miaojipad.exe
cargo test -p miaojipad-core --release
```

源码结构：`core/`（无界面核心逻辑 + 单元测试）、`app/`（egui 界面、字体、图标、日志）。
> （注：部分内容由豆包 AI 生成）

## 许可证

本项目采用 [MIT License](LICENSE) 开源。

## 第三方组件与字体声明

- GUI / 渲染：eframe / egui 0.38（MIT OR Apache-2.0）、glow（Apache-2.0 OR MIT）、winit（Apache-2.0 OR MIT）
- 其他依赖：encoding_rs（Apache-2.0 OR MIT）、rfd（MIT）、arboard（MIT OR Apache-2.0）、windows-sys（MIT OR Apache-2.0）
- 内置回退字体 `app/assets/cjk_subset.ttf`：**文泉驿微米黑（WenQuanYi Micro Hei）** 的子集，按 Apache License 2.0 / GPLv3（含字体嵌入例外）授权，仅用于在系统缺少中文字体时保证中文可显示。
