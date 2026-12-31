//! 图片信息面板：展示文件基础信息与常用 EXIF 拍摄参数，布局在业务层定制，动画复用通用 UI 组件。

use crate::idioma::textos;
use crate::ui::{Border, Color, Point, Rect, Reveal, TextAlign, UiCommand};
use std::time::{Duration, Instant, UNIX_EPOCH};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows::Win32::System::Time::FileTimeToSystemTime;
use zas_nucleo::ImageSource;
use zas_nucleo::Mapa;
use zas_nucleo::exif::{self, ExifData};

const PANEL_WIDTH: f32 = 340.0;
const CORNER_MARGIN: f32 = 16.0;

/// 当前图片要展示的文字内容，切换图片或语言时重新生成。
pub struct InfoContent {
    rows: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColorMode {
    Rgb,
    Rgba,
    Gray,
    GrayAlpha,
}

/// 根据图片图片来源、已解码图片尺寸和当前像素数据组装面板内容。
pub fn load_content(
    ruta: &ImageSource,
    dimensiones: Option<(usize, usize)>,
    mapa: Option<&Mapa>,
) -> InfoContent {
    let t = textos();
    let mut rows = Vec::new();
    let nombre = ruta.file_name();
    rows.push((t.info_name.to_string(), nombre));

    let formato = ruta
        .extension()
        .map(|ext| ext.to_uppercase())
        .filter(|ext| !ext.is_empty())
        .unwrap_or_else(|| "—".to_string());
    rows.push((t.info_format.to_string(), formato));

    let dimensiones_texto = dimensiones
        .map(|(w, h)| format!("{w} × {h}"))
        .unwrap_or_else(|| "—".to_string());
    rows.push((t.info_dimensions.to_string(), dimensiones_texto));

    let (tamano_bytes, modificado_tiempo) = match ruta {
        ImageSource::File(path) => {
            let metadata = fs_metadata(path);
            (
                metadata.as_ref().map(|meta| meta.len()),
                metadata.as_ref().and_then(|meta| meta.modified().ok()),
            )
        }
        ImageSource::Zip { archive, entry } => zas_nucleo::zip_source::entry_metadata(archive, entry)
            .map(|(size, modified)| (Some(size), modified))
            .unwrap_or((None, None)),
    };
    let tamano = tamano_bytes
        .map(format_bytes)
        .unwrap_or_else(|| "—".to_string());
    rows.push((t.info_size.to_string(), tamano));

    let modificado = modificado_tiempo
        .and_then(format_modified)
        .unwrap_or_else(|| "—".to_string());
    rows.push((t.info_modified.to_string(), modificado));

    let modo_color = mapa
        .map(detect_color_mode)
        .map(|mode| match mode {
            ColorMode::Rgb => t.info_color_rgb.to_string(),
            ColorMode::Rgba => t.info_color_rgba.to_string(),
            ColorMode::Gray => t.info_color_gray.to_string(),
            ColorMode::GrayAlpha => t.info_color_gray_alpha.to_string(),
        })
        .unwrap_or_else(|| "—".to_string());
    rows.push((t.info_color_mode.to_string(), modo_color));

    if let Some(ExifData {
        camera,
        lens,
        taken,
        aperture,
        shutter,
        iso,
        focal_length,
        exposure_bias,
    }) = exif::read_source(ruta)
    {
        let mut agregar = |etiqueta: &str, valor: Option<String>| {
            if let Some(valor) = valor.filter(|v| !v.trim().is_empty()) {
                rows.push((etiqueta.to_string(), valor));
            }
        };
        agregar(t.info_camera, camera);
        agregar(t.info_lens, lens);
        agregar(t.info_taken, taken);
        agregar(t.info_aperture, aperture);
        agregar(t.info_shutter, shutter);
        agregar(t.info_iso, iso);
        agregar(t.info_focal, focal_length);
        agregar(t.info_bias, exposure_bias);
    }

    InfoContent { rows }
}

fn fs_metadata(ruta: &std::path::Path) -> Option<std::fs::Metadata> {
    std::fs::metadata(ruta).ok()
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let valor = bytes as f64;
    if valor < KB {
        format!("{bytes} B")
    } else if valor < MB {
        format!("{:.1} KB", valor / KB)
    } else if valor < GB {
        format!("{:.1} MB", valor / MB)
    } else {
        format!("{:.2} GB", valor / GB)
    }
}

/// 按本地时区格式化文件修改时间。
fn format_modified(time: std::time::SystemTime) -> Option<String> {
    let since_epoch = time.duration_since(UNIX_EPOCH).ok()?;
    // Windows FILETIME 从 1601-01-01 UTC 开始，以 100ns 为单位。
    const EPOCH_DIFF_SECS: u64 = 11_644_473_600;
    let ticks = since_epoch
        .as_secs()
        .checked_add(EPOCH_DIFF_SECS)?
        .checked_mul(10_000_000)?
        + u64::from(since_epoch.subsec_nanos() / 100);
    let utc = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut local = FILETIME::default();
    unsafe { FileTimeToLocalFileTime(&utc, &mut local) }.ok()?;
    let mut system = windows::Win32::Foundation::SYSTEMTIME::default();
    unsafe { FileTimeToSystemTime(&local, &mut system) }.ok()?;
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        system.wYear,
        system.wMonth,
        system.wDay,
        system.wHour,
        system.wMinute,
        system.wSecond
    ))
}

