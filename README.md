<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="arte/zas-animado-fondo-oscuro.svg">
  <img src="arte/zas-animado.svg" width="360" alt="Zas">
</picture>

**双击，嗖的一下，图就开了。**

**Zas Plus** 是基于 [reiterstahl/zas](https://github.com/reiterstahl/zas) 的 Windows 图片查看器分支，重点补充简体中文界面、软件设计细节与功能增强优化。

[上游仓库](https://github.com/reiterstahl/zas) · [English](https://github.com/reiterstahl/zas/blob/main/README.md) · [Español](README.es.md)

</div>

## 本仓库增改了什么

本分支已同步上游 **Zas v1.5.2**（包含 SVG 支持、SVG 动画 CSS/SMIL、SVG 动画局部重绘与上传优化、SVG 性能优化与限制，以及动画重复播放控制），并在其之上做了以下改动：

### 1. 简体中文与表驱动多语言

- 新增 **简体中文** 界面：右键菜单、欢迎页提示、错误提示、设置项等文案均已汉化。
- 右键菜单新增「语言（Idioma / Language）」子菜单，可选：
  - 自动（跟随 Windows 界面语言，未匹配时回退英文）
  - Español
  - English
  - 简体中文
- 语言默认值通过配置文件 `config.toml` 的 `language` 设置；右键菜单中的切换只对当前会话生效。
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
- 仅修改 Windows 实现。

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

### 5. TOML 配置文件

- 类似 mpv，设置通过配置文件提供，没有设置窗口：
  - 默认路径：`%APPDATA%\Zas\config.toml`
  - 格式：TOML
  - 程序只在启动时读取，不会自动写回；修改后重新打开 Zas 生效
  - 可使用 `--config <路径>` 指定其他配置文件，或 `--no-config` 忽略配置文件
- 配置文件不存在时，首次启动会自动创建默认的 `config.toml`；配置文件解析失败时回退默认设置并在界面提示，不会阻止启动。
- 右键菜单保留窗口、背景、透明度、语言等即时操作，但只影响当前会话；旧版菜单中的“打开方式”和“开屏动画”设置改由配置文件控制。
- 右键菜单新增「设置」：使用系统默认程序打开当前使用的 `config.toml`；`--config` 指定的文件不存在时会先按默认模板创建，`--no-config` 时不打开并提示。
- 命令行支持 `--reset`：将 `config.toml`、`input.toml` 恢复为默认模板，删除注册表 `HKCU\Software\Zas` 下保存的窗口状态（以及旧版设置值），执行后直接退出，不打开窗口。
- 示例配置见仓库根目录的 `config.example.toml`。
- `zoom_animation`（默认 `true`）：是否启用缩放过渡动画；设为 `false` 时为梯度式缩放。
- `image_transition_duration`（默认 `150`）：图片切换过渡时长，单位毫秒，范围 `0`~`10000`；默认开启，设为 `0` 关闭过渡并直接切换图片。
- `auto_zoom_threshold`（默认 `512`）：自动缩放阈值，按图片长边判断；长边小于该值时放大到该值（最高 3200%，且不超过窗口可显示范围），长边大于等于该值时不自动缩放；设为 `0` 表示关闭自动缩放。
- `titleless`（默认 `false`）：是否默认去掉窗口标题栏；只移除标题栏，保留系统边框、窗口阴影和原生拖动边缘缩放能力。快捷键 `toggle_titleless` 可在当前会话临时切换，不写回配置文件。
- `show_title_app_name`（默认 `false`）：标题栏文件名后是否显示“ - Zas”；默认只显示文件名。
- `loop_gallery`（默认 `false`）：是否循环查看图片列表；关闭后上一张/下一张在首尾停止，打开后首尾循环。右键菜单的「循环查看图片列表」可临时切换当前会话状态，不写回配置文件。
- `repeat_animation`（默认 `"auto"`）：动画重复播放策略；`"auto"` 按图片自身行为，`"always"` 总是重复，`"once"` 只播放一次。右键菜单的「重复播放动画」可临时切换当前会话状态，不写回配置文件。
- `menu_theme`（默认 `"auto"`）：右键菜单主题；`"auto"` 跟随 Windows 深色/浅色模式，`"light"` 始终浅色，`"dark"` 始终深色。`auto` 模式下系统主题切换后无需重启，下次打开菜单即可生效；系统不支持时回退默认菜单样式。

#### 快捷键配置

- 默认路径：`%APPDATA%\Zas\input.toml`（与 `config.toml` 同目录）；文件不存在时首次启动会自动创建默认模板。
- 采用类似 mpv `input.conf` 的逐行格式（虽然扩展名是 `.toml`，但内容不是 TOML 表结构）：每行 `快捷键 函数 [参数]`，支持 `#` 注释；同一快捷键后出现的绑定覆盖前面的；文件中没有出现的快捷键不再绑定。
- 示例配置见仓库根目录的 `input.example.toml`，默认模板与原有硬编码快捷键行为一致。
- 命令：`quit`、`open`、`fullscreen`、`toggle_titleless`、`move <整数>`、`first`、`last`、`zoom <数值>`、`rotate`、`fit`、`actual_size`、`toggle_scale`、`toggle_info`、`menu`、`open_welcome`、`copy_file`、`copy_path`、`copy_name`、`show_in_folder`、`open_with <应用路径>`。
- 文件操作命令：`copy_file` 把当前图片文件本身复制到剪贴板（可在资源管理器中粘贴）；`copy_path` 复制完整路径；`copy_name` 复制包含扩展名的文件名；`show_in_folder` 在资源管理器中打开目录并选中文件；`open_with` 使用指定应用打开当前图片。
- 默认模板中 `Tab` 绑定 `toggle_info` 用于显示或隐藏图片信息面板；`Ctrl+C` 绑定 `copy_file`，其余文件操作命令默认未绑定，可按需自行加入 `input.toml`。
- `open_with` 的应用路径支持双引号包裹含空格的路径，例如 `Ctrl+Shift+E open_with "C:\Program Files\App\app.exe"`；`#` 只有不在引号内时才表示注释。
- 按键支持字母、数字、方向键、`ESC`、`ENTER`、`SPACE`、`HOME`、`END`、`PAGEUP`、`PAGEDOWN`、`BACKSPACE`、`F1`~`F24`、`+`/`-`、鼠标侧键 `MOUSE_BACK`/`MOUSE_FORWARD`、鼠标双击 `MOUSE_DOUBLE`、鼠标右键 `MOUSE_RIGHT`、滚轮 `WHEEL_UP`/`WHEEL_DOWN`，以及 `Ctrl+`、`Alt+`、`Shift+` 修饰键。
- 写错的快捷键或函数行会被忽略，并在启动时提示配置无效；其余有效行仍会生效。

#### 注册表状态

程序只会从注册表 `HKCU\Software\Zas` 读取以下自动状态，不用于保存常规配置：

- `Ventana`（`REG_BINARY`）：7 个 32 位整数，依次为窗口左、上、右、下坐标、是否最大化、内容区宽度、内容区高度；用于恢复上次窗口位置和大小。
- `ModoVentana`（`DWORD`）：上次使用的窗口模式（`1` 为窗口，`0` 为全屏）；仅当 `open_mode = "last"` 时读取。
- `Presentado`（`DWORD`）：是否已经显示过首次使用提示；首次使用后写入 `1`。

旧版设置值 `EfectoApertura`、`AlAbrir`、`Idioma`、`ColorFondo`、`Transparencia` 当前版本不再读取，只会在执行 `--reset` 时删除。其余用户设置（`language`、`open_mode`、`opening_effect`、`zoom_animation`、`image_transition_duration`、`auto_zoom_threshold`、`titleless`、`show_title_app_name`、`loop_gallery`、`repeat_animation`、`menu_theme`、`[background]`）均只从 `config.toml` 读取。

### 6. 32 位图像透明背景

- 右键菜单新增「透明背景」子菜单，支持 5 种模式：**网格背景**（默认）、**白色背景**、**黑色背景**、**忽略 alpha 通道**、**使用背景颜色**。
- 仅处理带透明通道的 32 位图像，合成效果只作用于图片矩形内部；窗口其余区域的背景颜色和透明度不受影响。
- 网格背景使用固定在窗口客户区坐标的棋盘格（15px 格子），不随图片缩放或平移而移动，只在图片矩形内裁剪显示；透明和半透明像素会叠加在网格之上，不透明像素保持不变。
- 白色、黑色、忽略 alpha 和自定义背景色模式按像素 alpha 通道合成，只作用于图片矩形内部。
- 该选项只影响当前会话，不写入 `config.toml` 或注册表，重新启动后恢复默认的网格背景。
- 切换模式后会重新加载当前图片、相邻图片、全尺寸版本和动画帧，保证显示结果一致；开屏动画和无 GPU 的 GDI 回退路径也会按窗口坐标对齐网格。

## 构建

需要 Windows MSVC 工具链、CMake 与 NASM。请确保 `nasm` 在 `PATH` 中（或放在仓库的 `tools\nasm` 目录）。

```powershell
cargo build -p zas --release
```

## 许可

沿用上游的 [LICENSE](LICENSE)。
