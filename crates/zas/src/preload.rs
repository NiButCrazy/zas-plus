//! 相邻图片 GPU 纹理预热：按浏览方向每次预上传一张，避免和切换动画争抢关键帧。

use crate::gpu::Gpu;
use crate::ventana;
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use zas_nucleo::{Cargador, Galeria};

/// 相邻图片 GPU 纹理预热的延迟，避开首屏和刚切换时的关键帧。
pub const TEXTURE_PRELOAD_DELAY: Duration = Duration::from_millis(40);

/// 在满足可见、已有 GPU 和图库时安排一次预热。
pub fn schedule(hwnd: HWND, ready: bool) {
    if ready {
        ventana::temporizar(hwnd, ventana::T_PRELOAD, TEXTURE_PRELOAD_DELAY);
    }
}

/// 每次只预上传一张相邻静态图片；返回 `true` 表示需要再次安排预热。
#[allow(clippy::too_many_arguments)]
pub fn run(
    visible: bool,
    waiting: bool,
    transitioning: bool,
    direction: isize,
    wrap: bool,
    gallery: Option<&Galeria>,
    cargador: &Cargador,
    mut gpu: Option<&mut Gpu>,
) -> bool {
    if !visible || waiting || transitioning {
        return false;
    }
    let Some(gallery) = gallery else { return false };
    let paths = gallery.preload_order(direction, wrap);
    let mut retry = false;
    let mut uploaded = false;
    for path in paths {
        let Some(result) = cargador.obtener(&path) else {
            retry = true;
            continue;
        };
        let Ok(foto) = result else { continue };
        if foto.animada {
            continue;
        }
        let Some(gpu) = gpu.as_deref_mut() else { return false };
        let clave = path.cache_key();
        if gpu.has_cached_texture(&clave, &foto) {
            continue;
        }
        if let Ok(textura) = gpu.subir(&foto.mapa) {
            gpu.store_cached_texture(clave, foto, textura);
            uploaded = true;
            break;
        }
    }
    retry || uploaded
}
