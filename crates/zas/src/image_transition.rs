//! 图片切换过渡：新图垫底，旧图在上层线性淡出，并在结束后回收旧纹理。

use crate::gpu::{Gpu, Textura};
use crate::preferencias;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zas_nucleo::{Foto, Rectangulo};

/// 图片切换时的淡化状态：新图垫在下方，旧图在上方淡出。
pub struct ImageTransition {
    previous: (Textura, Rectangulo),
    started: Instant,
    /// 淡出结束后可回收到纹理缓存的旧图主纹理。
    recycled: Option<(PathBuf, Arc<Foto>, Textura)>,
}

pub fn duration() -> Duration {
    Duration::from_millis(preferencias::image_transition_duration() as u64)
}

impl ImageTransition {
    pub fn start(
        previous: (Textura, Rectangulo),
        recycled: Option<(PathBuf, Arc<Foto>, Textura)>,
    ) -> Self {
        Self { previous, started: Instant::now(), recycled }
    }

    /// 当前旧图的不透明度；过渡已结束时返回 `None`。
    pub fn previous_opacity(&self, now: Instant, duration: Duration) -> Option<f32> {
        if duration.is_zero() {
            return None;
        }
        let elapsed = now.saturating_duration_since(self.started);
        if elapsed >= duration {
            return None;
        }
        let progress = (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
        Some(1.0 - progress)
    }

    pub fn previous(&self) -> (&Textura, Rectangulo) {
        (&self.previous.0, self.previous.1)
    }

    /// 结束过渡，并把仍可复用的旧图主纹理放回 GPU 缓存。
    pub fn finish(self, gpu: Option<&mut Gpu>) {
        if let (Some((path, foto, textura)), Some(gpu)) = (self.recycled, gpu) {
            gpu.store_cached_texture(path, foto, textura);
        }
    }
}