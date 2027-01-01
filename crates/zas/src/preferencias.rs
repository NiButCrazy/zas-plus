//! Configuración del usuario en `%APPDATA%\Zas\config.toml` y estado de la ventana en
//! `HKCU\Software\Zas`.
//!
//! Si `config.toml` no existe, se crea una vez con la plantilla comentada. La configuración solo se
//! lee al arrancar; el estado que el programa guarda solo (posición de la ventana, último modo y
//! primer uso) sigue en el registro. `--reset` restaura la plantilla y borra ese estado.

use crate::dinamico::funcion;
use crate::idioma::Idioma;
use std::ffi::c_void;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::RECT;
use windows::core::{PCWSTR, s, w};
use zas_nucleo::SortMode;
use zas_nucleo::marca::TINTA;

const CLAVE: PCWSTR = w!("Software\\Zas");
const MODO: PCWSTR = w!("ModoVentana");
const PRESENTADO: PCWSTR = w!("Presentado");
const LUGAR: PCWSTR = w!("Ventana");
const PREPARE_FIRST_PHOTO: PCWSTR = w!("PrepareFirstPhoto");
const HKCU: isize = 0x8000_0001_u32 as i32 as isize;
const REG_BINARY: u32 = 3;
const REG_DWORD: u32 = 4;

// Valores de la versión anterior: solo se borran con `--reset`.
const EFECTO: PCWSTR = w!("EfectoApertura");
const AL_ABRIR: PCWSTR = w!("AlAbrir");
const IDIOMA: PCWSTR = w!("Idioma");
const COLOR: PCWSTR = w!("ColorFondo");
const TRANSPARENCIA: PCWSTR = w!("Transparencia");

const PLANTILLA: &str = include_str!("../../../config.example.toml");
const PLANTILLA_INPUT: &str = include_str!("../../../input.example.toml");
const DOCUMENTACION_CONFIG: &str = include_str!("../../../docs/config.md");

/// Fondo del visor. El de fábrica es opaco porque es lo más rápido: no espera a la GPU.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Aspecto {
    pub color: [u8; 3],
    /// De 0, opaco, a 90 por ciento.
    pub transparencia: u8,
}

impl Default for Aspecto {
    fn default() -> Self {
        Self { color: TINTA, transparencia: 0 }
    }
}

/// Cómo aparece una foto nueva.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AlAbrir {
    Ultima,
    Completa,
    Ventana,
}

impl Default for AlAbrir {
    fn default() -> Self {
        Self::Ultima
    }
}

/// 动画重复播放策略，来自 config.toml 的 `repeat_animation`。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RepeatAnimation {
    /// 按图片自身行为。
    #[default]
    Auto,
    /// 总是重复播放。
    Always,
    /// 只播放一次。
    Once,
}

impl RepeatAnimation {
    /// 转换为动画引擎接受的覆盖值；None 表示遵循图片自身设置。
    pub fn option(self) -> Option<bool> {
        match self {
            Self::Auto => None,
            Self::Always => Some(true),
            Self::Once => Some(false),
        }
    }
}

/// 右键菜单主题策略，来自 config.toml 的 `menu_theme`。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MenuTheme {
    /// 跟随 Windows 当前深色/浅色模式。
    #[default]
    Auto,
    /// 始终使用浅色菜单。
    Light,
    /// 始终使用深色菜单。
    Dark,
}

/// Dónde quedó la ventana la última vez.
#[derive(Clone, Copy)]
pub struct Lugar {
    /// Bordes incluidos y sin maximizar, en coordenadas de pantalla.
    pub marco: RECT,
    pub maximizada: bool,
    /// Lugar para la foto. Permite pedirla a la medida justa antes de crear la ventana.
    pub interior: (usize, usize),
}

