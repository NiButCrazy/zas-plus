//! 通用动画原语：缓动曲线、补间和显隐过渡。

use std::time::{Duration, Instant};

use super::{Color, Point};

pub const DEFAULT_SHOW_DURATION: Duration = Duration::from_millis(180);
pub const DEFAULT_HIDE_DURATION: Duration = Duration::from_millis(140);

/// 可插值类型。
pub trait Lerp: Copy {
    fn lerp(self, other: Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(self, other: Self, t: f32) -> Self {
        self + (other - self) * t
    }
}

impl Lerp for Point {
    fn lerp(self, other: Self, t: f32) -> Self {
        Self::new(self.x.lerp(other.x, t), self.y.lerp(other.y, t))
    }
}

impl Lerp for Color {
    fn lerp(self, other: Self, t: f32) -> Self {
        Self::new(
            self.r.lerp(other.r, t),
            self.g.lerp(other.g, t),
            self.b.lerp(other.b, t),
            self.a.lerp(other.a, t),
        )
    }
}

/// 过渡动画的缓动曲线。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Easing {
    Linear,
    EaseOutCubic,
    EaseInOutCubic,
}

impl Easing {
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseOutCubic => 1.0 - (1.0 - t).powi(3),
            Self::EaseInOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
        }
    }
}

/// 可中途改向的时间驱动过渡。
#[derive(Clone, Copy, Debug)]
pub struct Tween<T: Lerp + PartialEq> {
    from: T,
    to: T,
    started: Instant,
    duration: Duration,
    easing: Easing,
}

impl<T: Lerp + PartialEq> Tween<T> {
    pub fn settled(value: T) -> Self {
        Self {
            from: value,
            to: value,
            started: Instant::now(),
            duration: Duration::ZERO,
            easing: Easing::Linear,
        }
    }

    pub fn new(from: T, to: T, now: Instant, duration: Duration, easing: Easing) -> Self {
        Self { from, to, started: now, duration, easing }
    }

    pub fn target(&self) -> T {
        self.to
    }

    pub fn value(&self, now: Instant) -> T {
        if self.duration.is_zero() || self.from == self.to {
            return self.to;
        }
        let elapsed = now.saturating_duration_since(self.started);
        if elapsed >= self.duration {
            return self.to;
        }
        let t = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        self.from.lerp(self.to, self.easing.apply(t))
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.from != self.to
            && !self.duration.is_zero()
            && now.saturating_duration_since(self.started) < self.duration
    }

    pub fn retarget(&mut self, target: T, now: Instant, duration: Duration, easing: Easing) {
        let current = self.value(now);
        if current == target {
            self.from = target;
            self.to = target;
            self.started = now;
            self.duration = Duration::ZERO;
            self.easing = easing;
            return;
        }
        self.from = current;
        self.to = target;
        self.started = now;
        self.duration = duration;
        self.easing = easing;
        if duration.is_zero() {
            self.from = target;
            self.to = target;
        }
    }
}

/// 可复用的显隐过渡：同时给出透明度和位移。
pub struct Reveal {
    progress: Tween<f32>,
    visible: bool,
    slide: Point,
    show_duration: Duration,
    hide_duration: Duration,
}

impl Reveal {
    pub fn new(slide: Point) -> Self {
        Self::with_durations(slide, DEFAULT_SHOW_DURATION, DEFAULT_HIDE_DURATION)
    }

    pub fn with_durations(slide: Point, show_duration: Duration, hide_duration: Duration) -> Self {
        Self { progress: Tween::settled(0.0), visible: false, slide, show_duration, hide_duration }
    }

    /// 开始显示；返回是否改变了动画目标。
    pub fn show(&mut self, now: Instant, animate: bool) -> bool {
        if self.visible && self.progress.target() == 1.0 {
            return false;
        }
        self.visible = true;
        let duration = if animate { self.show_duration } else { Duration::ZERO };
        self.progress.retarget(1.0, now, duration, Easing::EaseOutCubic);
        true
    }

    /// 开始隐藏；返回是否改变了动画目标。
    pub fn hide(&mut self, now: Instant, animate: bool) -> bool {
        if !self.visible && self.progress.target() == 0.0 {
            return false;
        }
        self.visible = false;
        let duration = if animate { self.hide_duration } else { Duration::ZERO };
        self.progress.retarget(0.0, now, duration, Easing::EaseOutCubic);
        true
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.progress.is_animating(now)
    }

