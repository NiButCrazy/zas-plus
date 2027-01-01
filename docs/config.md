# Zas 配置指南

Zas Plus 采用类似 mpv 的配置文件方式，不提供设置窗口。配置只在启动时读取，**不会自动写回**；修改文件后需要重新启动 Zas 生效。右键菜单中的切换只影响当前会话（“准备第一张照片”例外，它会直接创建或删除系统计划任务并保存开关状态）。

## 配置文件位置

| 文件 | 默认路径 | 说明 |
|---|---|---|
| `config.toml` | `%APPDATA%\Zas\config.toml` | 持久设置，TOML 格式 |
| `input.toml` | `%APPDATA%\Zas\input.toml` | 快捷键绑定，mpv 风格逐行格式 |

- 配置文件不存在时，首次启动会自动创建默认模板。
- 使用 `--config <路径>` 时，读取指定 `config.toml`，并在其所在目录读取 `input.toml`。
- 使用 `--no-config` 时，忽略上述文件，使用内置默认配置和默认快捷键模板。
- 使用 `--reset` 时，把默认位置的 `config.toml`、`input.toml` 恢复为默认模板，删除注册表 `HKCU\Software\Zas` 保存的窗口状态，然后直接退出，不打开窗口。
- `config.toml` 语法错误时会回退默认设置并在界面提示；单个字段取值无效时回退该字段默认值。
- 右键菜单的“设置”包含四个子项：“应用配置”打开当前 `config.toml`，“按键映射”打开当前 `input.toml`，“配置目录”打开配置目录，“配置文档”会在配置目录覆盖生成 `config.example.toml`、`input.example.toml` 和 `config.md`，然后用系统默认程序打开 `config.md`；`--no-config` 下前两项不可用，配置目录和配置文档回退到默认配置目录。

## config.toml

### 配置项

| 配置项 | 默认值 | 可选值 / 范围 | 作用 | 示例 |
|---|---|---|---|---|
| `language` | `"auto"` | `"auto"`、`"es"`、`"en"`、`"zh-CN"` | 界面语言；`auto` 跟随 Windows 语言 | `language = "zh-CN"` |
| `open_mode` | `"last"` | `"last"`、`"fullscreen"`、`"window"` | 打开图片时的窗口模式；`last` 沿用上次/当前模式，`fullscreen` 始终全屏，`window` 始终以普通窗口打开并忽略上次最大化状态 | `open_mode = "window"` |
| `single_instance` | `true` | `true` / `false` | 是否只运行一个 Zas 实例；开启时再次启动会把图片路径交给已有窗口打开并激活它，关闭后可同时多开 | `single_instance = false` |
| `opening_effect` | `false` | `true` / `false` | 是否启用开屏展开动画 | `opening_effect = true` |
| `zoom_animation` | `true` | `true` / `false` | 是否启用缩放过渡动画 | `zoom_animation = true` |
| `image_transition_duration` | `150` | `0` ~ `10000`，单位毫秒 | 图片切换淡入淡出时长；`0` 关闭过渡 | `image_transition_duration = 200` |
| `auto_zoom_threshold` | `512` | 非负整数，长边像素 | 长边小于该值的图片自动放大；`0` 关闭 | `auto_zoom_threshold = 768` |
| `titleless` | `false` | `true` / `false` | 启动时去掉标题栏，保留系统边框和原生缩放 | `titleless = true` |
| `show_title_app_name` | `false` | `true` / `false` | 标题栏文件名后是否显示 ` - Zas` | `show_title_app_name = true` |
| `title_full_path` | `false` | `true` / `false` | 标题栏是否显示完整路径；默认只显示文件名，右键菜单或快捷键可临时切换 | `title_full_path = true` |
| `show_parent_folder` | `false` | `true` / `false` | 普通图片标题是否显示父目录名称，格式为 `父目录名称 > 文件名`；完整路径模式下不生效，压缩包图片保持 `压缩包名称 > 图片名称` | `show_parent_folder = true` |
| `loop_gallery` | `false` | `true` / `false` | 图片列表首尾是否循环；右键菜单可临时切换 | `loop_gallery = true` |
| `repeat_animation` | `"auto"` | `"auto"`、`"always"`、`"once"` | 动图 / SVG 动画重复策略；右键菜单可临时切换 | `repeat_animation = "once"` |
| `menu_theme` | `"auto"` | `"auto"`、`"light"`、`"dark"` | 右键菜单主题；`auto` 跟随系统深浅色 | `menu_theme = "dark"` |
| `sort_mode` | `"default"` | `"default"`、`"size"`、`"modified"`、`"explorer"` | 图片排序方式；`default` 自然名称升序，`size` 默认从大到小，`modified` 默认从新到旧，`explorer` 跟随资源管理器当前排序；右键菜单可临时切换 | `sort_mode = "modified"` |
| `sort_reverse` | `false` | `true` / `false` | 是否把当前排序结果倒序；与 `sort_mode` 叠加生效；右键菜单可临时切换 | `sort_reverse = true` |
| `background.color` | `"#16181D"` | `#RRGGBB` | 背景颜色 | `color = "#101216"` |
| `background.opacity` | `0` | `0` ~ `90` | 背景透明度，数值越大越透明 | `opacity = 20` |
| `background.titlebar_acrylic` | `false` | `true` / `false` | 是否给原生标题栏启用 Windows 11 亚克力背景；无标题栏和全屏模式不生效 | `titlebar_acrylic = true` |

