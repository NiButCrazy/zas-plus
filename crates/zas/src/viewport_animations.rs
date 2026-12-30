//! 视口临时动画状态：统一管理缩放过渡与图片切换淡化，集中处理取消与收尾。

use crate::gpu::{Gpu, Textura};
use crate::image_transition::ImageTransition;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zas_nucleo::{Foto, Rectangulo, Vista};

/// 缩放过渡动画的起止视图和时间信息。
struct ZoomAnimation {
    from: Vista,
    to: Vista,
    started: Instant,
    duration: Duration,
}

/// 视口上会相互打断的临时动画：缩放过渡和图片切换淡化。
pub struct ViewportAnimations {
    zoom: Option<ZoomAnimation>,
    transition: Option<ImageTransition>,
}

impl ViewportAnimations {
    pub fn new() -> Self {
        Self { zoom: None, transition: None }
    }

    /// 同时取消缩放与切换动画；用于内容切换、窗口变化或 GPU 重建。
    pub fn reset(&mut self) {
        self.zoom = None;
        self.transition = None;
    }

    pub fn cancel_zoom(&mut self) {
        self.zoom = None;
    }

    pub fn cancel_transition(&mut self) {
        self.transition = None;
    }

    pub fn has_transition(&self) -> bool {
        self.transition.is_some()
    }

    /// 连续缩放时以正在进行的缩放目标作为下一次起点。
    pub fn zoom_target_or(&self, current: Vista) -> Vista {
        self.zoom.as_ref().map_or(current, |animation| animation.to)
    }

    pub fn start_zoom(&mut self, from: Vista, target: Vista, now: Instant, duration: Duration) {
        self.transition = None;
        self.zoom = Some(ZoomAnimation { from, to: target, started: now, duration });
    }

    /// 推进缩放过渡；仍在过渡中时保留状态，到达终点后自动清除。
    pub fn advance_zoom(&mut self, now: Instant) -> Option<Vista> {
        let animation = self.zoom.take()?;
        let elapsed = now.saturating_duration_since(animation.started);
        if elapsed >= animation.duration {
            Some(animation.to)
        } else {
            let progress = elapsed.as_secs_f64() / animation.duration.as_secs_f64();
            let eased = 1.0 - (1.0 - progress).powi(3);
            let vista = animation.from.interpolate(&animation.to, eased);
            self.zoom = Some(animation);
            Some(vista)
        }
    }

    pub fn is_zoom_running(&self) -> bool {
        self.zoom.is_some()
    }

    /// 开始图片切换淡化；旧图纹理和可回收缓存一并交由过渡状态持有。
    pub fn start_transition(
        &mut self,
        previous: (Textura, Rectangulo),
        recycled: Option<(PathBuf, Arc<Foto>, Textura)>,
    ) {
        self.transition = Some(ImageTransition::start(previous, recycled));
    }

    /// 当前旧图不透明度；过渡已结束或关闭功能时返回 `None`。
    pub fn previous_opacity(&self, now: Instant, duration: Duration) -> Option<f32> {
        self.transition.as_ref()?.previous_opacity(now, duration)
    }

    pub fn previous(&self) -> Option<(&Textura, Rectangulo)> {
        self.transition.as_ref().map(ImageTransition::previous)
    }

    /// 过渡自然结束后取出状态，并把旧图纹理放回缓存；没有待收尾的过渡时返回 false。
    pub fn finish_transition(&mut self, gpu: Option<&mut Gpu>) -> bool {
        let Some(transition) = self.transition.take() else {
            return false;
        };
        transition.finish(gpu);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_finishes_and_clears_itself() {
        let from = Vista::nueva((800, 600), (400, 300));
        let mut to = from;
        to.escalar_en((400.0, 300.0), 2.0);
        let start = Instant::now();
        let duration = Duration::from_millis(100);
        let mut animations = ViewportAnimations::new();
        animations.start_zoom(from, to, start, duration);
        assert!(animations.is_zoom_running());
        assert_eq!(animations.zoom_target_or(from), to);

        let mid = animations.advance_zoom(start + Duration::from_millis(50)).unwrap();
        assert!(animations.is_zoom_running());
        assert!(mid.escala() > from.escala() && mid.escala() < to.escala());

        let end = animations.advance_zoom(start + duration).unwrap();
        assert_eq!(end, to);
        assert!(!animations.is_zoom_running());
        assert!(animations.advance_zoom(start + duration).is_none());
    }

    #[test]
    fn reset_cancels_running_zoom() {
        let from = Vista::nueva((800, 600), (400, 300));
        let mut to = from;
        to.escalar_en((400.0, 300.0), 1.5);
        let mut animations = ViewportAnimations::new();
        animations.start_zoom(from, to, Instant::now(), Duration::from_millis(100));
        animations.reset();
        assert!(!animations.is_zoom_running());
        assert!(!animations.has_transition());
    }
}