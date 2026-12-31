# 扩展集成

`extensions` 文件夹用于存放 Zas 与其他软件的命令行集成入口。发布包与安装目录中默认包含：

```text
extensions\
├─ BandiView.exe
└─ extensions.md
```

扩展程序本身不直接显示图片，只负责把外部软件传入的命令行转发给 `zas.exe`，再由 Zas 的 `extensions` 模块解析并打开对应图片或压缩包内图片。

## 前提

`extensions` 中的转发程序通过环境变量 `PATH` 查找 `zas.exe`：

- 使用安装版时，安装器会自动把 Zas 安装目录加入当前用户 `PATH`。
- 使用便携版时，需要手动把 `zas.exe` 所在目录加入 `PATH`，或保持安装版已加入的 `PATH`。
- 修改 `PATH` 后，需要重新打开 Bandizip 等调用程序才能生效。
- 如果找不到 `zas.exe`，会弹出“未找到 zas.exe，请检查是否已将 Zas 安装目录加入环境变量 PATH”的提示。

## BandiView.exe

`extensions\BandiView.exe` 用于替代原版 `BandiView.exe`。当 Bandizip 调用 BandiView 查看压缩包内图片时，实际由 Zas 打开。

### 使用方式

1. 确认 `zas.exe` 可以在 `PATH` 中被找到，例如在终端执行：

   ```powershell
   where.exe zas.exe
   ```

2. 选择以下任意一种方式让 Bandizip 调用这个入口：
   - 将 `extensions\BandiView.exe` 复制到原 BandiView 安装位置，替换原版 `BandiView.exe`；
   - 或者在 Bandizip 的外部查看器/图片查看器设置中，将 BandiView 程序路径指向 Zas 安装目录下的 `extensions\BandiView.exe`。

3. 在 Bandizip 中启用“使用 BandiView 查看压缩包内图片”相关选项。

4. 在 Bandizip 中双击或预览压缩包内的图片，此时会启动 Zas，而不是原版 BandiView。

### 兼容的命令行

Bandizip 会按 BandiView 的格式传入类似下面的参数：

```text
BandiView.exe /open -p: -cp:1 -select:D:\mods\demo.jar\icon.png D:\mods\demo.jar
```

Zas 会：

- 识别 `/open` 和 `-select:`；
- 忽略 `-p:`、`-cp:1` 等无关选项；
- 把 `-select:` 拆分为压缩包路径 `D:\mods\demo.jar` 与包内图片路径 `icon.png`；
- 以“文件夹模式”打开该图片，默认只浏览它所在目录；
- 如果没有指定 `-select:`，只传入压缩包路径时按“整包浏览”打开。

### 注意事项

- 单独启动 `BandiView.exe` 且不带参数时，会打开 Zas 的欢迎窗口。
- 使用 `extensions\BandiView.exe` 时不需要重命名 `zas.exe`。
- 如果 Bandizip 没有使用 BandiView 选项，也可以直接把压缩包路径传给 Zas，或使用 `zas.exe "压缩包路径" "包内图片路径"` 的方式打开。
