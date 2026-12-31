//! 用户可在 `%APPDATA%\Zas\input.toml` 配置的快捷键表，采用 mpv 风格逐行格式。

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

const TEMPLATE: &str = include_str!("../../../input.example.toml");

/// 快捷键可以执行的命令。
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Quit,
    Open,
    Fullscreen,
    ToggleTitleless,
    Move(isize),
    First,
    Last,
    Zoom(f64),
    Rotate,
    Fit,
    ActualSize,
    ToggleScale,
    ToggleInfo,
    Menu,
    OpenWelcome,
    CopyFile,
    CopyPath,
    CopyName,
    ShowInFolder,
    OpenWith(String),
    OpenConfig,
    OpenInputConfig,
    OpenConfigDir,
    OpenConfigDocs,
    OpenInstallDir,
    ToggleTitleFullPath,
}

/// 规范化后的按键，不包含修饰键。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Letter(char),
    Digit(u8),
    Function(u8),
    Escape,
    Enter,
    Space,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Backspace,
    Tab,
    Insert,
    Delete,
    Plus,
    Minus,
    MouseBack,
    MouseForward,
    MouseDouble,
    MouseRight,
    WheelUp,
    WheelDown,
}

/// 可绑定快捷键的鼠标操作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Back,
    Forward,
    Double,
    Right,
    WheelUp,
    WheelDown,
}

/// 一个完整的快捷键组合。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct KeyChord {
    key: Key,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

impl KeyChord {
    fn matches(&self, pressed: &KeyChord) -> bool {
        if self.key != pressed.key || self.ctrl != pressed.ctrl || self.alt != pressed.alt {
            return false;
        }
        // `+`/`-` 在不同键盘布局上可能需要 Shift，默认忽略这两个键的 Shift 状态。
        matches!(self.key, Key::Plus | Key::Minus) || self.shift == pressed.shift
    }

    /// 将快捷键组合格式化为右键菜单显示的文本。
    fn label(&self) -> String {
        let mut text = String::new();
        if self.ctrl {
            text.push_str("Ctrl+");
        }
        if self.alt {
            text.push_str("Alt+");
        }
        if self.shift {
            text.push_str("Shift+");
        }
        text.push_str(&key_label(self.key));
        text
    }
}

fn key_label(key: Key) -> String {
    match key {
        Key::Letter(c) => c.to_string(),
        Key::Digit(n) => n.to_string(),
        Key::Function(n) => format!("F{n}"),
        Key::Escape => "Esc".into(),
        Key::Enter => "Enter".into(),
        Key::Space => "Space".into(),
        Key::Left => "Left".into(),
        Key::Right => "Right".into(),
        Key::Up => "Up".into(),
        Key::Down => "Down".into(),
        Key::PageUp => "PageUp".into(),
        Key::PageDown => "PageDown".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::Backspace => "Backspace".into(),
        Key::Tab => "Tab".into(),
        Key::Insert => "Insert".into(),
        Key::Delete => "Delete".into(),
        Key::Plus => "+".into(),
        Key::Minus => "-".into(),
        Key::MouseBack => "Mouse Back".into(),
        Key::MouseForward => "Mouse Forward".into(),
        Key::MouseDouble => "Double Click".into(),
        Key::MouseRight => "Right Click".into(),
        Key::WheelUp => "Wheel Up".into(),
        Key::WheelDown => "Wheel Down".into(),
    }
}

#[derive(Clone, Debug, Default)]
struct Keymap {
    bindings: Vec<(KeyChord, Action)>,
}

impl Keymap {
    fn find(&self, pressed: &KeyChord) -> Option<Action> {
        self.bindings
            .iter()
            .rev()
            .find(|(chord, _)| chord.matches(pressed))
            .map(|(_, action)| action.clone())
    }

    /// 查找某个动作当前实际生效的第一个快捷键，并格式化为菜单文本。
    fn shortcut_label(&self, action: &Action) -> Option<String> {
        self.bindings.iter().find_map(|(chord, bound)| {
            if bound != action {
                return None;
            }
            (self.find(chord).as_ref() == Some(action)).then(|| chord.label())
        })
    }
}

