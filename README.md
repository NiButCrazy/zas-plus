<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="arte/zas-animado-fondo-oscuro.svg">
  <img src="arte/zas-animado.svg" width="360" alt="Zas">
</picture>

**双击，嗖的一下，图就开了。**

**Zas Plus** 是基于 [reiterstahl/zas](https://github.com/reiterstahl/zas) 的 Windows 图片查看器分支，重点补充简体中文界面、欢迎页动画细节与 Windows 构建优化。

[上游仓库](https://github.com/reiterstahl/zas) · [English](https://github.com/reiterstahl/zas/blob/main/README.md) · [Español](README.es.md)

</div>

## 本仓库增改了什么

本分支已同步上游 **Zas v1.4.0**（包含 SVG 支持），并在其之上做了以下改动：

### 1. 简体中文与表驱动多语言

- 新增 **简体中文** 界面：右键菜单、欢迎页提示、错误提示、设置项等文案均已汉化。
- 右键菜单新增「语言（Idioma / Language）」子菜单，可选：
  - 自动（跟随 Windows 界面语言，未匹配时回退英文）
  - Español
  - English
  - 简体中文
- 语言选择会写入注册表保存。
- 多语言采用**表驱动**设计，而不是层层嵌套的条件判断：
  - `Idioma::OPCIONES` 集中定义菜单顺序；
  - `LENGUAS` 表集中管理每种语言的显示名、Windows 语言 ID、文案、DirectWrite 字体和区域设置；
  - 新增语言只需添加对应的 `Textos` 文案表和一行 `LENGUAS` 表项。
- 中文界面使用 `Microsoft YaHei UI` / `zh-CN` 作为 DirectWrite 字体与区域设置。

相关文件：`crates/zas/src/idioma.rs`、`menu.rs`、`preferencias.rs`、`gpu.rs`。

### 2. Windows 欢迎页 logo 淡入

- 在未打开图片的欢迎页中，**Z、a、s 字母图形与下方提示语一起淡入**，时长为 **0.4 秒**，使用 ease-out 曲线。
- 通过 Direct2D 图层（`PushLayer` / `PopLayer`）统一控制整体透明度，避免字母 **a** 因圆环与竖线两笔重叠、在半透明阶段出现颜色叠加、比其他字母更实的问题。
- 仅在欢迎页且系统开启动画时生效；打开照片后的路径不创建图层，动画结束后回到原有绘制路径。
- 仅修改 Windows 实现，macOS 未改动。

相关文件：`crates/nucleo/src/marca.rs`、`crates/zas/src/app.rs`、`crates/zas/src/gpu.rs`。

### 3. Windows MSVC 构建修复

- 修复使用 MSVC 构建时出现的链接警告：

  ```text
  LNK4098: 默认库“LIBCMTD”与其他库的使用冲突
  ```

- 原因：`turbojpeg-sys` 通过 CMake 构建 bundled libjpeg-turbo，MSVC 下默认使用静态 CRT（`/MTd`），与 Rust 及 `libwebp-sys` 使用的动态 CRT 冲突。
- 解决方法：`.cargo/config.toml` 让 MSVC 的 CMake 构建自动加载 `tools/msvc-crt-dll.cmake`，强制 `WITH_CRT_DLL=ON` 并设置 `CMAKE_MSVC_RUNTIME_LIBRARY` 为动态 CRT（Debug 使用 `/MDd`，Release 使用 `/MD`）。

### 4. 应用图标

- 更新 Windows 应用图标 `arte/zas.ico`。

## 构建

需要 Windows MSVC 工具链、CMake 与 NASM。请确保 `nasm` 在 `PATH` 中（或放在仓库的 `tools\nasm` 目录）。

```powershell
cargo build -p zas --release
```

## 许可

沿用上游的 [LICENSE](LICENSE)。