说明：

- 右键菜单里的透明度、背景色、透明背景模式、语言、循环查看、动画重复、排序方式、倒序、信息面板、显示完整路径、压缩包整包浏览等切换只影响当前会话，不会写入 `config.toml`。
- 右键菜单“系统”子项的“准备第一张照片”会为当前用户创建名为 `Zas <用户名>` 的计划任务：在用户登录、Windows Defender 更新（事件 2000）或 Defender 服务启动（事件 5007，延迟 10 秒）时运行 `zas.exe --preparar`，让程序提前完成可执行文件扫描并立即退出，以缩短首次打开图片的耗时。关闭该项会删除计划任务；安装器安装完成后会执行一次 `--preparar` 预热，卸载时若任务处于启用状态会一并删除。`--reset` 也会删除该任务及其开关记录。
- `single_instance = true`（默认）时，再次启动 Zas 不会创建新窗口：如果命令行带了图片路径，会在已有窗口中打开该图片；没有带图片则仅把已有窗口恢复到前台。`--reset`、`--pintor`、`--tiempos` 会跳过单实例限制以方便维护和测量。
- `sort_mode = "explorer"` 会优先读取已打开的同名资源管理器窗口的排序列和方向；窗口未打开时回退到该文件夹保存的视图状态。当前支持名称、日期（直接读取 Windows Shell 的 `System.ItemDate`，与资源管理器一致）、类型、大小、修改时间、创建日期、标记（`System.Keywords`）、拍摄日期（`System.Photo.DateTaken`）、分辨率（`System.Image.Dimensions`）、分级（`System.Rating`）；若主排序列不受支持或读取失败，回退为默认自然名称升序。
- 启动提示会区分错误类型：`config.toml` 读取/语法错误会整份回退默认，字段值或类型无效只回退对应字段；`input.toml` 只忽略无效行，其余绑定继续生效。
- 存在配置或快捷键错误时，右上角会自动打开“配置错误”面板记录具体字段、行号和原因，右键菜单可随时重新显示或隐藏。
- `titleless` 也可用快捷键 `B`（默认）在当前会话临时切换。
- 标题栏默认只显示文件名；开启 `show_parent_folder` 后普通图片显示为 `父目录名称 > 图片名称`（例如 `pics > demo.png`），压缩包图片仍为 `压缩包名称 > 图片名称`。开启完整路径模式后显示绝对路径，压缩包内图片显示为 `压缩包完整路径 > 包内条目路径`；右键菜单“显示完整路径”或快捷键 `P`（默认）可临时切换当前会话状态，不会写回 `config.toml`。
- 右键菜单中显示的快捷键提示会跟随当前 `input.toml` 的实际生效绑定；改绑、覆盖或删除绑定后会自动变化，没有绑定时不显示快捷键。
- 支持直接查看 `ZIP`、`CBZ`、`JAR`、`ZIPX` 压缩包内的图片；单个压缩包参数默认打开第一张可识别图片并整包浏览，传入 `压缩包路径 包内路径` 时打开指定图片并默认浏览其所在目录，可在右键菜单切换“整包浏览”。
- `auto_zoom_threshold` 自动放大仍受最大缩放比例和窗口可显示范围限制。

### 完整示例