/// 根据解码后的像素判断颜色模式；遇到彩色像素且已有透明通道时提前结束。
fn detect_color_mode(mapa: &Mapa) -> ColorMode {
    let mut gray = true;
    let mut alpha = false;
    for pixel in mapa.bgrx.as_chunks::<4>().0 {
        let [blue, green, red, a] = *pixel;
        if a != 255 {
            alpha = true;
        }
        if gray && !(red == green && green == blue) {
            gray = false;
        }
        if !gray && alpha {
            break;
        }
    }
    match (gray, alpha) {
        (true, false) => ColorMode::Gray,
        (true, true) => ColorMode::GrayAlpha,
        (false, false) => ColorMode::Rgb,
        (false, true) => ColorMode::Rgba,
    }
}

/// 左上角悬浮信息面板，只在显示或退出时播放淡入淡出和轻微横向位移动画。
pub struct ExifPanel {
    reveal: Reveal,
    rows: Vec<(String, String)>,
}

impl ExifPanel {
    pub fn new() -> Self {
        Self {
            reveal: Reveal::with_durations(
                Point::new(-18.0, 0.0),
                Duration::from_millis(160),
                Duration::from_millis(120),
            ),
            rows: Vec::new(),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.reveal.is_visible()
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.reveal.is_animating(now)
    }

    pub fn set_content(&mut self, content: InfoContent) {
        self.rows = content.rows;
    }

    pub fn show(&mut self, now: Instant) {
        self.reveal.show(now, true);
    }

    pub fn hide(&mut self, now: Instant, animate: bool) {
        self.reveal.hide(now, animate);
    }

    /// 采集一帧的几何、文字和透明度，避免绘制命令借用面板自身而阻碍后续可变借用。
    pub fn snapshot(
        &self,
        now: Instant,
        window: (usize, usize),
        density: f32,
        title: &str,
    ) -> Option<InfoSnapshot> {
        let (opacity, offset) = self.reveal.value(now)?;
        let width = (PANEL_WIDTH * density)
            .min((window.0 as f32 - CORNER_MARGIN * density * 2.0).max(1.0));
        let pad = 16.0 * density;
        let title_h = 21.0 * density;
        let gap = 8.0 * density;
        let line_h = 22.0 * density;
        let height = pad * 2.0 + title_h + gap + self.rows.len() as f32 * line_h;
        let top = CORNER_MARGIN * density;
        if top + height > window.1 as f32 - CORNER_MARGIN * density {
            return None;
        }
        let left = CORNER_MARGIN * density;
        // 与 Toast 保持同一套深色半透明底和白色文字，不随系统深浅色切换。
        let palette = Palette {
            fill: Color::rgba(0x16, 0x18, 0x1D, 0.82),
            border: Color::rgba(255, 255, 255, 0.12),
            title: Color::rgba(255, 255, 255, 0.95),
            label: Color::rgba(255, 255, 255, 0.62),
            value: Color::rgba(255, 255, 255, 0.95),
        };
        Some(InfoSnapshot {
            left,
            top,
            width,
            height,
            density,
            opacity,
            offset,
            title: title.to_string(),
            rows: self.rows.clone(),
            palette,
        })
    }
}

struct Palette {
    fill: Color,
    border: Color,
    title: Color,
    label: Color,
    value: Color,
}

/// 面板某一帧的只读快照，持有文字数据以便产出安全的绘制命令。
pub struct InfoSnapshot {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    density: f32,
    opacity: f32,
    offset: Point,
    title: String,
    rows: Vec<(String, String)>,
    palette: Palette,
}

impl InfoSnapshot {
    pub fn commands<'a>(&'a self, commands: &mut Vec<UiCommand<'a>>) {
        let d = self.density;
        let pad = 16.0 * d;
        let title_h = 21.0 * d;
        let gap = 8.0 * d;
        let line_h = 22.0 * d;
        let x = self.left + self.offset.x;
        let y = self.top + self.offset.y;
        let alpha = self.opacity;
        let rect = Rect::new(x, y, self.width, self.height);
        commands.push(UiCommand::RoundedRect {
            rect,
            radius: 10.0 * d,
            fill: Some(self.palette.fill.with_alpha(self.palette.fill.a * alpha)),
            border: Some(Border {
                color: self.palette.border.with_alpha(self.palette.border.a * alpha),
                width: d.max(1.0),
            }),
        });
        let title_y = y + pad;
        commands.push(UiCommand::Text {
            rect: Rect::new(x + pad, title_y, self.width - pad * 2.0, title_h),
            text: &self.title,
            size: 15.0 * d,
            color: self.palette.title.with_alpha(self.palette.title.a * alpha),
            align: TextAlign::Left,
        });
        let label_w = (102.0 * d).min(self.width - pad * 2.0);
        let value_x = x + pad + label_w;
        let value_w = (self.width - pad * 2.0 - label_w).max(0.0);
        let mut row_y = title_y + title_h + gap;
        for (label, value) in &self.rows {
            commands.push(UiCommand::Text {
                rect: Rect::new(x + pad, row_y, label_w, line_h),
                text: label,
                size: 13.0 * d,
                color: self.palette.label.with_alpha(self.palette.label.a * alpha),
                align: TextAlign::Left,
            });
            commands.push(UiCommand::Text {
                rect: Rect::new(value_x, row_y, value_w, line_h),
                text: value,
                size: 13.0 * d,
                color: self.palette.value.with_alpha(self.palette.value.a * alpha),
                align: TextAlign::Left,
            });
            row_y += line_h;
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn formatea_tamanos_de_archivo() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2.0 MB");
    }

