//! 视口叠加 UI：上一张/下一张按钮、边界提示 Toast 及指针命中的业务适配。

use crate::ui::{
    Border as UiBorder, Button as UiButton, ButtonStyle, ButtonTransition, ButtonTransitionScope,
    ButtonVisual, Color as UiColor, Easing, Point as UiPoint, Rect as UiRect, Toast as UiToast,
    ToastStyle, ToastTransition, UiCommand,
};
use std::time::{Duration, Instant};

const DURACION_TOAST: Duration = Duration::from_millis(1600);
/// 上一张/下一张按钮的命中区域扩张（逻辑像素）。
const BUTTON_HIT_PADDING: f32 = 8.0;
const DOUBLE_CLICK_SWALLOW: Duration = Duration::from_millis(600);

pub fn toast_duration() -> Duration {
    DURACION_TOAST
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Previous,
    Next,
}

pub enum DoubleClick {
    Press(Press),
    Consumed,
}

/// 视口按钮与 Toast 组件组成的轻量叠加层。
pub struct ViewportOverlay {
    previous_button: UiButton,
    next_button: UiButton,
    /// 最近一次点击按钮的时间，用于吞掉边界处紧接着到来的双击消息。
    last_button_click: Option<Instant>,
    toast: UiToast,
}

impl ViewportOverlay {
    pub fn new() -> Self {
        Self {
            previous_button: UiButton::new(UiPoint::new(-12.0, 0.0)),
            next_button: UiButton::new(UiPoint::new(12.0, 0.0)),
            last_button_click: None,
            toast: UiToast::new(ToastTransition {
                show_duration: Duration::from_millis(180),
                hide_duration: Duration::from_millis(140),
                easing: Easing::EaseOutCubic,
            }),
        }
    }

    pub fn set_pointer(&mut self, position: Option<(f32, f32)>, now: Instant) -> bool {
        let point = position.map(|(x, y)| UiPoint::new(x, y));
        self.previous_button.pointer_move(point, now)
            | self.next_button.pointer_move(point, now)
    }

    /// 把窗口尺寸、DPI 和是否可用作为抽象数据交给按钮组件。
    pub fn update_layout(
        &mut self,
        tamano: (usize, usize),
        density: f32,
        enabled: bool,
        now: Instant,
    ) -> bool {
        let padding = BUTTON_HIT_PADDING * density;
        let (left, right) = match button_geometry(tamano, density) {
            Some((left, right)) => (left, right),
            None => (UiRect::default(), UiRect::default()),
        };
        let left_changed = self.previous_button.update_layout(left, padding, enabled, now);
        let right_changed = self.next_button.update_layout(right, padding, enabled, now);
        left_changed || right_changed
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.previous_button.is_animating(now)
            || self.next_button.is_animating(now)
            || self.toast.is_animating(now)
    }

    pub fn draw_buttons<'a>(
        &mut self,
        commands: &mut Vec<UiCommand<'a>>,
        now: Instant,
        density: f32,
    ) {
        let style = button_style(density);
        self.previous_button.draw(commands, now, "‹", &style);
        self.next_button.draw(commands, now, "›", &style);
    }

    /// 在视口中央上方显示一条 Toast 提示。
    pub fn show_toast(&mut self, message: &str, now: Instant) {
        self.toast.show(message, now);
    }

    pub fn hide_toast(&mut self, now: Instant) {
        self.toast.hide(now);
    }

    pub fn toast_snapshot(&self, now: Instant) -> Option<crate::ui::ToastSnapshot> {
        self.toast.snapshot(now)
    }

    /// 左键按下：命中可用按钮时记录点击时间并返回对应翻页方向。
    pub fn press(&mut self, point: UiPoint, now: Instant) -> Option<Press> {
        let press = if self.previous_button.pointer_down(point, now) {
            Press::Previous
        } else if self.next_button.pointer_down(point, now) {
            Press::Next
        } else {
            return None;
        };
        self.last_button_click = Some(now);
        Some(press)
    }

    /// 松开左键或鼠标离开时清除按钮按下状态。
    pub fn release(&mut self) -> bool {
        self.previous_button.pointer_up() | self.next_button.pointer_up()
    }

    /// 双击落在按钮上时按一次点击处理；若第一次点击后按钮已隐藏，也吞掉这次双击。
    pub fn double_click(&mut self, point: UiPoint, now: Instant) -> Option<DoubleClick> {
        if let Some(press) = self.press(point, now) {
            return Some(DoubleClick::Press(press));
        }
        let recent = self
            .last_button_click
            .is_some_and(|t| now.saturating_duration_since(t) <= DOUBLE_CLICK_SWALLOW);
        if recent {
            self.last_button_click = Some(now);
            Some(DoubleClick::Consumed)
        } else {
            None
        }
    }
}

fn button_geometry(tamano: (usize, usize), density: f32) -> Option<(UiRect, UiRect)> {
    let diameter = 44.0 * density;
    let margin = 18.0 * density;
    let padding = BUTTON_HIT_PADDING * density;
    let (width, height) = (tamano.0 as f32, tamano.1 as f32);
    if width < diameter * 2.0 + margin * 2.0 + padding * 2.0 || height < diameter + margin * 2.0 {
        return None;
    }
    let y = (height - diameter) * 0.5;
    Some((
        UiRect::new(margin, y, diameter, diameter),
        UiRect::new(width - margin - diameter, y, diameter, diameter),
    ))
}

/// 业务层只向按钮组件提供视觉数据，具体绘制由 UI 组件完成。
fn button_style(density: f32) -> ButtonStyle {
    let visual = |fill: UiColor, border: Option<UiBorder>, text_alpha: f32| ButtonVisual {
        fill: Some(fill),
        border,
        text: UiColor::rgba(255, 255, 255, text_alpha),
    };
    ButtonStyle {
        disabled: visual(UiColor::rgba(22, 24, 30, 0.35), None, 0.45),
        normal: visual(UiColor::rgba(22, 24, 30, 0.55), None, 0.94),
        hovered: visual(UiColor::rgba(22, 24, 30, 0.78), None, 0.94),
        active: visual(UiColor::rgba(10, 12, 16, 0.88), None, 0.94),
        corner_radius: 22.0 * density,
        text_scale: 0.58,
        transition: ButtonTransition {
            duration: Duration::from_millis(120),
            easing: Easing::EaseOutCubic,
            scope: ButtonTransitionScope::ALL,
        },
    }
}

/// 顶部居中 Toast 的视觉数据，位置和大小由视口尺寸与 DPI 决定。
pub fn toast_style(width: usize, density: f32) -> ToastStyle {
    ToastStyle {
        top_margin: 32.0 * density,
        max_width: (width as f32 - 48.0 * density).max(1.0),
        font_size: 14.0 * density,
        padding_x: 14.0 * density,
        padding_y: 7.0 * density,
        fill: UiColor::rgba(0x16, 0x18, 0x1D, 0.82),
        text: UiColor::rgba(255, 255, 255, 0.95),
    }
}