/// Lo que se lee de `config.toml` al arrancar.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Config {
    pub idioma: Idioma,
    pub efecto: bool,
    /// 是否启用缩放过渡动画，默认开启。
    pub zoom_animation: bool,
    /// 图片切换过渡时长，单位毫秒，默认 150；0 表示关闭过渡。
    pub image_transition_duration: u32,
    /// 自动缩放的长边阈值，默认 512px；0 表示关闭自动缩放。
    pub auto_zoom_threshold: u32,
    /// 是否默认使用无标题栏窗口（仅去掉标题栏，保留系统边框）。
    pub titleless: bool,
    /// 标题栏文件名后是否显示“ - Zas”，默认不显示。
    pub show_title_app_name: bool,
    /// 标题栏是否默认显示完整路径，默认只显示文件名。
    pub title_full_path: bool,
    /// 普通图片标题是否显示父目录名称，默认关闭。
    pub show_parent_folder: bool,
    /// 是否循环查看图片列表，默认不循环。
    pub loop_gallery: bool,
    /// 是否只允许运行一个 Zas 实例，默认开启。
    pub single_instance: bool,
    /// 动画重复播放策略，默认 auto。
    pub repeat_animation: RepeatAnimation,
    /// 右键菜单主题，默认跟随系统。
    pub menu_theme: MenuTheme,
    /// 图片列表启动时的排序方式，默认按名称升序。
    pub sort_mode: SortMode,
    /// 是否把当前排序结果倒序显示。
    pub sort_reverse: bool,
    pub al_abrir: AlAbrir,
    pub aspecto: Aspecto,
    /// 是否给原生标题栏启用 Windows 11 亚克力背景，默认关闭。
    pub titlebar_acrylic: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            idioma: Idioma::Automatico,
            efecto: false,
            zoom_animation: true,
            image_transition_duration: 150,
            auto_zoom_threshold: 512,
            titleless: false,
            show_title_app_name: false,
            title_full_path: false,
            show_parent_folder: false,
            loop_gallery: false,
            single_instance: true,
            repeat_animation: RepeatAnimation::Auto,
            menu_theme: MenuTheme::Auto,
            sort_mode: SortMode::Default,
            sort_reverse: false,
            al_abrir: AlAbrir::Ultima,
            aspecto: Aspecto::default(),
            titlebar_acrylic: false,
        }
    }
}

static CONFIG: OnceLock<Config> = OnceLock::new();
static ARCHIVO: OnceLock<Option<PathBuf>> = OnceLock::new();
static ERRORES_CONFIG: OnceLock<Vec<String>> = OnceLock::new();
static CONFIG_FALLBACK: AtomicBool = AtomicBool::new(false);

/// Carga la configuración una sola vez. `ruta` viene de `--config` y `sin_config` de
/// `--no-config`; ninguno de los dos se guarda en disco.
pub fn iniciar(ruta: Option<&Path>, sin_config: bool) {
    let (config, archivo, errores, fallback) = cargar(ruta, sin_config);
    let _ = ARCHIVO.set(archivo);
    let _ = CONFIG.set(config);
    let _ = ERRORES_CONFIG.set(errores);
    CONFIG_FALLBACK.store(fallback, Ordering::Relaxed);
}

/// Ruta del archivo que se está usando, lista para abrirla desde el menú. Si se indicó con
/// `--config` y todavía no existe, se crea con la plantilla; con `--no-config` no hay archivo.
pub fn archivo_para_editar() -> Option<PathBuf> {
    let ruta = ARCHIVO.get()?.as_ref()?.clone();
    if !ruta.exists() {
        if let Some(padre) = ruta.parent() {
            fs::create_dir_all(padre).ok()?;
        }
        fs::write(&ruta, PLANTILLA).ok()?;
    }
    Some(ruta)
}

/// 打开配置目录；使用 `--no-config` 时回退到默认配置目录。
pub fn directorio_para_abrir() -> Option<PathBuf> {
    let archivo = ARCHIVO
        .get()
        .and_then(|archivo| archivo.as_ref())
        .cloned()
        .or_else(ruta_por_defecto)?;
    let padre = archivo
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(padre).ok()?;
    Some(std::path::absolute(padre).unwrap_or_else(|_| padre.to_path_buf()))
}

/// 在配置目录生成最新默认配置模板和配置文档，覆盖已有文件，返回 `config.md` 路径。
pub fn generar_documentacion_configuracion() -> std::io::Result<PathBuf> {
    let directorio = directorio_para_abrir()
        .ok_or_else(|| std::io::Error::new(ErrorKind::NotFound, "找不到配置目录"))?;
    fs::write(directorio.join("config.example.toml"), PLANTILLA)?;
    fs::write(directorio.join("input.example.toml"), PLANTILLA_INPUT)?;
    let documentacion = directorio.join("config.md");
    fs::write(&documentacion, DOCUMENTACION_CONFIG)?;
    Ok(documentacion)
}

