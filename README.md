<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="arte/zas-animado-fondo-oscuro.svg">
  <img src="arte/zas-animado.svg" width="360" alt="Zas">
</picture>

**双击，嗖的一下，图就开了。**

**Zas Plus** 是基于 [reiterstahl/zas](https://github.com/reiterstahl/zas) 的 Windows 10+ x64 图片查看器分支，保留轻量快速的原生查看体验，并补充简体中文界面、配置文件与快捷键系统、图片排序、单实例模式及一系列 UI 交互优化。

[上游仓库](https://github.com/reiterstahl/zas) · [配置指南](docs/config.md) · [更新日志](docs/CHANGELOG.md)

</div>

## 新增功能

| 功能 | 说明 |
| --- | --- |
| 简体中文界面 | 菜单、欢迎页、错误提示、信息面板均支持简体中文，可按系统语言或配置选择。 |
| 图片排序 | 支持默认自然名称、文件大小、修改时间，以及 🧭 **跟随资源管理器**（`explorer`）；跟随模式支持名称、日期、类型、大小、修改时间、创建日期、标记、拍摄日期、分辨率、分级 10 种排序方式。提供倒序开关，右键菜单可临时切换当前会话排序方式。 |
| 单实例模式 | 默认只运行一个窗口；再次打开图片会转交给已有窗口并自动激活，可在 `config.toml` 中关闭以支持多开。 |
| 配置与快捷键 | `config.toml` 控制持久设置，支持 `--config` / `--no-config` / `--reset`；`input.toml` 以 mpv 风格逐行格式自定义快捷键与文件/配置操作命令。 |
| 配置错误面板 | 区分 `config.toml` 整份回退、单项配置无效与 `input.toml` 单行无效，展示具体字段、行号和原因；可在右键菜单重新打开。 |
| 无标题栏窗口 | `titleless` 只移除标题栏，保留系统边框、阴影和原生缩放，顶部收成与左右一致的细边框；`show_title_app_name` 可选是否显示 ` - Zas` 标题后缀。 |
| 右键菜单主题 | 支持跟随系统深浅色，也可在配置中固定浅色或深色。 |
| 透明背景模式 | 32 位透明图片支持棋盘格、白、黑、忽略 alpha、背景色 5 种合成方式。 |
| 图片切换与预加载 | 线性淡入淡出切换，默认 150ms 可配置；提前预加载相邻图片并预热纹理。 |
| 翻页按钮与 Toast | 鼠标移到视口边缘显示上一张/下一张按钮，首尾边界弹出 Toast；可选循环查看。 |
| 图片信息面板 | `Tab` 切换左上角信息面板，展示文件名、格式、尺寸、大小、修改时间、颜色模式，以及相机、镜头、拍摄时间、光圈、快门、ISO、焦距、曝光补偿等 EXIF 参数。 |
| 动画与缩放 | 可配置开屏动画、缩放过渡与小图自动放大阈值，并可配置动图 / SVG 动画的重复播放策略。 |
| 构建与发布 | 仅保留 Windows x64 构建；推送 `v*` 标签时按 `docs/CHANGELOG.md` 生成发布说明并发布 Plus 命名安装包与便携包。安装器按用户安装、无需管理员权限，支持简体中文 / English / Español。 |

## 与上游的区别

| 项目 | 上游 Zas v1.5.2 | 本仓库 Zas Plus |
| --- | --- | --- |
| 支持平台 | 多平台实现 | 仅 Windows 10+ x64 |
| 界面语言 | 西班牙语 / 英语 | 额外支持简体中文，并改为表驱动多语言 |
| 配置方式 | 右键菜单设置为主 | 持久设置读取 `config.toml`，快捷键读取 `input.toml`，菜单仅保留当前会话操作；支持 `--config` / `--no-config` / `--reset` |
| 标题栏 | 系统默认标题栏 | 可配置 `titleless` 无标题栏，并可选是否显示 ` - Zas` 后缀 |
| 菜单外观 | 未提供主题选项 | `menu_theme` 支持 `auto` / `light` / `dark` |
| 图片切换 | 直接切换 | 可配置线性淡入淡出过渡，并预加载相邻图片与纹理 |
| 图片排序 | 仅按名称排序 | 支持默认、大小、修改时间、**跟随资源管理器**四种方式及倒序；跟随模式支持 10 种 Shell 排序方式（名称、日期、类型、大小、修改时间、创建日期、标记、拍摄日期、分辨率、分级），并在后台读取与重排 |
| 信息与叠加 UI | 无信息面板与视口按钮 | EXIF 信息面板、翻页按钮、Toast、配置错误面板，以及独立 UI 组件库 |
| 透明背景 | 棋盘格显示 | 5 种透明背景合成模式，可随会话切换 |
| 动图 / 缩放 | 固定行为 | 缩放动画、自动缩放阈值、循环查看、动画重复策略可配置 |
| 快捷键与文件操作 | 固定快捷键 | `input.toml` 自定义快捷键，并新增复制路径/文件名、资源管理器定位、打开方式、打开配置文件/目录等命令 |
| 发布产物 | 上游官方发布 | Plus 命名安装包 `Instalar-Zas-Plus-*.exe` 与便携包，应用显示名仍为 Zas，安装器支持多语言 |

## 配置

默认配置位于 `%APPDATA%\Zas\`：

- `config.toml`：界面语言、开窗模式、单实例、窗口外观、背景、动画、排序等持久设置。
- `input.toml`：快捷键与文件/配置操作命令绑定。

配置文件只在启动时读取，程序不会自动写回；右键菜单中的切换仅影响当前会话。支持 `--config <路径>`、`--no-config` 与 `--reset`。

详见 [配置指南](docs/config.md)，完整示例见 [config.example.toml](config.example.toml) 与 [input.example.toml](input.example.toml)。

## 构建

需要 Windows MSVC 工具链、CMake 与 NASM，并确保 `nasm` 在 `PATH` 中（或放在 `tools\nasm`）；打包完整发布产物还需要 NSIS 与 Python。

```powershell
cargo build -p zas --release
```

GitHub Actions 会在 Windows 环境运行核心与应用测试，构建 `zas` 与 `medidor`，生成许可证文件，并打包 NSIS 安装器与便携 zip。

## 许可

采用 GPL-3.0-only 许可，沿用上游的 [LICENSE](LICENSE)。