```toml
language = "zh-CN"
open_mode = "last"
single_instance = true
opening_effect = false
zoom_animation = true
image_transition_duration = 150
auto_zoom_threshold = 512
titleless = false
show_title_app_name = false
title_full_path = false
show_parent_folder = false
loop_gallery = false
repeat_animation = "auto"
menu_theme = "auto"
sort_mode = "default"
sort_reverse = false

[background]
color = "#16181D"
opacity = 0
titlebar_acrylic = false
```

## input.toml

### 基本语法

- 每行格式：`快捷键 命令 [参数]`，以空格分隔。
- 支持 `#` 注释；`#` 只有不在引号内时才作为注释起点。
- 同一快捷键重复绑定时，后面出现的覆盖前面的。
- 文件中没有出现的快捷键不会绑定；写错的按键、命令或参数会被忽略并在启动时提示，其余有效行仍会生效。
- 含空格的路径请用双引号包裹。

```text
ESC quit
Ctrl+O open
RIGHT move 1
q quit
Ctrl+Shift+E open_with "C:\Program Files\App\app.exe"
```

### 按键与修饰键

| 类型 | 写法 |
|---|---|
| 字母 / 数字 | `A` ~ `Z`、`0` ~ `9`、`NUMPAD0` ~ `NUMPAD9` |
| 方向键 | `LEFT`、`RIGHT`、`UP`、`DOWN` |
| 常用键 | `ESC`、`ENTER`、`SPACE`、`TAB`、`HOME`、`END`、`PAGEUP`/`PGUP`、`PAGEDOWN`/`PGDN`、`BACKSPACE`/`BACK`、`INSERT`/`INS`、`DELETE`/`DEL` |
| 功能键 | `F1` ~ `F24` |
| 符号键 | `+`/`PLUS`/`=`、`-`/`MINUS`/`_` |
| 鼠标 | `MOUSE_BACK`/`XBUTTON1`、`MOUSE_FORWARD`/`XBUTTON2`、`MOUSE_DOUBLE`/`DOUBLE_CLICK`/`LBUTTON_DOUBLE`、`MOUSE_RIGHT`/`RBUTTON`、`WHEEL_UP`、`WHEEL_DOWN` |
| 修饰键 | 前缀 `Ctrl+`、`Alt+`、`Shift+`，可组合，例如 `Ctrl+Shift+C`、`Alt+Plus` |

### 命令

| 命令 | 参数 | 作用 | 默认绑定 | 示例 |
|---|---|---|---|---|
| `quit` | 无 | 退出 Zas | `ESC` | `q quit` |
| `open` | 无 | 打开文件选择对话框 | `Ctrl+O` | `Ctrl+P open` |
| `fullscreen` | 无 | 切换全屏 / 窗口 | `F`、`F11` | `F11 fullscreen` |
| `toggle_titleless` | 无 | 切换无标题栏窗口（当前会话） | `B` | `B toggle_titleless` |
| `toggle_title_full_path` | 无 | 切换标题栏显示文件名 / 完整路径（当前会话） | `P` | `P toggle_title_full_path` |
| `move` | 整数 | 切换图片，正数向后、负数向前 | `RIGHT`、`PAGEDOWN`、`SPACE`、`MOUSE_FORWARD` 为 `move 1`；`LEFT`、`PAGEUP`、`BACKSPACE`、`MOUSE_BACK` 为 `move -1` | `Ctrl+RIGHT move 2` |
| `first` | 无 | 跳到第一张图片 | `HOME` | `HOME first` |
| `last` | 无 | 跳到最后一张图片 | `END` | `END last` |
| `zoom` | 数值 | 缩放图片，正数放大、负数缩小 | `+`、`=`、`WHEEL_UP` 为 `zoom 1`；`-`、`WHEEL_DOWN` 为 `zoom -1` | `Z zoom 0.5` |
| `rotate` | 无 | 顺时针旋转 90° | `R` | `R rotate` |
| `fit` | 无 | 回到自动适应窗口 | `0` | `0 fit` |
| `actual_size` | 无 | 切换到 100% 原始大小 | `1` | `1 actual_size` |
| `toggle_scale` | 无 | 在适应窗口与 100% 之间切换 | `MOUSE_DOUBLE` | `MOUSE_DOUBLE toggle_scale` |
| `toggle_info` | 无 | 显示或隐藏图片信息面板 | `TAB` | `TAB toggle_info` |
| `menu` | 无 | 打开右键菜单 | `MOUSE_RIGHT` | `MOUSE_RIGHT menu` |
| `open_welcome` | 无 | 在欢迎页打开文件选择对话框 | `ENTER` | `ENTER open_welcome` |
| `copy_file` | 无 | 复制当前图片文件到剪贴板 | `Ctrl+C` | `Ctrl+C copy_file` |
| `copy_path` | 无 | 复制当前图片完整路径 | 无 | `Ctrl+Shift+C copy_path` |
| `copy_name` | 无 | 复制当前图片文件名（含扩展名） | 无 | `Ctrl+Alt+C copy_name` |
| `show_in_folder` | 无 | 在资源管理器中打开所在目录并选中文件 | 无 | `Ctrl+Shift+R show_in_folder` |
| `open_with` | 应用路径 | 用指定应用打开当前图片 | 无 | `Ctrl+Shift+E open_with "C:\Program Files\App\app.exe"` |
| `open_config` | 无 | 用系统默认程序打开当前 `config.toml` | 无 | `F1 open_config` |
| `open_input_config` | 无 | 用系统默认程序打开当前 `input.toml` | 无 | `F2 open_input_config` |
| `open_config_dir` | 无 | 打开配置目录；`--no-config` 时回退默认配置目录 | 无 | `F3 open_config_dir` |
| `open_config_docs` | 无 | 在配置目录覆盖生成最新配置模板与文档，并打开 `config.md` | 无 | `F5 open_config_docs` |
| `open_install_dir` | 无 | 打开 Zas 安装目录（`zas.exe` 所在目录） | 无 | `F4 open_install_dir` |