/// 逐行解析结果；错误行会被跳过，其余有效行仍然生效。
#[derive(Debug)]
struct Parsed {
    keymap: Keymap,
    errors: Vec<String>,
}

static KEYMAP: OnceLock<Keymap> = OnceLock::new();
static ERRORES: OnceLock<Vec<String>> = OnceLock::new();
static ARCHIVO: OnceLock<Option<PathBuf>> = OnceLock::new();

/// 加载快捷键配置。`config_path` 为 `--config` 时，`input.toml` 放在同一目录。
pub fn iniciar(config_path: Option<&Path>, no_config: bool) {
    let archivo = if no_config { None } else { input_path(config_path) };
    let _ = ARCHIVO.set(archivo);
    let (keymap, errors) = load(config_path, no_config);
    let _ = KEYMAP.set(keymap);
    let _ = ERRORES.set(errors);
}

/// 快捷键配置文件路径；文件不存在时生成默认模板。使用 `--no-config` 时没有配置文件。
pub fn archivo_para_editar() -> Option<PathBuf> {
    let ruta = ARCHIVO.get()?.as_ref()?.clone();
    if !ruta.exists() {
        crear_por_defecto(&ruta).ok()?;
    }
    Some(ruta)
}

/// 快捷键配置的解析错误列表，供启动后的界面提示和错误面板使用。
pub fn errors() -> &'static [String] {
    ERRORES.get().map(Vec::as_slice).unwrap_or(&[])
}

/// 恢复默认快捷键模板；`--reset` 时调用。
pub fn restablecer() -> bool {
    let Some(path) = default_path() else { return false };
    crear_por_defecto(&path).is_ok()
}

fn default_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("Zas").join("input.toml"))
}

fn input_path(config_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = config_path {
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        return Some(parent.join("input.toml"));
    }
    default_path()
}

fn load(config_path: Option<&Path>, no_config: bool) -> (Keymap, Vec<String>) {
    if no_config {
        return (parse(TEMPLATE).keymap, Vec::new());
    }
    let Some(path) = input_path(config_path) else {
        return (parse(TEMPLATE).keymap, Vec::new());
    };
    let nombre = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "input.toml".into());
    match fs::read_to_string(&path) {
        Ok(text) => {
            let parsed = parse(&text);
            let errors = parsed
                .errors
                .into_iter()
                .map(|error| format!("{nombre}：{error}"))
                .collect();
            (parsed.keymap, errors)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if crear_por_defecto(&path).is_err() {
                return (
                    parse(TEMPLATE).keymap,
                    vec![format!("{nombre}：无法创建默认快捷键配置")],
                );
            }
            (parse(TEMPLATE).keymap, Vec::new())
        }
        Err(e) => (parse(TEMPLATE).keymap, vec![format!("{nombre}：无法读取：{e}")]),
    }
}

fn crear_por_defecto(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, TEMPLATE)
}

fn map() -> &'static Keymap {
    KEYMAP.get_or_init(|| parse(TEMPLATE).keymap)
}

/// 获取某个快捷键动作当前实际生效的快捷键文本；未绑定时返回 `None`。
pub fn shortcut_label(action: &Action) -> Option<String> {
    map().shortcut_label(action)
}

/// 根据当前按下的虚拟键和修饰键查找对应命令。
pub fn action_for(vk: VIRTUAL_KEY, ctrl: bool, alt: bool, shift: bool) -> Option<Action> {
    let key = Key::from_virtual_key(vk)?;
    let pressed = KeyChord { key, ctrl, alt, shift };
    map().find(&pressed)
}

/// 根据当前按下的鼠标侧键和修饰键查找对应命令。
pub fn action_for_mouse(
    button: MouseButton,
    ctrl: bool,
    alt: bool,
    shift: bool,
) -> Option<Action> {
    let key = match button {
        MouseButton::Back => Key::MouseBack,
        MouseButton::Forward => Key::MouseForward,
        MouseButton::Double => Key::MouseDouble,
        MouseButton::Right => Key::MouseRight,
        MouseButton::WheelUp => Key::WheelUp,
        MouseButton::WheelDown => Key::WheelDown,
    };
    let pressed = KeyChord { key, ctrl, alt, shift };
    map().find(&pressed)
}