/// 配置读取或字段校验产生的全部错误，供启动提示和错误面板使用。
pub fn errores_config() -> &'static [String] {
    ERRORES_CONFIG.get().map(Vec::as_slice).unwrap_or(&[])
}

/// config.toml 是否因无法读取或语法错误而整份回退默认值。
pub fn fallback_config() -> bool {
    CONFIG_FALLBACK.load(Ordering::Relaxed)
}

fn config() -> Config {
    *CONFIG.get_or_init(|| cargar(None, false).0)
}

fn ruta_por_defecto() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("Zas").join("config.toml"))
}

fn cargar(ruta: Option<&Path>, sin_config: bool) -> (Config, Option<PathBuf>, Vec<String>, bool) {
    if sin_config {
        return (Config::default(), None, Vec::new(), false);
    }
    let (ruta, explicita) = match ruta {
        Some(r) => (r.to_path_buf(), true),
        None => match ruta_por_defecto() {
            Some(r) => (r, false),
            None => return (Config::default(), None, Vec::new(), false),
        },
    };
    let archivo = Some(ruta.clone());
    match fs::read_to_string(&ruta) {
        Ok(texto) => match parsear_detallado(&texto) {
            Ok((c, errores)) => (c, archivo, errores, false),
            Err(e) => (Config::default(), archivo, vec![e], true),
        },
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if !explicita {
                crear_por_defecto(&ruta);
            }
            (Config::default(), archivo, Vec::new(), false)
        }
        Err(e) => (
            Config::default(),
            archivo,
            vec![format!("config.toml：无法读取：{e}")],
            true,
        ),
    }
}

fn crear_por_defecto(ruta: &Path) {
    if let Some(padre) = ruta.parent()
        && fs::create_dir_all(padre).is_err()
    {
        return;
    }
    let _ = fs::write(ruta, PLANTILLA);
}

#[cfg(test)]
fn parsear(texto: &str) -> Result<Config, String> {
    parsear_detallado(texto).map(|(config, _)| config)
}

const CLAVES_CONFIG: [&str; 17] = [
    "language",
    "open_mode",
    "opening_effect",
    "zoom_animation",
    "image_transition_duration",
    "auto_zoom_threshold",
    "titleless",
    "show_title_app_name",
    "title_full_path",
    "show_parent_folder",
    "loop_gallery",
    "single_instance",
    "repeat_animation",
    "menu_theme",
    "sort_mode",
    "sort_reverse",
    "background",
];
const CLAVES_BACKGROUND: [&str; 3] = ["color", "opacity", "titlebar_acrylic"];