    pub fn opacity(&self, now: Instant) -> f32 {
        self.progress.value(now).clamp(0.0, 1.0)
    }

    pub fn offset(&self, now: Instant) -> Point {
        self.slide * (1.0 - self.opacity(now))
    }

    /// 完全透明时返回 `None`，方便跳过绘制。
    pub fn value(&self, now: Instant) -> Option<(f32, Point)> {
        let opacity = self.opacity(now);
        (opacity > 0.000_1).then(|| (opacity, self.slide * (1.0 - opacity)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_curves_have_expected_endpoints() {
        for easing in [Easing::Linear, Easing::EaseOutCubic, Easing::EaseInOutCubic] {
            assert_eq!(easing.apply(0.0), 0.0);
            assert_eq!(easing.apply(1.0), 1.0);
        }
        assert!((Easing::EaseOutCubic.apply(0.5) - 0.875).abs() < 0.000_1);
        assert!((Easing::EaseInOutCubic.apply(0.5) - 0.5).abs() < 0.000_1);
    }

    #[test]
    fn tween_interpolates_and_retargets_without_jump() {
        let t0 = Instant::now();
        let mut tween =
            Tween::new(0.0_f32, 1.0, t0, Duration::from_millis(180), Easing::EaseOutCubic);
        assert_eq!(tween.value(t0), 0.0);
        assert!(tween.is_animating(t0 + Duration::from_millis(90)));

        let mid = t0 + Duration::from_millis(90);
        let before = tween.value(mid);
        assert!((before - 0.875).abs() < 0.000_1);
        tween.retarget(0.0, mid, Duration::from_millis(140), Easing::EaseOutCubic);
        assert_eq!(tween.value(mid), before);
        assert!(tween.is_animating(mid + Duration::from_millis(1)));
        assert_eq!(tween.value(mid + Duration::from_millis(140)), 0.0);
        assert!(!tween.is_animating(mid + Duration::from_millis(140)));
    }

    #[test]
    fn tween_supports_point_color_and_instant_changes() {
        let t0 = Instant::now();
        let point = Tween::new(
            Point::new(0.0, 10.0),
            Point::new(20.0, -10.0),
            t0,
            Duration::from_millis(100),
            Easing::Linear,
        );
        assert_eq!(point.value(t0 + Duration::from_millis(50)), Point::new(10.0, 0.0));

        let color = Tween::new(
            Color::rgb(0, 0, 0),
            Color::rgb(255, 255, 255),
            t0,
            Duration::from_millis(100),
            Easing::Linear,
        );
        let mid = color.value(t0 + Duration::from_millis(50));
        assert!((mid.r - 0.5).abs() < 0.000_1);

        let mut instant = Tween::settled(0.0_f32);
        instant.retarget(1.0, t0, Duration::ZERO, Easing::EaseOutCubic);
        assert_eq!(instant.value(t0), 1.0);
        assert!(!instant.is_animating(t0));
    }

    #[test]
    fn reveal_animates_opacity_and_offset_can_reverse() {
        let t0 = Instant::now();
        let mut reveal = Reveal::new(Point::new(-10.0, 0.0));
        assert!(reveal.value(t0).is_none());
        assert!(reveal.show(t0, true));
        assert!(reveal.value(t0).is_none());

        let mid = t0 + Duration::from_millis(90);
        let (opacity, offset) = reveal.value(mid).expect("中间帧应有可见内容");
        assert!(opacity > 0.8 && opacity < 0.95);
        assert!(offset.x < 0.0);

        let before = reveal.opacity(mid);
        assert!(reveal.hide(mid, true));
        assert_eq!(reveal.opacity(mid), before);
        assert!(reveal.value(mid + Duration::from_millis(140)).is_none());
        assert!(!reveal.is_animating(mid + Duration::from_millis(140)));

        assert!(reveal.show(t0, false));
        let (opacity, offset) = reveal.value(t0).expect("即时显示应立即可见");
        assert_eq!(opacity, 1.0);
        assert_eq!(offset, Point::ZERO);
    }
}

