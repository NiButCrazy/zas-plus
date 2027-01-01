//! Todos los textos que ve la gente, en cada idioma disponible.

use crate::preferencias;
use std::sync::atomic::{AtomicU8, Ordering};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use zas_nucleo::{Error, Formato};

/// El idioma elegido para esta sesión. En disco se guarda como texto en `config.toml`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Idioma {
    /// El de Windows: si no hay traducción para ese idioma, inglés.
    Automatico = 0,
    Espanol = 1,
    Ingles = 2,
    ChinoSimplificado = 3,
}

impl Idioma {
    /// Opciones del menú, en el orden en que se muestran.
    pub const OPCIONES: [Idioma; 4] =
        [Idioma::Automatico, Idioma::Espanol, Idioma::Ingles, Idioma::ChinoSimplificado];

    pub fn desde_valor(valor: u32) -> Idioma {
        Self::OPCIONES.into_iter().find(|i| *i as u32 == valor).unwrap_or(Idioma::Automatico)
    }

    fn lengua(self) -> Option<&'static Lengua> {
        LENGUAS.iter().find(|l| l.idioma == self)
    }
}

/// Los datos que cambian de un idioma a otro. Añadir uno es sumar su `Textos` y una fila en
/// `LENGUAS`: el resto del programa no necesita saber nada más.
struct Lengua {
    idioma: Idioma,
    /// Nombre en su propia lengua: así lo encuentra quien no entiende la actual.
    nombre: &'static str,
    /// Identificador primario del idioma de interfaz de Windows (bits bajos de LANGID).
    windows: u16,
    textos: &'static Textos,
    /// Familia y configuración regional para DirectWrite.
    fuente: &'static str,
    locale: &'static str,
}

pub struct Textos {
    pub invitacion: &'static str,
    pub aviso_menu: &'static str,
    pub config_invalida: &'static str,
    pub config_campos_invalidos: &'static str,
    pub keymap_invalida: &'static str,
    pub config_errores_ambos: &'static str,
    pub config_errors_title: &'static str,
    pub config_errors_menu: &'static str,
    pub config_errors_more: &'static str,
    pub sin_translucido: &'static str,
    pub sin_ventana: &'static str,
    pub prepare_enabled: &'static str,
    pub prepare_disabled: &'static str,
    pub prepare_failed: &'static str,

