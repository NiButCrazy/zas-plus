//! Pintor del primer cuadro. Solo muestra la foto ajustada; el zoom espera a la GPU.

use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use zas_nucleo::{AlphaBackground, AlphaMode, Mapa, Parte, compose_checkerboard};

pub fn pintar(
    hwnd: HWND,
    tamano: (usize, usize),
    mapa: Option<&Mapa>,
    color: [u8; 3],
    background: AlphaBackground,
) {
    pintar_barras(hwnd, tamano, mapa.map_or((0, 0), |m| (m.ancho, m.alto)), color);
    if let Some(m) = mapa {
        let offset_x = (tamano.0 as i64 - m.ancho as i64) / 2;
        let offset_y = (tamano.1 as i64 - m.alto as i64) / 2;
        let compuesta = (background.mode == AlphaMode::Checkerboard
            && m.bgrx.as_chunks::<4>().0.iter().any(|p| p[3] != 255))
        .then(|| compose_checkerboard(m, offset_x, offset_y));
        let m = compuesta.as_ref().unwrap_or(m);
        let todo = Parte { ancho: m.ancho, alto: m.alto, y: 0, pixeles: &m.bgrx };
        pintar_filas(hwnd, tamano, &todo);
    }
}

/// 最近邻缩放位图，供 GDI 首帧和开屏动画按目标显示尺寸绘制。
pub fn scale_nearest(source: &Mapa, width: usize, height: usize) -> Mapa {
    if (width, height) == (source.ancho, source.alto) {
        return Mapa {
            ancho: source.ancho,
            alto: source.alto,
            bgrx: source.bgrx.clone(),
        };
    }
    let width = width.max(1);
    let height = height.max(1);
    let mut bgrx = vec![0u8; width * height * 4];
    for y in 0..height {
        let source_y = (y * source.alto / height).min(source.alto - 1);
        let source_row = &source.bgrx[source_y * source.ancho * 4..][..source.ancho * 4];
        let dest_row = &mut bgrx[y * width * 4..][..width * 4];
        if width == source.ancho {
            dest_row.copy_from_slice(source_row);
        } else {
            for x in 0..width {
                let source_x = (x * source.ancho / width).min(source.ancho - 1);
                let start = source_x * 4;
                dest_row[x * 4..x * 4 + 4].copy_from_slice(&source_row[start..start + 4]);
            }
        }
    }
    Mapa { ancho: width, alto: height, bgrx }
}

/// Lo que queda alrededor de una foto de tamaño `foto`.
pub fn pintar_barras(
    hwnd: HWND,
    (ancho, alto): (usize, usize),
    foto: (usize, usize),
    color: [u8; 3],
) {
    let (ancho, alto) = (ancho as i32, alto as i32);
    let (w, h) = (foto.0 as i32, foto.1 as i32);
    let (x, y) = ((ancho - w) / 2, (alto - h) / 2);
    unsafe {
        let dc = GetDC(Some(hwnd));
        let pincel = CreateSolidBrush(colorref(color));
        // Solo las barras: rellenar todo y pintar encima se vería como un parpadeo.
        for barra in [
            RECT { left: 0, top: 0, right: ancho, bottom: y },
            RECT { left: 0, top: y + h, right: ancho, bottom: alto },
            RECT { left: 0, top: y, right: x, bottom: y + h },
            RECT { left: x + w, top: y, right: ancho, bottom: y + h },
        ] {
            FillRect(dc, &barra, pincel);
        }
        _ = DeleteObject(pincel.into());
        ReleaseDC(Some(hwnd), dc);
    }
}

/// Algunas filas de la foto, en el lugar que les toca. Sirve desde cualquier hilo.
pub fn pintar_filas(hwnd: HWND, (ancho, alto): (usize, usize), p: &Parte) {
    let filas = p.pixeles.len() / (p.ancho * 4);
    let info = describir(p.ancho, filas);
    unsafe {
        let dc = GetDC(Some(hwnd));
        SetDIBitsToDevice(
            dc,
            (ancho as i32 - p.ancho as i32) / 2,
            (alto as i32 - p.alto as i32) / 2 + p.y as i32,
            p.ancho as u32,
            filas as u32,
            0,
            0,
            0,
            filas as u32,
            p.pixeles.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(Some(hwnd), dc);
    }
}

pub fn colorref(color: [u8; 3]) -> COLORREF {
    let [r, g, b] = color.map(u32::from);
    COLORREF(b << 16 | g << 8 | r)
}

/// Deja la ventana sin nada pintado. Con la transparencia encendida, el negro de GDI es un hueco.
pub fn vaciar(hwnd: HWND, (ancho, alto): (usize, usize)) {
    vaciar_filas(hwnd, ancho, 0, alto);
}

pub fn vaciar_filas(hwnd: HWND, ancho: usize, y: usize, filas: usize) {
    unsafe {
        let dc = GetDC(Some(hwnd));
        let r = RECT { left: 0, top: y as i32, right: ancho as i32, bottom: (y + filas) as i32 };
        FillRect(dc, &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
        ReleaseDC(Some(hwnd), dc);
    }
}

/// Formato de un `Mapa` para GDI.
pub fn describir(ancho: usize, alto: usize) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: ancho as i32,
            biHeight: -(alto as i32), // negativo: la primera fila es la de arriba
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}