### 默认模板

```text
ESC quit
Ctrl+O open
Ctrl+C copy_file
F fullscreen
F11 fullscreen
B toggle_titleless
P toggle_title_full_path
RIGHT move 1
PAGEDOWN move 1
SPACE move 1
LEFT move -1
PAGEUP move -1
BACKSPACE move -1
MOUSE_BACK move -1
MOUSE_FORWARD move 1
MOUSE_DOUBLE toggle_scale
MOUSE_RIGHT menu
WHEEL_UP zoom 1
WHEEL_DOWN zoom -1
HOME first
END last
+ zoom 1
= zoom 1
- zoom -1
R rotate
TAB toggle_info
0 fit
1 actual_size
ENTER open_welcome
# 配置文档相关命令（默认未绑定）：
# open_config                   # 打开 config.toml
# open_input_config             # 打开 input.toml
# open_config_dir               # 打开配置目录
# open_config_docs              # 覆盖生成并打开最新配置文档
```

## 命令行参数

| 参数 | 作用 | 示例 |
|---|---|---|
| `[图片路径]` | 启动后直接打开指定图片 | `zas.exe "E:\Pictures\demo.png"` |
| `[压缩包路径]` | 打开压缩包并浏览整包，默认显示第一张可识别图片 | `zas.exe "D:\comics\demo.cbz"` |
| `[压缩包路径] [包内图片路径]` | 打开压缩包内指定图片，默认浏览该图片所在目录 | `zas.exe "D:\mods\ExtendedAE.jar" "assets/logo.png"` |
| `--config <路径>` | 使用指定的 `config.toml`，并在同目录读取 `input.toml` | `zas.exe --config "D:\zas\config.toml"` |
| `--no-config` | 忽略配置文件，使用内置默认配置和默认快捷键模板 | `zas.exe --no-config` |
| `--reset` | 恢复默认配置模板、删除注册表窗口状态并退出 | `zas.exe --reset` |
| `--preparar` | 供计划任务调用：完成启动扫描预热后立即退出，不显示窗口 | `zas.exe --preparar` |

`--efecto`、`--pintor`、`--tiempos`、`--demora-gpu` 是启动性能测量和调试参数，普通使用无需配置。

## 与其他软件集成

发布包与安装目录中的 `extensions\BandiView.exe` 是命令行转发入口，可用于 Bandizip 等会按 BandiView 格式调用外部查看器的软件。它会从当前用户环境变量 `PATH` 中查找并调用 `zas.exe`；未找到时会提示检查 PATH。

它会原样转发以下参数：

```text
BandiView.exe /open -p: -cp:1 -select:<压缩包路径>\<包内图片路径> <压缩包路径>
```

Zas 会忽略 `-p:`、`-cp:1` 等无关选项，将 `-select:` 拆成压缩包路径与包内图片路径，并以文件夹模式打开；如果只传入压缩包路径，则以整包模式打开。该兼容逻辑集中在 `crates/zas/src/extensions/bandiview.rs`，后续其他软件的集成解析也放在 `extensions` 模块中。