    pub ver_en_ventana: &'static str,
    pub ver_completa: &'static str,
    pub abrir_otra: &'static str,
    pub girar: &'static str,
    pub repetir: &'static str,
    pub loop_gallery: &'static str,
    pub zip_whole_archive: &'static str,
    pub sort_mode: &'static str,
    pub sort_default: &'static str,
    pub sort_size: &'static str,
    pub sort_modified: &'static str,
    pub sort_explorer: &'static str,
    pub sort_reverse: &'static str,
    pub at_first_image: &'static str,
    pub at_last_image: &'static str,
    pub info_panel: &'static str,
    pub title_full_path: &'static str,
    pub prepare_first_photo: &'static str,
    pub prepare_task_description: &'static str,
    pub info_title: &'static str,
    pub info_name: &'static str,
    pub info_format: &'static str,
    pub info_dimensions: &'static str,
    pub info_size: &'static str,
    pub info_modified: &'static str,
    pub info_color_mode: &'static str,
    pub info_color_rgb: &'static str,
    pub info_color_rgba: &'static str,
    pub info_color_gray: &'static str,
    pub info_color_gray_alpha: &'static str,
    pub info_camera: &'static str,
    pub info_lens: &'static str,
    pub info_taken: &'static str,
    pub info_aperture: &'static str,
    pub info_shutter: &'static str,
    pub info_iso: &'static str,
    pub info_focal: &'static str,
    pub info_bias: &'static str,
    pub repite_si: &'static str,
    pub repite_no: &'static str,
    pub transparencia: &'static str,
    pub transparencias: [&'static str; 5],
    pub color: &'static str,
    pub colores: [&'static str; 4],
    pub otro_color: &'static str,
    pub alpha_background: &'static str,
    pub alpha_backgrounds: [&'static str; 5],
    pub idioma: &'static str,
    pub idioma_automatico: &'static str,
    pub configuracion: &'static str,
    pub system: &'static str,
    pub config_app: &'static str,
    pub config_shortcuts: &'static str,
    pub config_dir: &'static str,
    pub config_docs: &'static str,
    pub config_docs_failed: &'static str,
    pub sin_configuracion: &'static str,
    pub cerrar: &'static str,
    pub about: &'static str,
    pub repository: &'static str,
    pub author: &'static str,
    pub repository_url: &'static str,
    pub ver_si_hay_nueva: &'static str,
    /// La versión va después del «#»: el navegador no se la manda a nadie.
    pub pagina_version: &'static str,
    pub sin_navegador: &'static str,

    pub filtro_imagenes: &'static str,
    pub filtro_todos: &'static str,

    no_se_pudo_abrir: &'static str,
    no_esta: &'static str,
    sin_permiso: &'static str,
    danada: &'static str,
    muy_grande: &'static str,
    falta_heic: &'static str,
    falta_avif: &'static str,
    por_ciento: &'static str,
}

static ESPANOL: Textos = Textos {
    invitacion: "Soltá una imagen acá, o hacé clic para elegirla",
    aviso_menu: "Clic derecho: ventana, fondo y más opciones",
    config_invalida: "No se pudo leer o analizar config.toml; se usan los valores de fábrica",
    config_campos_invalidos: "Algunos campos de config.toml no son válidos; se usan sus valores por defecto",
    keymap_invalida: "input.toml tiene líneas no válidas; se ignoran y el resto sigue activo",
    config_errores_ambos: "config.toml e input.toml tienen errores; mira el panel",
    config_errors_title: "Errores de configuración",
    config_errors_menu: "Errores de configuración",
    config_errors_more: "… {n} líneas más sin mostrar",
    sin_translucido: "Esta PC no admite el fondo traslúcido",
    sin_ventana: "Zas no pudo abrir su ventana.",
    prepare_enabled: "La primera foto del día abrirá más rápido",
    prepare_disabled: "La primera foto ya no se prepara",
    prepare_failed: "Windows no dejó cambiar la tarea",

    ver_en_ventana: "Ver en ventana",
    ver_completa: "Ver a pantalla completa",
    abrir_otra: "Abrir otra imagen…",
    girar: "Girar",
    repetir: "Repetir la animación",
    loop_gallery: "Recorrer las imágenes en bucle",
    zip_whole_archive: "Recorrer todo el archivo comprimido",
    sort_mode: "Ordenar por",
    sort_default: "Predeterminado (nombre)",
    sort_size: "Tamaño",
    sort_modified: "Fecha de modificación",
    sort_explorer: "Como el Explorador",
    sort_reverse: "Orden inverso",
    at_first_image: "Ya estás en la primera imagen",
    at_last_image: "Ya estás en la última imagen",
    info_panel: "Información de la imagen",
    title_full_path: "Mostrar ruta completa",
    prepare_first_photo: "Preparar la primera foto",
    prepare_task_description: "Ejecuta Zas un instante al iniciar sesión y cuando el antivirus se actualiza o arranca, para que la primera foto abra más rápido. Se quita desde el menú de Zas.",
    info_title: "Información de la imagen",
    info_name: "Archivo",
    info_format: "Formato",
    info_dimensions: "Dimensiones",
    info_size: "Tamaño",
    info_modified: "Modificado",
    info_color_mode: "Modo de color",
    info_color_rgb: "RGB",
    info_color_rgba: "RGBA",
    info_color_gray: "Escala de grises",
    info_color_gray_alpha: "Escala de grises + alfa",
    info_camera: "Cámara",
    info_lens: "Objetivo",
    info_taken: "Fecha",
    info_aperture: "Apertura",
    info_shutter: "Velocidad",
    info_iso: "ISO",
    info_focal: "Distancia focal",
    info_bias: "Compensación",
    repite_si: "La animación se repite",
    repite_no: "La animación se ve una sola vez",
    transparencia: "Transparencia del fondo",
    transparencias: ["Ninguna", "Poca (20 %)", "Media (40 %)", "Mucha (60 %)", "Máxima (80 %)"],
    color: "Color del fondo",
    colores: ["Tinta de Zas", "Negro", "Gris", "Blanco"],
    otro_color: "Otro color…",
    alpha_background: "Fondo de transparencia",
    alpha_backgrounds: [
        "Cuadrícula",
        "Blanco",
        "Negro",
        "Ignorar el canal alfa",
        "Usar el color del fondo",
    ],
    idioma: "Idioma (Language)",
    idioma_automatico: "El de Windows",
    configuracion: "Configuración",
    system: "Sistema",
    config_app: "Configuración de la aplicación",
    config_shortcuts: "Mapa de teclas",
    config_dir: "Carpeta de configuración",
    config_docs: "Documentación de configuración",
    config_docs_failed: "No se pudo generar la documentación de configuración",
    sin_configuracion: "No se pudo abrir la configuración",
    cerrar: "Cerrar",
    about: "Acerca de",
    repository: "Repositorio de código abierto",
    author: "by",
    repository_url: "https://github.com/NiButCrazy/zas-plus",
    ver_si_hay_nueva: "Buscar actualizaciones",
    pagina_version: "https://github.com/NiButCrazy/zas-plus/releases/latest",
    sin_navegador: "No se pudo abrir el navegador",

    filtro_imagenes: "Imágenes",
    filtro_todos: "Todos los archivos",

    no_se_pudo_abrir: "No se pudo abrir",
    no_esta: "el archivo ya no está",
    sin_permiso: "no hay permiso para leer el archivo",
    danada: "el archivo está dañado o no es una imagen compatible",
    muy_grande: "la imagen es demasiado grande",
    falta_heic: "a Windows le falta un complemento\n\
        Instalá «HEIF Image Extension» y «HEVC Video Extensions» desde Microsoft Store",
    falta_avif: "a Windows le falta un complemento\n\
        Instalá «HEIF Image Extension» y «AV1 Video Extension» desde Microsoft Store",
    por_ciento: " %",
};

static INGLES: Textos = Textos {
    invitacion: "Drop an image here, or click to choose one",
    aviso_menu: "Right-click for window, background and more options",
    config_invalida: "Could not read or parse config.toml; using factory defaults",
    config_campos_invalidos: "Some fields in config.toml are invalid; using their defaults",
    keymap_invalida: "input.toml has invalid lines; they are ignored and the rest stays active",
    config_errores_ambos: "config.toml and input.toml have errors; see the panel",
    config_errors_title: "Configuration errors",
    config_errors_menu: "Configuration errors",
    config_errors_more: "… {n} more lines not shown",
    sin_translucido: "This PC does not support the translucent background",
    sin_ventana: "Zas could not open its window.",
    prepare_enabled: "The first photo of the day will open faster",
    prepare_disabled: "The first photo is no longer prepared",
    prepare_failed: "Windows did not allow changing the task",

    ver_en_ventana: "View in a window",
    ver_completa: "View full screen",
    abrir_otra: "Open another image…",
    girar: "Rotate",
    repetir: "Repeat the animation",
    loop_gallery: "Loop through the image list",
    zip_whole_archive: "Browse the whole archive",
    sort_mode: "Sort by",
    sort_default: "Default (name)",
    sort_size: "Size",
    sort_modified: "Date modified",
    sort_explorer: "Same as Explorer",
    sort_reverse: "Reverse order",
    at_first_image: "This is the first image",
    at_last_image: "This is the last image",
    info_panel: "Image information",
    title_full_path: "Show full path",
    prepare_first_photo: "Prepare the first photo",
    prepare_task_description: "Runs Zas for an instant when you sign in and when the antivirus updates or starts, so the first photo opens faster. Turn it off from the Zas menu.",
    info_title: "Image information",
    info_name: "File",
    info_format: "Format",
    info_dimensions: "Dimensions",
    info_size: "Size",
    info_modified: "Modified",
    info_color_mode: "Color mode",
    info_color_rgb: "RGB",
    info_color_rgba: "RGBA",
    info_color_gray: "Grayscale",
    info_color_gray_alpha: "Grayscale + alpha",
    info_camera: "Camera",
    info_lens: "Lens",
    info_taken: "Taken",
    info_aperture: "Aperture",
    info_shutter: "Shutter",
    info_iso: "ISO",
    info_focal: "Focal length",
    info_bias: "Exposure comp.",
    repite_si: "The animation repeats",
    repite_no: "The animation plays once",
    transparencia: "Background transparency",
    transparencias: ["None", "Low (20%)", "Medium (40%)", "High (60%)", "Maximum (80%)"],
    color: "Background color",
    colores: ["Zas ink", "Black", "Gray", "White"],
    otro_color: "Other color…",
    alpha_background: "Transparency background",
    alpha_backgrounds: [
        "Checkerboard",
        "White",
        "Black",
        "Ignore alpha channel",
        "Use background color",
    ],
    idioma: "Language (Idioma)",
    idioma_automatico: "Same as Windows",
    configuracion: "Settings",
    system: "System",
    config_app: "App config",
    config_shortcuts: "Key bindings",
    config_dir: "Config folder",
    config_docs: "Configuration docs",
    config_docs_failed: "Could not generate the configuration docs",
    sin_configuracion: "Could not open the configuration file",
    cerrar: "Close",
    about: "About",
    repository: "Open-source repository",
    author: "by",
    repository_url: "https://github.com/NiButCrazy/zas-plus",
    ver_si_hay_nueva: "Check for updates",
    pagina_version: "https://github.com/NiButCrazy/zas-plus/releases/latest",
    sin_navegador: "Could not open the browser",

    filtro_imagenes: "Images",
    filtro_todos: "All files",

    no_se_pudo_abrir: "Could not open",
    no_esta: "the file is no longer there",
    sin_permiso: "you don't have permission to read the file",
    danada: "the file is damaged or is not a supported image",
    muy_grande: "the image is too large",
    falta_heic: "Windows is missing an add-on\n\
        Install “HEIF Image Extension” and “HEVC Video Extensions” from the Microsoft Store",
    falta_avif: "Windows is missing an add-on\n\
        Install “HEIF Image Extension” and “AV1 Video Extension” from the Microsoft Store",
    por_ciento: "%",
};

static ZHCN: Textos = Textos {
    invitacion: "将图片拖到此处，或点击选择一张",
    aviso_menu: "右键点击可设置窗口、背景等更多选项",
    config_invalida: "config.toml 无法读取或解析，已使用默认设置",
    config_campos_invalidos: "config.toml 部分配置项无效，已使用对应默认值",
    keymap_invalida: "input.toml 有误，已忽略无效行，其余绑定继续生效",
    config_errores_ambos: "config.toml 与 input.toml 有误，详情见右上角",
    config_errors_title: "配置错误",
    config_errors_menu: "配置错误",
    config_errors_more: "… 另有 {n} 行未显示",
    sin_translucido: "此电脑不支持半透明背景",
    sin_ventana: "Zas 无法打开其窗口。",
    prepare_enabled: "今天的第一张图片会打开得更快",
    prepare_disabled: "已关闭第一张图片预加载",
    prepare_failed: "Windows 不允许更改计划任务",

    ver_en_ventana: "在窗口中查看",
    ver_completa: "全屏查看",
    abrir_otra: "打开另一张图片…",
    girar: "旋转",
    repetir: "重复播放动画",
    loop_gallery: "循环查看图片列表",
    zip_whole_archive: "整包浏览",
    sort_mode: "排序方式",
    sort_default: "默认（名称）",
    sort_size: "文件大小",
    sort_modified: "修改时间",
    sort_explorer: "跟随资源管理器",
    sort_reverse: "倒序",
    at_first_image: "已经是第一张图片",
    at_last_image: "已经是最后一张图片",
    info_panel: "图片信息",
    title_full_path: "显示完整路径",
    prepare_first_photo: "准备第一张照片",
    prepare_task_description: "在登录以及防病毒软件更新或启动时短暂运行 Zas，让第一张图片打开得更快。可在 Zas 的右键菜单中关闭。",
    info_title: "图片信息",
    info_name: "文件名",
    info_format: "格式",
    info_dimensions: "尺寸",
    info_size: "文件大小",
    info_modified: "修改时间",
    info_color_mode: "颜色模式",
    info_color_rgb: "RGB",
    info_color_rgba: "RGBA",
    info_color_gray: "灰度",
    info_color_gray_alpha: "灰度 + Alpha",
    info_camera: "相机",
    info_lens: "镜头",
    info_taken: "拍摄时间",
    info_aperture: "光圈",
    info_shutter: "快门",
    info_iso: "ISO",
    info_focal: "焦距",
    info_bias: "曝光补偿",
    repite_si: "动画将重复播放",
    repite_no: "动画只播放一次",
    transparencia: "背景透明度",
    transparencias: ["无", "低 (20%)", "中 (40%)", "高 (60%)", "最高 (80%)"],
    color: "背景颜色",
    colores: ["Zas 墨色", "黑色", "灰色", "白色"],
    otro_color: "其他颜色…",
    alpha_background: "透明背景",
    alpha_backgrounds: ["网格背景", "白色背景", "黑色背景", "忽略 alpha 通道", "使用背景颜色"],
    idioma: "语言",
    idioma_automatico: "与 Windows 相同",
    configuracion: "设置",
    system: "系统",
    config_app: "应用配置",
    config_shortcuts: "按键映射",
    config_dir: "配置目录",
    config_docs: "配置文档",
    config_docs_failed: "无法生成配置文档",
    sin_configuracion: "无法打开配置文件",
    cerrar: "关闭",
    about: "关于",
    repository: "开源仓库",
    author: "by",
    repository_url: "https://github.com/NiButCrazy/zas-plus",
    ver_si_hay_nueva: "检查更新",
    pagina_version: "https://github.com/NiButCrazy/zas-plus/releases/latest",
    sin_navegador: "无法打开浏览器",

    filtro_imagenes: "图片",
    filtro_todos: "所有文件",

    no_se_pudo_abrir: "无法打开",
    no_esta: "文件已不存在",
    sin_permiso: "您没有读取该文件的权限",
    danada: "文件已损坏或不是支持的图片格式",
    muy_grande: "图片太大",
    falta_heic: "Windows 缺少必要的组件\n\
        请从 Microsoft Store 安装“HEIF 图像扩展”和“HEVC 视频扩展”",
    falta_avif: "Windows 缺少必要的组件\n\
        请从 Microsoft Store 安装“HEIF 图像扩展”和“AV1 视频扩展”",
    por_ciento: "%",
};

/// Las lenguas de verdad, sin `Automatico`. La primera que coincide con el idioma de Windows se
/// usa en modo automático; si ninguna coincide, se cae en inglés.
const LENGUAS: [Lengua; 3] = [
    Lengua {
        idioma: Idioma::Espanol,
        nombre: "Español",
        windows: 0x0A,
        textos: &ESPANOL,
        fuente: "Segoe UI",
        locale: "es",
    },
    Lengua {
        idioma: Idioma::Ingles,
        nombre: "English",
        windows: 0x09,
        textos: &INGLES,
        fuente: "Segoe UI",
        locale: "en",
    },
    Lengua {
        idioma: Idioma::ChinoSimplificado,
        nombre: "简体中文",
        windows: 0x04,
        textos: &ZHCN,
        fuente: "Microsoft YaHei UI",
        locale: "zh-CN",
    },
];

/// Posición de la lengua por defecto cuando Windows usa un idioma que Zas no traduce.
const POR_DEFECTO: usize = 1;

/// 0: todavía sin aplicar; 1..=LENGUAS.len(): posición en `LENGUAS` más uno.
/// Así nadie paga por averiguar el idioma hasta que hace falta un texto.
static ACTIVA: AtomicU8 = AtomicU8::new(0);
/// Lo elegido en el menú para esta sesión, antes de resolver `Automatico`.
static ELEGIDA: AtomicU8 = AtomicU8::new(u8::MAX);

/// Idioma elegido en esta sesión. Arranca con el de `config.toml`; el menú puede cambiarlo sin
/// tocar el archivo.
pub fn elegida() -> Idioma {
    let guardada = ELEGIDA.load(Ordering::Relaxed);
    if guardada != u8::MAX {
        return Idioma::desde_valor(guardada as u32);
    }
    let inicial = preferencias::idioma();
    ELEGIDA.store(inicial as u8, Ordering::Relaxed);
    inicial
}

fn activa() -> &'static Lengua {
    let i = ACTIVA.load(Ordering::Relaxed);
    if i == 0 {
        aplicar(elegida());
        return activa();
    }
    &LENGUAS[i as usize - 1]
}

fn resolver(i: Idioma) -> &'static Lengua {
    const PRINCIPAL: u16 = 0x3FF; // el resto de los bits es la variante regional
    let buscada = match i {
        Idioma::Automatico => {
            let windows = unsafe { GetUserDefaultUILanguage() & PRINCIPAL };
            LENGUAS.iter().find(|l| l.windows == windows)
        }
        otra => otra.lengua(),
    };
    buscada.unwrap_or(&LENGUAS[POR_DEFECTO])
}

pub fn textos() -> &'static Textos {
    activa().textos
}