fn parse(text: &str) -> Parsed {
    let mut keymap = Keymap::default();
    let mut errors = Vec::new();
    for (index, raw_line) in text.lines().enumerate() {
        let line_no = index + 1;
        let tokens = match tokenize_line(raw_line) {
            Ok(tokens) => tokens,
            Err(error) => {
                errors.push(format!("第 {line_no} 行：{error}"));
                continue;
            }
        };
        if tokens.is_empty() {
            continue;
        }
        if tokens.len() < 2 {
            errors.push(format!("第 {line_no} 行缺少函数名"));
            continue;
        }
        if tokens.len() > 3 {
            errors.push(format!("第 {line_no} 行参数过多"));
            continue;
        }
        let chord = match parse_chord(&tokens[0]) {
            Ok(chord) => chord,
            Err(error) => {
                errors.push(format!("第 {line_no} 行快捷键无效：{error}"));
                continue;
            }
        };
        let action = match parse_action(&tokens[1], tokens.get(2).map(String::as_str)) {
            Ok(action) => action,
            Err(error) => {
                errors.push(format!("第 {line_no} 行函数无效：{error}"));
                continue;
            }
        };
        keymap.bindings.push((chord, action));
    }
    Parsed { keymap, errors }
}

/// 按空白拆分参数，并支持用双引号包裹含空格的路径；`#` 在引号外开始注释。
fn tokenize_line(raw_line: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in raw_line.chars() {
        if quoted {
            if ch == '"' {
                quoted = false;
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '#' => break,
            '"' => quoted = true,
            c if c.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if quoted {
        return Err("引号未闭合".into());
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    Ok(tokens)
}

fn parse_chord(token: &str) -> Result<KeyChord, String> {
    let mut rest = token.trim();
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    loop {
        if let Some(after) = strip_modifier(rest, "ctrl+") {
            ctrl = true;
            rest = after;
        } else if let Some(after) = strip_modifier(rest, "alt+") {
            alt = true;
            rest = after;
        } else if let Some(after) = strip_modifier(rest, "shift+") {
            shift = true;
            rest = after;
        } else {
            break;
        }
    }
    let key = parse_key(rest)?;
    Ok(KeyChord { key, ctrl, alt, shift })
}

fn strip_modifier<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(&text[prefix.len()..])
    } else {
        None
    }
}

fn parse_key(token: &str) -> Result<Key, String> {
    if token.is_empty() {
        return Err("快捷键为空".into());
    }
    let upper = token.to_ascii_uppercase();
    let key = match upper.as_str() {
        "ESC" | "ESCAPE" => Key::Escape,
        "ENTER" | "RETURN" => Key::Enter,
        "SPACE" => Key::Space,
        "LEFT" => Key::Left,
        "RIGHT" => Key::Right,
        "UP" => Key::Up,
        "DOWN" => Key::Down,
        "PAGEUP" | "PGUP" => Key::PageUp,
        "PAGEDOWN" | "PGDN" => Key::PageDown,
        "HOME" => Key::Home,
        "END" => Key::End,
        "BACKSPACE" | "BACK" => Key::Backspace,
        "TAB" => Key::Tab,
        "INSERT" | "INS" => Key::Insert,
        "DELETE" | "DEL" => Key::Delete,
        "PLUS" | "=" | "+" => Key::Plus,
        "MINUS" | "_" | "-" => Key::Minus,
        "MOUSE_BACK" | "MOUSEBACK" | "XBUTTON1" => Key::MouseBack,
        "MOUSE_FORWARD" | "MOUSEFORWARD" | "XBUTTON2" => Key::MouseForward,
        "MOUSE_DOUBLE" | "MOUSEDOUBLE" | "DOUBLE_CLICK" | "LBUTTON_DOUBLE" => Key::MouseDouble,
        "MOUSE_RIGHT" | "MOUSERIGHT" | "RIGHT_CLICK" | "RBUTTON" => Key::MouseRight,
        "WHEEL_UP" | "MOUSE_WHEEL_UP" => Key::WheelUp,
        "WHEEL_DOWN" | "MOUSE_WHEEL_DOWN" => Key::WheelDown,
        _ => {
            if let Some(letter) = token.chars().next().filter(|_| token.chars().count() == 1) {
                if letter.is_ascii_alphabetic() {
                    Key::Letter(letter.to_ascii_uppercase())
                } else if letter.is_ascii_digit() {
                    Key::Digit(letter as u8 - b'0')
                } else {
                    return Err(format!("不支持的按键 {token}"));
                }
            } else if let Some(number) = upper.strip_prefix('F').and_then(|n| n.parse::<u8>().ok())
                && (1..=24).contains(&number)
            {
                Key::Function(number)
            } else if let Some(number) =
                upper.strip_prefix("NUMPAD").and_then(|n| n.parse::<u8>().ok())
                && number <= 9
            {
                Key::Digit(number)
            } else {
                return Err(format!("不支持的按键 {token}"));
            }
        }
    };
    Ok(key)
}

fn parse_action(name: &str, arg: Option<&str>) -> Result<Action, String> {
    let no_arg = |action: Action| {
        if arg.is_some() {
            Err(format!("{name} 不接受参数"))
        } else {
            Ok(action)
        }
    };
    match name.to_ascii_lowercase().as_str() {
        "quit" => no_arg(Action::Quit),
        "open" => no_arg(Action::Open),
        "fullscreen" => no_arg(Action::Fullscreen),
        "toggle_titleless" => no_arg(Action::ToggleTitleless),
        "move" => {
            let value = arg.ok_or_else(|| "move 需要整数参数".to_string())?;
            let steps = value
                .parse::<isize>()
                .map_err(|_| format!("move 参数不是整数：{value}"))?;
            Ok(Action::Move(steps))
        }
        "first" => no_arg(Action::First),
        "last" => no_arg(Action::Last),
        "zoom" => {
            let value = arg.ok_or_else(|| "zoom 需要数值参数".to_string())?;
            let steps = value
                .parse::<f64>()
                .map_err(|_| format!("zoom 参数不是数值：{value}"))?;
            if !steps.is_finite() {
                return Err(format!("zoom 参数不是有限数值：{value}"));
            }
            Ok(Action::Zoom(steps))
        }
        "rotate" => no_arg(Action::Rotate),
        "fit" => no_arg(Action::Fit),
        "actual_size" => no_arg(Action::ActualSize),
        "toggle_scale" => no_arg(Action::ToggleScale),
        "toggle_info" => no_arg(Action::ToggleInfo),
        "menu" => no_arg(Action::Menu),
        "open_welcome" => no_arg(Action::OpenWelcome),
        "copy_file" => no_arg(Action::CopyFile),
        "copy_path" => no_arg(Action::CopyPath),
        "copy_name" => no_arg(Action::CopyName),
        "show_in_folder" => no_arg(Action::ShowInFolder),
        "open_with" => {
            let value = arg
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "open_with 需要应用路径参数".to_string())?;
            Ok(Action::OpenWith(value.to_string()))
        }
        "open_config" => no_arg(Action::OpenConfig),
        "open_input_config" => no_arg(Action::OpenInputConfig),
        "open_config_dir" => no_arg(Action::OpenConfigDir),
        "open_config_docs" => no_arg(Action::OpenConfigDocs),
        "open_install_dir" => no_arg(Action::OpenInstallDir),
        "toggle_title_full_path" => no_arg(Action::ToggleTitleFullPath),
        _ => Err(format!("未知函数 {name}")),
    }
}

impl Key {
    fn from_virtual_key(vk: VIRTUAL_KEY) -> Option<Key> {
        let code = vk.0 as u32;
        let key = match code {
            0x1B => Key::Escape,
            0x0D => Key::Enter,
            0x20 => Key::Space,
            0x25 => Key::Left,
            0x27 => Key::Right,
            0x26 => Key::Up,
            0x28 => Key::Down,
            0x21 => Key::PageUp,
            0x22 => Key::PageDown,
            0x24 => Key::Home,
            0x23 => Key::End,
            0x08 => Key::Backspace,
            0x09 => Key::Tab,
            0x2D => Key::Insert,
            0x2E => Key::Delete,
            0x6B | 0xBB => Key::Plus,
            0x6D | 0xBD => Key::Minus,
            0x30..=0x39 => Key::Digit((code - 0x30) as u8),
            0x60..=0x69 => Key::Digit((code - 0x60) as u8),
            0x41..=0x5A => Key::Letter((code as u8) as char),
            0x70..=0x87 => Key::Function((code - 0x70 + 1) as u8),
            _ => return None,
        };
        Some(key)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_plantilla_por_defecto_es_valida() {
        let parsed = parse(TEMPLATE);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let key = |token| parse_chord(token).unwrap();
        assert_eq!(parsed.keymap.find(&key("ESC")), Some(Action::Quit));
        assert_eq!(parsed.keymap.find(&key("Ctrl+O")), Some(Action::Open));
        assert_eq!(parsed.keymap.find(&key("B")), Some(Action::ToggleTitleless));
        assert_eq!(parsed.keymap.find(&key("P")), Some(Action::ToggleTitleFullPath));
        assert_eq!(parsed.keymap.find(&key("Ctrl+C")), Some(Action::CopyFile));
        assert_eq!(parsed.keymap.find(&key("RIGHT")), Some(Action::Move(1)));
        assert_eq!(parsed.keymap.find(&key("LEFT")), Some(Action::Move(-1)));
        assert_eq!(parsed.keymap.find(&key("+")), Some(Action::Zoom(1.0)));
        assert_eq!(parsed.keymap.find(&key("=")), Some(Action::Zoom(1.0)));
        assert_eq!(parsed.keymap.find(&key("-")), Some(Action::Zoom(-1.0)));
        assert_eq!(parsed.keymap.find(&key("1")), Some(Action::ActualSize));
        assert_eq!(parsed.keymap.find(&key("MOUSE_BACK")), Some(Action::Move(-1)));
        assert_eq!(parsed.keymap.find(&key("MOUSE_FORWARD")), Some(Action::Move(1)));
        assert_eq!(parsed.keymap.find(&key("MOUSE_DOUBLE")), Some(Action::ToggleScale));
        assert_eq!(parsed.keymap.find(&key("MOUSE_RIGHT")), Some(Action::Menu));
        assert_eq!(parsed.keymap.find(&key("WHEEL_UP")), Some(Action::Zoom(1.0)));
        assert_eq!(parsed.keymap.find(&key("WHEEL_DOWN")), Some(Action::Zoom(-1.0)));
        assert_eq!(parsed.keymap.find(&key("ENTER")), Some(Action::OpenWelcome));
        assert_eq!(parsed.keymap.find(&key("TAB")), Some(Action::ToggleInfo));
    }

    #[test]
    fn el_ultimo_atajo_para_la_misma_tecla_gana() {
        let parsed = parse("R rotate\nR fullscreen\n");
        assert!(parsed.errors.is_empty());
        assert_eq!(parsed.keymap.find(&parse_chord("R").unwrap()), Some(Action::Fullscreen));
    }

    #[test]
    fn acepta_parametros_y_modificadores() {
        let parsed = parse("Ctrl+Shift+J move -2\nAlt+Plus zoom 1.5\nNUMPAD2 actual_size\n");
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let chord = parse_chord("Shift+Ctrl+J").unwrap();
        assert_eq!(parsed.keymap.find(&chord), Some(Action::Move(-2)));
        assert_eq!(
            parsed.keymap.find(&parse_chord("Alt++").unwrap()),
            Some(Action::Zoom(1.5))
        );
        assert_eq!(
            parsed.keymap.find(&parse_chord("2").unwrap()),
            Some(Action::ActualSize)
        );
    }

    #[test]
    fn acepta_aplicacion_entre_comillas() {
        let parsed = parse(
            "Ctrl+Shift+E open_with \"C:\\Program Files\\App\\app.exe\" # 指定应用打开\n",
        );
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let chord = parse_chord("Ctrl+Shift+E").unwrap();
        assert_eq!(
            parsed.keymap.find(&chord),
            Some(Action::OpenWith("C:\\Program Files\\App\\app.exe".to_string()))
        );
    }

    #[test]
    fn acepta_comandos_de_configuracion() {
        let parsed = parse(
            "Ctrl+Alt+C open_config\nCtrl+Alt+I open_input_config\nCtrl+Alt+D open_config_dir\nCtrl+Alt+X open_config_docs\nCtrl+Alt+P open_install_dir\nCtrl+Alt+T toggle_title_full_path\n",
        );
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert_eq!(
            parsed.keymap.find(&parse_chord("Ctrl+Alt+C").unwrap()),
            Some(Action::OpenConfig)
        );
        assert_eq!(
            parsed.keymap.find(&parse_chord("Ctrl+Alt+I").unwrap()),
            Some(Action::OpenInputConfig)
        );
        assert_eq!(
            parsed.keymap.find(&parse_chord("Ctrl+Alt+D").unwrap()),
            Some(Action::OpenConfigDir)
        );
        assert_eq!(
            parsed.keymap.find(&parse_chord("Ctrl+Alt+X").unwrap()),
            Some(Action::OpenConfigDocs)
        );
        assert_eq!(
            parsed.keymap.find(&parse_chord("Ctrl+Alt+P").unwrap()),
            Some(Action::OpenInstallDir)
        );
        assert_eq!(
            parsed.keymap.find(&parse_chord("Ctrl+Alt+T").unwrap()),
            Some(Action::ToggleTitleFullPath)
        );
    }

    #[test]
    fn las_comillas_sin_cerrar_son_error() {
        let parsed = parse("Ctrl+Shift+E open_with \"C:\\Program Files\\App\\app.exe\n");
        assert_eq!(parsed.errors.len(), 1);
    }

    #[test]
    fn los_errores_conservan_linea_y_motivo() {
        let parsed = parse("R rotate\nQ unknown 1\n");
        assert_eq!(parsed.errors.len(), 1);
        assert!(parsed.errors[0].contains("第 2 行"), "{:?}", parsed.errors);
        assert!(parsed.errors[0].contains("未知函数 unknown"), "{:?}", parsed.errors);
    }

    #[test]
    fn ignora_lineas_invalidas_y_conserva_las_validas() {
        let parsed = parse("R rotate\nbadline\nQ unknown 1\nX zoom nope\n1 actual_size\n");
        assert_eq!(parsed.errors.len(), 3);
        assert_eq!(parsed.keymap.find(&parse_chord("R").unwrap()), Some(Action::Rotate));
        assert_eq!(parsed.keymap.find(&parse_chord("1").unwrap()), Some(Action::ActualSize));
        assert_eq!(parsed.keymap.find(&parse_chord("Q").unwrap()), None);
    }

    #[test]
    fn menu_shortcuts_use_effective_default_bindings() {
        let parsed = parse(TEMPLATE);
        assert_eq!(parsed.keymap.shortcut_label(&Action::Quit).as_deref(), Some("Esc"));
        assert_eq!(parsed.keymap.shortcut_label(&Action::Open).as_deref(), Some("Ctrl+O"));
        assert_eq!(parsed.keymap.shortcut_label(&Action::Fullscreen).as_deref(), Some("F"));
        assert_eq!(parsed.keymap.shortcut_label(&Action::Rotate).as_deref(), Some("R"));
        assert_eq!(parsed.keymap.shortcut_label(&Action::ToggleInfo).as_deref(), Some("Tab"));
        assert_eq!(
            parsed.keymap.shortcut_label(&Action::ToggleTitleFullPath).as_deref(),
            Some("P")
        );
    }

    #[test]
    fn menu_shortcuts_follow_overrides_and_removals() {
        let parsed = parse("Ctrl+Q quit\nF fullscreen\nF quit\nF11 fullscreen\n");
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert_eq!(parsed.keymap.shortcut_label(&Action::Quit).as_deref(), Some("Ctrl+Q"));
        assert_eq!(parsed.keymap.shortcut_label(&Action::Fullscreen).as_deref(), Some("F11"));
        assert_eq!(parsed.keymap.shortcut_label(&Action::Open), None);

        let parsed = parse("Shift+Ctrl+J move 2\n");
        assert_eq!(parsed.keymap.shortcut_label(&Action::Move(2)).as_deref(), Some("Ctrl+Shift+J"));
    }
}