/// 解析配置并收集可继续启动的诊断信息：语法错误返回 `Err`，字段值或类型问题返回错误列表。
fn parsear_detallado(texto: &str) -> Result<(Config, Vec<String>), String> {
    let tabla: toml::Table =
        toml::from_str(texto).map_err(|e| formatear_error_toml(texto, &e))?;
    let mut c = Config::default();
    let mut errores = Vec::new();
    for clave in tabla.keys() {
        if !CLAVES_CONFIG.contains(&clave.as_str()) {
            errores.push(format!("config.toml：未知配置项 “{clave}”"));
        }
    }
    if let Some(valor) = leer_cadena(&tabla, "language", "language", &mut errores) {
        match idioma_de(valor) {
            Some(i) => c.idioma = i,
            None => errores.push(format!("config.toml：language 的值无效：“{valor}”")),
        }
    }
    if let Some(valor) = leer_cadena(&tabla, "open_mode", "open_mode", &mut errores) {
        match al_abrir_de(valor) {
            Some(m) => c.al_abrir = m,
            None => errores.push(format!("config.toml：open_mode 的值无效：“{valor}”")),
        }
    }
    if let Some(v) = leer_booleano(&tabla, "opening_effect", "opening_effect", &mut errores) {
        c.efecto = v;
    }
    if let Some(v) = leer_booleano(&tabla, "zoom_animation", "zoom_animation", &mut errores) {
        c.zoom_animation = v;
    }
    if let Some(v) = leer_entero(
        &tabla,
        "image_transition_duration",
        "image_transition_duration",
        &mut errores,
    ) {
        let limitado = v.clamp(0, 10_000);
        if limitado != v {
            errores.push(format!(
                "config.toml：image_transition_duration 超出范围 0~10000，已按 {limitado} 处理"
            ));
        }
        c.image_transition_duration = limitado as u32;
    }
    if let Some(v) =
        leer_entero(&tabla, "auto_zoom_threshold", "auto_zoom_threshold", &mut errores)
    {
        let limitado = v.clamp(0, u32::MAX as i64);
        if limitado != v {
            errores.push(format!(
                "config.toml：auto_zoom_threshold 超出范围，已按 {limitado} 处理"
            ));
        }
        c.auto_zoom_threshold = limitado as u32;
    }
    if let Some(v) = leer_booleano(&tabla, "titleless", "titleless", &mut errores) {
        c.titleless = v;
    }
    if let Some(v) =
        leer_booleano(&tabla, "show_title_app_name", "show_title_app_name", &mut errores)
    {
        c.show_title_app_name = v;
    }
    if let Some(v) = leer_booleano(&tabla, "title_full_path", "title_full_path", &mut errores) {
        c.title_full_path = v;
    }
    if let Some(v) =
        leer_booleano(&tabla, "show_parent_folder", "show_parent_folder", &mut errores)
    {
        c.show_parent_folder = v;
    }
    if let Some(v) = leer_booleano(&tabla, "loop_gallery", "loop_gallery", &mut errores) {
        c.loop_gallery = v;
    }
    if let Some(v) = leer_booleano(&tabla, "single_instance", "single_instance", &mut errores) {
        c.single_instance = v;
    }
    if let Some(valor) =
        leer_cadena(&tabla, "repeat_animation", "repeat_animation", &mut errores)
    {
        match repeat_animation_de(valor) {
            Some(r) => c.repeat_animation = r,
            None => errores.push(format!("config.toml：repeat_animation 的值无效：“{valor}”")),
        }
    }
    if let Some(valor) = leer_cadena(&tabla, "menu_theme", "menu_theme", &mut errores) {
        match menu_theme_de(valor) {
            Some(t) => c.menu_theme = t,
            None => errores.push(format!("config.toml：menu_theme 的值无效：“{valor}”")),
        }
    }
    if let Some(valor) = leer_cadena(&tabla, "sort_mode", "sort_mode", &mut errores) {
        match sort_mode_de(valor) {
            Some(m) => c.sort_mode = m,
            None => errores.push(format!("config.toml：sort_mode 的值无效：“{valor}”")),
        }
    }
    if let Some(v) = leer_booleano(&tabla, "sort_reverse", "sort_reverse", &mut errores) {
        c.sort_reverse = v;
    }
    if let Some(valor) = tabla.get("background") {
        match valor.as_table() {
            Some(bg) => {
                for clave in bg.keys() {
                    if !CLAVES_BACKGROUND.contains(&clave.as_str()) {
                        errores.push(format!("config.toml：未知配置项 “background.{clave}”"));
                    }
                }
                if let Some(color) =
                    leer_cadena(bg, "color", "background.color", &mut errores)
                {
                    match color_de(color) {
                        Some(rgb) => c.aspecto.color = rgb,
                        None => errores.push(format!(
                            "config.toml：background.color 格式无效：“{color}”（应为 #RRGGBB）"
                        )),
                    }
                }
                if let Some(op) = leer_entero(bg, "opacity", "background.opacity", &mut errores) {
                    let limitado = op.clamp(0, 90);
                    if limitado != op {
                        errores.push(format!(
                            "config.toml：background.opacity 超出范围 0~90，已按 {limitado} 处理"
                        ));
                    }
                    c.aspecto.transparencia = limitado as u8;
                }
                if let Some(v) = leer_booleano(
                    bg,
                    "titlebar_acrylic",
                    "background.titlebar_acrylic",
                    &mut errores,
                ) {
                    c.titlebar_acrylic = v;
                }
            }
            None => errores.push("config.toml：background 应为表".into()),
        }
    }
    Ok((c, errores))
}

fn formatear_error_toml(texto: &str, error: &toml::de::Error) -> String {
    let mensaje = error.message().replace('\n', " ");
    if let Some(span) = error.span() {
        let hasta = span.start.min(texto.len());
        let linea = texto.bytes().take(hasta).filter(|b| *b == b'\n').count() + 1;
        format!("config.toml 第 {linea} 行：{mensaje}")
    } else {
        format!("config.toml：{mensaje}")
    }
}