/// Familia y configuración regional que necesita el pintor para el texto del idioma actual.
pub fn tipografia() -> (&'static str, &'static str) {
    let l = activa();
    (l.fuente, l.locale)
}

/// Nombre de una opción del menú. El automático se muestra en el idioma actual; cada lengua, en
/// la suya.
pub fn nombre(i: Idioma) -> &'static str {
    match i {
        Idioma::Automatico => textos().idioma_automatico,
        otra => otra.lengua().map_or("", |l| l.nombre),
    }
}

pub fn aplicar(i: Idioma) {
    ELEGIDA.store(i as u8, Ordering::Relaxed);
    let elegida = resolver(i);
    let pos = LENGUAS.iter().position(|l| l.idioma == elegida.idioma).unwrap_or(POR_DEFECTO);
    ACTIVA.store(pos as u8 + 1, Ordering::Relaxed);
}

pub fn porcentaje(fraccion: f64) -> String {
    format!("{:.0}{}", fraccion * 100.0, textos().por_ciento)
}

pub fn no_se_pudo_abrir(ruta: &zas_nucleo::ImageSource, e: &Error) -> String {
    let t = textos();
    let nombre = ruta.file_name();
    let motivo = match e {
        Error::NoEsta => t.no_esta.into(),
        Error::SinPermiso => t.sin_permiso.into(),
        Error::Danada => t.danada.into(),
        Error::MuyGrande(w, h) => format!("{} ({w}×{h})", t.muy_grande),
        Error::FaltaCodec(Formato::Heic) => t.falta_heic.into(),
        Error::FaltaCodec(Formato::Avif) => t.falta_avif.into(),
        // Lo que diga Windows, que ya viene en el idioma de Windows.
        Error::Lectura(e) => e.clone(),
        Error::Cancelada => String::new(),
    };
    format!("{} {nombre}: {motivo}", t.no_se_pudo_abrir)
}