    #[test]
    fn lee_datos_basicos_y_modo_de_color() {
        let ruta = std::env::temp_dir().join(format!("zas-panel-{}.png", std::process::id()));
        std::fs::write(&ruta, b"sin exif").unwrap();
        let rgb = Mapa { ancho: 2, alto: 1, bgrx: vec![10, 20, 30, 255, 40, 50, 60, 255] };
        let contenido = load_content(&ImageSource::from(ruta.as_path()), Some((1920, 1080)), Some(&rgb));
        assert_eq!(contenido.rows[0].1, ruta.file_name().unwrap().to_string_lossy());
        assert_eq!(contenido.rows[1].1, "PNG");
        assert_eq!(contenido.rows[2].1, "1920 × 1080");
        assert_eq!(contenido.rows[4].0, textos().info_modified);
        assert_eq!(contenido.rows[5].1, textos().info_color_rgb);
        let _ = std::fs::remove_file(ruta);
    }

    #[test]
    fn detecta_los_cuatro_modos_de_color() {
        let mapa = |bgrx: Vec<u8>| Mapa { ancho: 2, alto: 1, bgrx };
        assert_eq!(detect_color_mode(&mapa(vec![1, 1, 1, 255, 2, 2, 2, 255])), ColorMode::Gray);
        assert_eq!(detect_color_mode(&mapa(vec![1, 1, 1, 128, 2, 2, 2, 255])), ColorMode::GrayAlpha);
        assert_eq!(detect_color_mode(&mapa(vec![1, 2, 3, 255, 4, 5, 6, 255])), ColorMode::Rgb);
        assert_eq!(detect_color_mode(&mapa(vec![1, 2, 3, 128, 4, 5, 6, 255])), ColorMode::Rgba);
    }
}

