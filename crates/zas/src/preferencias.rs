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
use windows::Win32::Foundation::RECT;
use windows::core::{PCWSTR, s, w};
use zas_nucleo::marca::TINTA;

const CLAVE: PCWSTR = w!("Software\\Zas");
const MODO: PCWSTR = w!("ModoVentana");
const PRESENTADO: PCWSTR = w!("Presentado");
const LUGAR: PCWSTR = w!("Ventana");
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
    /// 是否循环查看图片列表，默认不循环。
    pub loop_gallery: bool,
    /// 动画重复播放策略，默认 auto。
    pub repeat_animation: RepeatAnimation,
    /// 右键菜单主题，默认跟随系统。
    pub menu_theme: MenuTheme,
    pub al_abrir: AlAbrir,
    pub aspecto: Aspecto,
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
            loop_gallery: false,
            repeat_animation: RepeatAnimation::Auto,
            menu_theme: MenuTheme::Auto,
            al_abrir: AlAbrir::Ultima,
            aspecto: Aspecto::default(),
        }
    }
}

static CONFIG: OnceLock<Config> = OnceLock::new();
static ARCHIVO: OnceLock<Option<PathBuf>> = OnceLock::new();
static ERROR_CONFIG: OnceLock<String> = OnceLock::new();

/// Carga la configuración una sola vez. `ruta` viene de `--config` y `sin_config` de
/// `--no-config`; ninguno de los dos se guarda en disco.
pub fn iniciar(ruta: Option<&Path>, sin_config: bool) {
    let (config, archivo) = cargar(ruta, sin_config);
    let _ = ARCHIVO.set(archivo);
    let _ = CONFIG.set(config);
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

/// Texto del error de configuración, si lo hubo. El detalle completo no se enseña en pantalla.
pub fn error_config() -> Option<&'static str> {
    ERROR_CONFIG.get().map(String::as_str)
}

fn config() -> Config {
    *CONFIG.get_or_init(|| cargar(None, false).0)
}

fn ruta_por_defecto() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("Zas").join("config.toml"))
}

fn cargar(ruta: Option<&Path>, sin_config: bool) -> (Config, Option<PathBuf>) {
    if sin_config {
        return (Config::default(), None);
    }
    let (ruta, explicita) = match ruta {
        Some(r) => (r.to_path_buf(), true),
        None => match ruta_por_defecto() {
            Some(r) => (r, false),
            None => return (Config::default(), None),
        },
    };
    let archivo = Some(ruta.clone());
    match fs::read_to_string(&ruta) {
        Ok(texto) => match parsear(&texto) {
            Ok(c) => (c, archivo),
            Err(e) => {
                let _ = ERROR_CONFIG.set(format!("{}: {e}", ruta.display()));
                (Config::default(), archivo)
            }
        },
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if !explicita {
                crear_por_defecto(&ruta);
            }
            (Config::default(), archivo)
        }
        Err(e) => {
            let _ = ERROR_CONFIG.set(format!("{}: {e}", ruta.display()));
            (Config::default(), archivo)
        }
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

fn parsear(texto: &str) -> Result<Config, String> {
    let tabla: toml::Table = toml::from_str(texto).map_err(|e| e.to_string())?;
    let mut c = Config::default();
    if let Some(v) = tabla.get("language").and_then(|v| v.as_str())
        && let Some(i) = idioma_de(v)
    {
        c.idioma = i;
    }
    if let Some(v) = tabla.get("open_mode").and_then(|v| v.as_str())
        && let Some(m) = al_abrir_de(v)
    {
        c.al_abrir = m;
    }
    if let Some(v) = tabla.get("opening_effect").and_then(|v| v.as_bool()) {
        c.efecto = v;
    }
    if let Some(v) = tabla.get("zoom_animation").and_then(|v| v.as_bool()) {
        c.zoom_animation = v;
    }
    if let Some(v) = tabla.get("image_transition_duration").and_then(|v| v.as_integer()) {
        c.image_transition_duration = v.clamp(0, 10_000) as u32;
    }
    if let Some(v) = tabla.get("auto_zoom_threshold").and_then(|v| v.as_integer()) {
        c.auto_zoom_threshold = v.clamp(0, u32::MAX as i64) as u32;
    }
    if let Some(v) = tabla.get("titleless").and_then(|v| v.as_bool()) {
        c.titleless = v;
    }
    if let Some(v) = tabla.get("show_title_app_name").and_then(|v| v.as_bool()) {
        c.show_title_app_name = v;
    }
    if let Some(v) = tabla.get("loop_gallery").and_then(|v| v.as_bool()) {
        c.loop_gallery = v;
    }
    if let Some(v) = tabla.get("repeat_animation").and_then(|v| v.as_str())
        && let Some(r) = repeat_animation_de(v)
    {
        c.repeat_animation = r;
    }
    if let Some(v) = tabla.get("menu_theme").and_then(|v| v.as_str())
        && let Some(t) = menu_theme_de(v)
    {
        c.menu_theme = t;
    }
    if let Some(bg) = tabla.get("background").and_then(|v| v.as_table()) {
        if let Some(color) = bg.get("color").and_then(|v| v.as_str())
            && let Some(rgb) = color_de(color)
        {
            c.aspecto.color = rgb;
        }
        if let Some(op) = bg.get("opacity").and_then(|v| v.as_integer()) {
            c.aspecto.transparencia = op.clamp(0, 90) as u8;
        }
    }
    Ok(c)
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

/// 是否循环查看图片列表。
pub fn loop_gallery() -> bool {
    config().loop_gallery
}

/// 动画重复播放策略。
pub fn repeat_animation() -> RepeatAnimation {
    config().repeat_animation
}

/// 右键菜单主题策略。
pub fn menu_theme() -> MenuTheme {
    config().menu_theme
}

pub fn aspecto() -> Aspecto {
    config().aspecto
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

/// `true` una sola vez: la primera que se usa Zas.
pub fn estrenar() -> bool {
    leer::<u32>(PRESENTADO).is_none() && guardar(PRESENTADO, REG_DWORD, &1u32)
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
    for nombre in [PRESENTADO, LUGAR, MODO, EFECTO, AL_ABRIR, IDIOMA, COLOR, TRANSPARENCIA] {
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
            loop_gallery = true
            repeat_animation = "once"
            menu_theme = "dark"
            [background]
            color = "#112233"
            opacity = 40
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
        assert!(c.loop_gallery);
        assert_eq!(c.repeat_animation, RepeatAnimation::Once);
        assert_eq!(c.menu_theme, MenuTheme::Dark);
        assert_eq!(c.aspecto.color, [0x11, 0x22, 0x33]);
        assert_eq!(c.aspecto.transparencia, 40);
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
    fn parses_menu_theme() {
        assert_eq!(parsear("menu_theme = \"light\"").unwrap().menu_theme, MenuTheme::Light);
        assert_eq!(parsear("menu_theme = \"dark\"").unwrap().menu_theme, MenuTheme::Dark);
        assert_eq!(parsear("menu_theme = \"auto\"").unwrap().menu_theme, MenuTheme::Auto);
        assert_eq!(parsear("menu_theme = \"nope\"").unwrap().menu_theme, MenuTheme::Auto);
    }

    #[test]
    fn la_plantilla_por_defecto_es_valida() {
        assert_eq!(parsear(PLANTILLA).unwrap(), Config::default());
    }

    #[test]
    fn un_error_de_sintaxis_no_rompe_el_arranque() {
        assert!(parsear("language = ").is_err());
    }
}