fn leer_cadena<'a>(
    tabla: &'a toml::Table,
    clave: &str,
    nombre: &str,
    errores: &mut Vec<String>,
) -> Option<&'a str> {
    let valor = tabla.get(clave)?;
    match valor.as_str() {
        Some(texto) => Some(texto),
        None => {
            errores.push(format!("config.toml：{nombre} 应为字符串"));
            None
        }
    }
}

fn leer_booleano(
    tabla: &toml::Table,
    clave: &str,
    nombre: &str,
    errores: &mut Vec<String>,
) -> Option<bool> {
    let valor = tabla.get(clave)?;
    match valor.as_bool() {
        Some(b) => Some(b),
        None => {
            errores.push(format!("config.toml：{nombre} 应为 true 或 false"));
            None
        }
    }
}

fn leer_entero(
    tabla: &toml::Table,
    clave: &str,
    nombre: &str,
    errores: &mut Vec<String>,
) -> Option<i64> {
    let valor = tabla.get(clave)?;
    match valor.as_integer() {
        Some(n) => Some(n),
        None => {
            errores.push(format!("config.toml：{nombre} 应为整数"));
            None
        }
    }
}

fn idioma_de(texto: &str) -> Option<Idioma> {
    match texto.trim().to_ascii_lowercase().as_str() {
        "auto" | "automatico" | "automático" | "automatic" => Some(Idioma::Automatico),
        "es" | "espanol" | "español" => Some(Idioma::Espanol),
        "en" | "english" | "ingles" | "inglés" => Some(Idioma::Ingles),
        "zh-cn" | "zh_cn" | "zh" => Some(Idioma::ChinoSimplificado),
        _ => None,
    }
}

fn al_abrir_de(texto: &str) -> Option<AlAbrir> {
    match texto.trim().to_ascii_lowercase().as_str() {
        "last" | "ultima" | "última" => Some(AlAbrir::Ultima),
        "fullscreen" | "completa" => Some(AlAbrir::Completa),
        "window" | "ventana" => Some(AlAbrir::Ventana),
        _ => None,
    }
}

fn repeat_animation_de(texto: &str) -> Option<RepeatAnimation> {
    match texto.trim().to_ascii_lowercase().as_str() {
        "auto" => Some(RepeatAnimation::Auto),
        "always" | "repeat" => Some(RepeatAnimation::Always),
        "once" | "single" => Some(RepeatAnimation::Once),
        _ => None,
    }
}

fn menu_theme_de(texto: &str) -> Option<MenuTheme> {
    match texto.trim().to_ascii_lowercase().as_str() {
        "auto" | "system" => Some(MenuTheme::Auto),
        "light" => Some(MenuTheme::Light),
        "dark" => Some(MenuTheme::Dark),
        _ => None,
    }
}

fn sort_mode_de(texto: &str) -> Option<SortMode> {
    match texto.trim().to_ascii_lowercase().as_str() {
        "default" | "name" => Some(SortMode::Default),
        "size" => Some(SortMode::Size),
        "modified" | "mtime" => Some(SortMode::Modified),
        "explorer" => Some(SortMode::Explorer),
        _ => None,
    }
}

