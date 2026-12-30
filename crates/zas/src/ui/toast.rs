//! 通用 Toast 组件：文案、生命周期过渡和顶部居中胶囊命令。

use std::time::{Duration, Instant};

use super::{Color, Easing, Tween, UiCommand};

/// Toast 组件的外部过渡配置。
#[derive(Clone, Copy, Debug)]
pub struct ToastTransition {
    pub show_duration: Duration,
    pub hide_duration: Duration,
    pub easing: Easing,
}

impl Default for ToastTransition {
    fn default() -> Self {
        Self {
            show_duration: Duration::from_millis(180),
            hide_duration: Duration::from_millis(140),
            easing: Easing::EaseOutCubic,
        }
    }
}

/// Toast 组件的视觉数据；位置锚定在视口中央上方。
#[derive(Clone, Copy, Debug)]
pub struct ToastStyle {
    pub top_margin: f32,
    pub max_width: f32,
    pub font_size: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub fill: Color,
    pub text: Color,
}

/// 某一帧的 Toast 快照，独立于组件借用。
pub struct ToastSnapshot {
    text: String,
    opacity: f32,
}

impl ToastSnapshot {
    pub fn command<'a>(&'a self, style: &ToastStyle) -> UiCommand<'a> {
        let alpha = |color: Color| color.with_alpha(color.a * self.opacity);
        UiCommand::Pill {
            text: &self.text,
            top: style.top_margin,
            max_width: style.max_width,
            font_size: style.font_size,
            padding_x: style.padding_x,
            padding_y: style.padding_y,
            fill: alpha(style.fill),
            text_color: alpha(style.text),
        }
    }
}

/// 通用 Toast 组件：管理文案、显示时长状态和淡入淡出过渡。
pub struct Toast {
    message: String,
    visible: bool,
    progress: Tween<f32>,
    transition: ToastTransition,
}

impl Toast {
    pub fn new(transition: ToastTransition) -> Self {
        Self {
            message: String::new(),
            visible: false,
            progress: Tween::settled(0.0),
            transition,
        }
    }

    /// 显示新文案；已经完整显示时只替换文案，不打断正在进行的过渡。
    pub fn show(&mut self, text: &str, now: Instant) -> bool {
        let text_changed = self.message != text;
        if text_changed {
            self.message.clear();
            self.message.push_str(text);
        }
        if self.visible && self.progress.target() == 1.0 {
            return text_changed;
        }
        self.visible = true;
        self.progress.retarget(1.0, now, self.transition.show_duration, self.transition.easing);
        true
    }

    pub fn hide(&mut self, now: Instant) -> bool {
        if !self.visible && self.progress.target() == 0.0 {
            return false;
        }
        self.visible = false;
        self.progress.retarget(0.0, now, self.transition.hide_duration, self.transition.easing);
        true
    }

    pub fn transition(&self) -> ToastTransition {
        self.transition
    }

    pub fn set_transition(&mut self, transition: ToastTransition) {
        self.transition = transition;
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

    pub fn snapshot(&self, now: Instant) -> Option<ToastSnapshot> {
        let opacity = self.opacity(now);
        (opacity > 0.000_1 && !self.message.is_empty())
            .then(|| ToastSnapshot { text: self.message.clone(), opacity })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_fades_in_and_out_with_external_transition() {
        let t0 = Instant::now();
        let transition = ToastTransition {
            show_duration: Duration::from_millis(100),
            hide_duration: Duration::from_millis(80),
            easing: Easing::Linear,
        };
        let mut toast = Toast::new(transition);
        assert!(toast.snapshot(t0).is_none());
        assert!(toast.show("hello", t0));
        assert!(toast.is_animating(t0));

        let mid = t0 + Duration::from_millis(50);
        assert!((toast.opacity(mid) - 0.5).abs() < 0.001);
        let snapshot = toast.snapshot(mid).expect("淡入中应可见");
        let style = ToastStyle {
            top_margin: 20.0,
            max_width: 300.0,
            font_size: 14.0,
            padding_x: 10.0,
            padding_y: 5.0,
            fill: Color::rgb(20, 20, 20),
            text: Color::rgb(255, 255, 255),
        };
        match snapshot.command(&style) {
            UiCommand::Pill { text, top, fill, .. } => {
                assert_eq!(text, "hello");
                assert_eq!(top, 20.0);
                assert!((fill.a - 0.5).abs() < 0.001);
            }
            _ => panic!("Toast 应生成 Pill 命令"),
        }

        let shown = t0 + Duration::from_millis(100);
        assert_eq!(toast.opacity(shown), 1.0);
        assert!(!toast.is_animating(shown));
        assert!(toast.hide(shown));
        assert!(toast.is_animating(shown));
        let hidden = shown + Duration::from_millis(80);
        assert_eq!(toast.opacity(hidden), 0.0);
        assert!(toast.snapshot(hidden).is_none());
    }
}