fn color_de(texto: &str) -> Option<[u8; 3]> {
    let s = texto.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

pub fn efecto() -> bool {
    config().efecto
}

/// 是否启用缩放过渡动画。
pub fn zoom_animation() -> bool {
    config().zoom_animation
}

/// 图片切换过渡时长，单位毫秒；0 表示关闭过渡。
pub fn image_transition_duration() -> u32 {
    config().image_transition_duration
}

/// 自动缩放的长边阈值，默认 512px；0 表示关闭自动缩放。
pub fn auto_zoom_threshold() -> u32 {
    config().auto_zoom_threshold
}

/// 是否默认使用无标题栏窗口。
pub fn titleless() -> bool {
    config().titleless
}

/// 标题栏文件名后是否显示“ - Zas”。
pub fn show_title_app_name() -> bool {
    config().show_title_app_name
}

/// 标题栏是否默认显示完整路径。
pub fn title_full_path() -> bool {
    config().title_full_path
}

/// 普通图片标题是否显示父目录名称。
pub fn show_parent_folder() -> bool {
    config().show_parent_folder
}

/// 是否循环查看图片列表。
pub fn loop_gallery() -> bool {
    config().loop_gallery
}

/// 是否只允许运行一个 Zas 实例。
pub fn single_instance() -> bool {
    config().single_instance
}

/// 动画重复播放策略。
pub fn repeat_animation() -> RepeatAnimation {
    config().repeat_animation
}

/// 右键菜单主题策略。
pub fn menu_theme() -> MenuTheme {
    config().menu_theme
}

/// 图片列表启动时的排序方式。
pub fn sort_mode() -> SortMode {
    config().sort_mode
}

/// 是否把当前排序结果倒序显示。
pub fn sort_reverse() -> bool {
    config().sort_reverse
}

pub fn aspecto() -> Aspecto {
    config().aspecto
}

/// 是否给原生标题栏启用 Windows 11 亚克力背景。
pub fn titlebar_acrylic() -> bool {
    config().titlebar_acrylic
}

fn al_abrir() -> AlAbrir {
    config().al_abrir
}

pub fn idioma() -> Idioma {
    config().idioma
}

/// ¿Toca abrir la foto en una ventana y no a pantalla completa?
pub fn abrir_en_ventana() -> bool {
    match al_abrir() {
        AlAbrir::Ultima => leer::<u32>(MODO) == Some(1),
        AlAbrir::Completa => false,
        AlAbrir::Ventana => true,
    }
}

/// 当前配置的打开方式。
pub fn modo_al_abrir() -> AlAbrir {
    al_abrir()
}

/// 配置为始终窗口时，不恢复上次的最大化状态。
pub fn forzar_ventana_normal() -> bool {
    matches!(al_abrir(), AlAbrir::Ventana)
}

/// 是否已启用“准备第一张照片”计划任务。
pub fn prepare_first_photo() -> bool {
    leer::<u32>(PREPARE_FIRST_PHOTO) == Some(1)
}

/// 保存“准备第一张照片”计划任务的开关状态。
pub fn save_prepare_first_photo(enabled: bool) -> bool {
    guardar(PREPARE_FIRST_PHOTO, REG_DWORD, &(enabled as u32))
}

/// `true` una sola vez: la primera que se usa Zas.
pub fn estrenar() -> bool {    leer::<u32>(PRESENTADO).is_none() && guardar(PRESENTADO, REG_DWORD, &1u32)
}

pub fn guardar_modo_ventana(si: bool) {
    guardar(MODO, REG_DWORD, &(si as u32));
}

pub fn lugar() -> Option<Lugar> {
    let [left, top, right, bottom, maximizada, ancho, alto] = leer::<[i32; 7]>(LUGAR)?;
    (right > left && bottom > top && ancho > 0 && alto > 0).then_some(Lugar {
        marco: RECT { left, top, right, bottom },
        maximizada: maximizada != 0,
        interior: (ancho as usize, alto as usize),
    })
}

pub fn guardar_lugar(l: &Lugar) {
    let m = l.marco;
    let (ancho, alto) = (l.interior.0 as i32, l.interior.1 as i32);
    let datos = [m.left, m.top, m.right, m.bottom, l.maximizada as i32, ancho, alto];
    guardar(LUGAR, REG_BINARY, &datos);
}

/// Vuelve a la configuración de fábrica y borra el estado guardado en el registro.
pub fn restablecer() -> bool {
    if prepare_first_photo() {
        _ = crate::prepare::set_enabled(false);
    }
    let mut ok = true;
    match ruta_por_defecto() {
        Some(ruta) => {
            if let Some(padre) = ruta.parent()
                && fs::create_dir_all(padre).is_err()
            {
                ok = false;
            }
            if fs::write(&ruta, PLANTILLA).is_err() {
                ok = false;
            }
        }
        None => ok = false,
    }
    for nombre in [
        PRESENTADO,
        LUGAR,
        MODO,
        EFECTO,
        AL_ABRIR,
        IDIOMA,
        COLOR,
        TRANSPARENCIA,
        PREPARE_FIRST_PHOTO,
    ] {
        borrar_valor(nombre);
    }
    ok
}

fn borrar_valor(nombre: PCWSTR) {
    type F = unsafe extern "system" fn(isize, PCWSTR, PCWSTR) -> i32;
    let Ok(f) = funcion(w!("advapi32.dll"), s!("RegDeleteKeyValueW")) else { return };
    unsafe {
        let f: F = std::mem::transmute(f);
        let _ = f(HKCU, CLAVE, nombre);
    }
}

/// Los tipos que se guardan tal cual en el registro: cualquier combinación de bytes les sirve.
trait Plano: Copy + Default {
    const TIPO: u32;
}
impl Plano for u32 {
    const TIPO: u32 = 0x10; // RRF_RT_REG_DWORD
}
impl Plano for [i32; 7] {
    const TIPO: u32 = 0x08; // RRF_RT_REG_BINARY
}

fn leer<T: Plano>(nombre: PCWSTR) -> Option<T> {
    type F = unsafe extern "system" fn(
        isize,
        PCWSTR,
        PCWSTR,
        u32,
        *mut u32,
        *mut c_void,
        *mut u32,
    ) -> u32;
    // kernelbase ya está cargada en todo proceso; advapi32 no.
    let f = funcion(w!("kernelbase.dll"), s!("RegGetValueW")).ok()?;
    let (mut valor, mut largo) = (T::default(), size_of::<T>() as u32);
    let r = unsafe {
        let f: F = std::mem::transmute(f);
        let datos = (&raw mut valor).cast();
        f(HKCU, CLAVE, nombre, T::TIPO, std::ptr::null_mut(), datos, &mut largo)
    };
    (r == 0 && largo as usize == size_of::<T>()).then_some(valor)
}

fn guardar<T: Plano>(nombre: PCWSTR, tipo: u32, valor: &T) -> bool {
    type F = unsafe extern "system" fn(isize, PCWSTR, PCWSTR, u32, *const c_void, u32) -> u32;
    let Ok(f) = funcion(w!("advapi32.dll"), s!("RegSetKeyValueW")) else { return false };
    let datos = (&raw const *valor).cast();
    unsafe {
        let f: F = std::mem::transmute(f);
        f(HKCU, CLAVE, nombre, tipo, datos, size_of::<T>() as u32) == 0
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_la_configuracion() {
        let c = parsear(
            r##"
            language = "zh-CN"
            open_mode = "window"
            opening_effect = true
            zoom_animation = false
            image_transition_duration = 320
            auto_zoom_threshold = 768
            titleless = true
            show_title_app_name = true
            title_full_path = true
            show_parent_folder = true
            loop_gallery = true
            single_instance = false
            repeat_animation = "once"
            menu_theme = "dark"
            sort_mode = "size"
            sort_reverse = true
            [background]
            color = "#112233"
            opacity = 40
            titlebar_acrylic = true
            "##,
        )
        .unwrap();
        assert_eq!(c.idioma, Idioma::ChinoSimplificado);
        assert_eq!(c.al_abrir, AlAbrir::Ventana);
        assert!(c.efecto);
        assert!(!c.zoom_animation);
        assert_eq!(c.image_transition_duration, 320);
        assert_eq!(c.auto_zoom_threshold, 768);
        assert!(c.titleless);
        assert!(c.show_title_app_name);
        assert!(c.title_full_path);
        assert!(c.show_parent_folder);
        assert!(c.loop_gallery);
        assert!(!c.single_instance);
        assert_eq!(c.repeat_animation, RepeatAnimation::Once);
        assert_eq!(c.menu_theme, MenuTheme::Dark);
        assert_eq!(c.sort_mode, SortMode::Size);
        assert!(c.sort_reverse);
        assert_eq!(c.aspecto.color, [0x11, 0x22, 0x33]);
        assert_eq!(c.aspecto.transparencia, 40);
        assert!(c.titlebar_acrylic);
    }

    #[test]
    fn los_valores_invalidos_usan_el_valor_por_defecto() {
        let c = parsear("language = \"xx\"\nopen_mode = \"nope\"").unwrap();
        assert_eq!(c, Config::default());
        let c = parsear("[background]\ncolor = \"#xyz\"\nopacity = 99").unwrap();
        assert_eq!(c.aspecto.color, Config::default().aspecto.color);
        assert_eq!(c.aspecto.transparencia, 90);
        let c = parsear("[background]\nopacity = -10").unwrap();
        assert_eq!(c.aspecto.transparencia, 0);
        let c = parsear("auto_zoom_threshold = -5").unwrap();
        assert_eq!(c.auto_zoom_threshold, 0);
        let c = parsear("image_transition_duration = -10").unwrap();
        assert_eq!(c.image_transition_duration, 0);
        let c = parsear("image_transition_duration = 99999").unwrap();
        assert_eq!(c.image_transition_duration, 10_000);
    }

    #[test]
    fn lee_la_estrategia_de_repeticion_de_animacion() {
        assert_eq!(
            parsear("repeat_animation = \"always\"").unwrap().repeat_animation,
            RepeatAnimation::Always
        );
        assert_eq!(
            parsear("repeat_animation = \"once\"").unwrap().repeat_animation,
            RepeatAnimation::Once
        );
        assert_eq!(
            parsear("repeat_animation = \"auto\"").unwrap().repeat_animation,
            RepeatAnimation::Auto
        );
        assert_eq!(
            parsear("repeat_animation = \"nope\"").unwrap().repeat_animation,
            RepeatAnimation::Auto
        );
    }

    #[test]
    fn lee_el_modo_de_orden_y_su_inversion() {
        assert_eq!(
            parsear("sort_mode = \"modified\"").unwrap().sort_mode,
            SortMode::Modified
        );
        assert_eq!(parsear("sort_mode = \"explorer\"").unwrap().sort_mode, SortMode::Explorer);
        assert_eq!(parsear("sort_mode = \"default\"").unwrap().sort_mode, SortMode::Default);
        assert_eq!(parsear("sort_mode = \"nope\"").unwrap().sort_mode, SortMode::Default);
        assert!(parsear("sort_reverse = true").unwrap().sort_reverse);
        assert!(!parsear("sort_reverse = false").unwrap().sort_reverse);
        let (config, errores) = parsear_detallado("sort_mode = \"nope\"\nsort_reverse = 1").unwrap();
        assert_eq!(config.sort_mode, SortMode::Default);
        assert!(!config.sort_reverse);
        assert_eq!(errores.len(), 2, "{errores:?}");
        assert!(errores.iter().any(|e| e.contains("sort_mode 的值无效")));
        assert!(errores.iter().any(|e| e.contains("sort_reverse 应为 true 或 false")));
    }

    #[test]
    fn parses_menu_theme() {
        assert_eq!(parsear("menu_theme = \"light\"").unwrap().menu_theme, MenuTheme::Light);
        assert_eq!(parsear("menu_theme = \"dark\"").unwrap().menu_theme, MenuTheme::Dark);
        assert_eq!(parsear("menu_theme = \"auto\"").unwrap().menu_theme, MenuTheme::Auto);
        assert_eq!(parsear("menu_theme = \"nope\"").unwrap().menu_theme, MenuTheme::Auto);
    }

    #[test]
    fn la_plantilla_por_defecto_es_valida() {
        let (config, errores) = parsear_detallado(PLANTILLA).unwrap();
        assert_eq!(config, Config::default());
        assert!(errores.is_empty(), "{errores:?}");
    }

    #[test]
    fn la_documentacion_incluye_las_opciones_nuevas() {
        assert!(DOCUMENTACION_CONFIG.contains("title_full_path"));
        assert!(DOCUMENTACION_CONFIG.contains("show_parent_folder"));
        assert!(DOCUMENTACION_CONFIG.contains("toggle_title_full_path"));
        assert!(DOCUMENTACION_CONFIG.contains("open_config_docs"));
        assert!(DOCUMENTACION_CONFIG.contains("--preparar"));
        assert!(PLANTILLA_INPUT.contains("P toggle_title_full_path"));
    }

    #[test]
    fn un_error_de_sintaxis_no_rompe_el_arranque() {
        let error = parsear("language = \"auto\"\nbroken = ").unwrap_err();
        assert!(error.contains("config.toml 第 2 行"), "{error}");
    }

    #[test]
    fn registra_campos_desconocidos_y_valores_invalidos() {
        let (config, errores) = parsear_detallado(
            "language = \"xx\"\nunknown = 1\ntitleless = \"yes\"\n[background]\ncolor = \"bad\"\nopacity = 99\n",
        )
        .unwrap();
        assert_eq!(config.idioma, Idioma::Automatico);
        assert!(!config.titleless);
        assert_eq!(config.aspecto.transparencia, 90);
        assert_eq!(errores.len(), 5, "{errores:?}");
        assert!(errores.iter().any(|e| e.contains("language 的值无效")));
        assert!(errores.iter().any(|e| e.contains("未知配置项 “unknown”")));
        assert!(errores.iter().any(|e| e.contains("titleless 应为 true 或 false")));
        assert!(errores.iter().any(|e| e.contains("background.color 格式无效")));
        assert!(errores.iter().any(|e| e.contains("background.opacity 超出范围")));
    }
}
