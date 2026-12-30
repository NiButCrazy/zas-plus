//! 通用视口 UI 基础库：几何、颜色、过渡动画、基础组件状态机和绘制命令。
//! 不包含任何具体图片查看器业务逻辑。

use std::ops::{Add, Mul};
use std::time::{Duration, Instant};

pub const DEFAULT_SHOW_DURATION: Duration = Duration::from_millis(180);
pub const DEFAULT_HIDE_DURATION: Duration = Duration::from_millis(140);

/// 二维坐标或位移，单位为物理像素。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl Add for Point {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl Mul<f32> for Point {
    type Output = Self;

    fn mul(self, scale: f32) -> Self {
        Self::new(self.x * scale, self.y * scale)
    }
}

/// 视口坐标中的矩形，单位为物理像素。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    pub fn contains(self, point: Point) -> bool {
        if self.width <= 0.0 || self.height <= 0.0 {
            return false;
        }
        point.x >= self.x
            && point.x <= self.x + self.width
            && point.y >= self.y
            && point.y <= self.y + self.height
    }

    pub fn translated(self, offset: Point) -> Self {
        Self { x: self.x + offset.x, y: self.y + offset.y, ..self }
    }

    pub fn inset(self, amount: f32) -> Self {
        let width = (self.width - amount * 2.0).max(0.0);
        let height = (self.height - amount * 2.0).max(0.0);
        Self { x: self.x + amount, y: self.y + amount, width, height }
    }
}

/// 简单的 RGBA 颜色，分量范围为 0.0 到 1.0。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a)
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 1.0)
    }

    pub fn with_alpha(self, alpha: f32) -> Self {
        Self { a: alpha, ..self }
    }
}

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

/// 单行文本的水平对齐方式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// 圆角矩形边框。
#[derive(Clone, Copy, Debug)]
pub struct Border {
    pub color: Color,
    pub width: f32,
}

/// 渲染无关的 UI 绘制命令；所有尺寸和坐标都已换算成物理像素。
#[derive(Clone, Copy, Debug)]
pub enum UiCommand<'a> {
    RoundedRect { rect: Rect, radius: f32, fill: Option<Color>, border: Option<Border> },
    Text { rect: Rect, text: &'a str, size: f32, color: Color, align: TextAlign },
}

/// 一帧里交给渲染器执行的 UI 命令列表。
#[derive(Clone, Copy, Debug)]
pub struct UiFrame<'a> {
    pub opacity: f32,
    pub offset: Point,
    pub commands: &'a [UiCommand<'a>],
}

impl<'a> UiFrame<'a> {
    pub fn new(commands: &'a [UiCommand<'a>]) -> Self {
        Self { opacity: 1.0, offset: Point::ZERO, commands }
    }

    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn with_offset(mut self, offset: Point) -> Self {
        self.offset = offset;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
}

impl<'a> Default for UiFrame<'a> {
    fn default() -> Self {
        Self { opacity: 1.0, offset: Point::ZERO, commands: &[] }
    }
}

/// 按钮的交互状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonState {
    Disabled,
    Normal,
    Hovered,
    Active,
}

/// 按钮在某一状态下的基础视觉数据。
#[derive(Clone, Copy, Debug)]
pub struct ButtonVisual {
    pub fill: Option<Color>,
    pub border: Option<Border>,
    pub text: Color,
}

/// 通用按钮样式；业务层只提供颜色、边框等抽象数据，绘制由组件完成。
#[derive(Clone, Copy, Debug)]
pub struct ButtonStyle {
    pub disabled: ButtonVisual,
    pub normal: ButtonVisual,
    pub hovered: ButtonVisual,
    pub active: ButtonVisual,
    pub corner_radius: f32,
    pub text_scale: f32,
}

impl ButtonStyle {
    pub fn visual(&self, state: ButtonState) -> ButtonVisual {
        match state {
            ButtonState::Disabled => self.disabled,
            ButtonState::Normal => self.normal,
            ButtonState::Hovered => self.hovered,
            ButtonState::Active => self.active,
        }
    }
}

/// 通用按钮组件：内部维护指针、悬停、按下、禁用状态以及悬停显隐过渡。
pub struct Button {
    rect: Rect,
    hit_padding: f32,
    enabled: bool,
    pointer: Option<Point>,
    pressed: bool,
    reveal: Reveal,
}

impl Button {
    /// 鼠标进入或触发的过渡从 `slide` 方向滑入。
    pub fn new(slide: Point) -> Self {
        Self {
            rect: Rect::default(),
            hit_padding: 0.0,
            enabled: false,
            pointer: None,
            pressed: false,
            reveal: Reveal::new(slide),
        }
    }

    fn hit_rect(&self) -> Rect {
        self.rect.inset(-self.hit_padding)
    }

    pub fn rect(&self) -> Rect {
        self.rect
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_hovered(&self) -> bool {
        self.enabled && self.pointer.is_some_and(|point| self.hit_rect().contains(point))
    }

    pub fn state(&self) -> ButtonState {
        if !self.enabled {
            ButtonState::Disabled
        } else if self.is_hovered() {
            if self.pressed { ButtonState::Active } else { ButtonState::Hovered }
        } else {
            ButtonState::Normal
        }
    }

    fn sync_reveal(&mut self, now: Instant) -> bool {
        let visible = matches!(self.state(), ButtonState::Hovered | ButtonState::Active);
        if visible {
            self.reveal.show(now, true)
        } else {
            self.reveal.hide(now, true)
        }
    }

    /// 更新按钮区域、命中扩张和可用状态；禁用时不响应悬停和点击。
    pub fn update_layout(
        &mut self,
        rect: Rect,
        hit_padding: f32,
        enabled: bool,
        now: Instant,
    ) -> bool {
        let changed = self.rect != rect || self.hit_padding != hit_padding || self.enabled != enabled;
        self.rect = rect;
        self.hit_padding = hit_padding;
        self.enabled = enabled;
        if !enabled {
            self.pressed = false;
        }
        self.sync_reveal(now) || changed
    }

    /// 指针移动或离开；返回是否需要重绘。
    pub fn pointer_move(&mut self, pointer: Option<Point>, now: Instant) -> bool {
        if self.pointer == pointer {
            return false;
        }
        self.pointer = pointer;
        if !self.is_hovered() {
            self.pressed = false;
        }
        self.sync_reveal(now)
    }

    /// 左键按下；命中且可用时进入 Active 并返回 true。
    pub fn pointer_down(&mut self, point: Point, now: Instant) -> bool {
        if !self.enabled || !self.hit_rect().contains(point) {
            return false;
        }
        self.pointer = Some(point);
        self.pressed = true;
        self.reveal.show(now, true);
        true
    }

    /// 左键松开；返回是否从按下状态恢复。
    pub fn pointer_up(&mut self) -> bool {
        std::mem::replace(&mut self.pressed, false)
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.reveal.is_animating(now)
    }

    /// 生成当前帧的按钮绘制命令；显隐动画结束后不再产生命令。
    pub fn draw<'a>(
        &self,
        commands: &mut Vec<UiCommand<'a>>,
        now: Instant,
        label: &'a str,
        style: &ButtonStyle,
    ) {
        let Some((opacity, offset)) = self.reveal.value(now) else { return };
        let moved = self.rect.translated(offset);
        if moved.width <= 0.0 || moved.height <= 0.0 {
            return;
        }
        let visual = style.visual(self.state());
        let apply = |color: Color| color.with_alpha(color.a * opacity);
        let max_radius = moved.width.min(moved.height) * 0.5;
        commands.push(UiCommand::RoundedRect {
            rect: moved,
            radius: style.corner_radius.clamp(0.0, max_radius),
            fill: visual.fill.map(apply),
            border: visual.border.map(|border| Border {
                color: apply(border.color),
                width: border.width,
            }),
        });
        if label.is_empty() || style.text_scale <= 0.0 {
            return;
        }
        let size = moved.width * style.text_scale;
        let text_rect = Rect::new(
            moved.x,
            moved.y + moved.height * 0.5 - size * 0.72,
            moved.width,
            size * 1.5,
        );
        commands.push(UiCommand::Text {
            rect: text_rect,
            text: label,
            size,
            color: apply(visual.text),
            align: TextAlign::Center,
        });
    }
}

/// 返回最后一个命中的区域，适合同一帧里按绘制顺序排列的点击区域。
pub fn hit_test(pointer: Point, regions: &[(usize, Rect)]) -> Option<usize> {
    regions.iter().rev().find(|(_, rect)| rect.contains(pointer)).map(|(id, _)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_translate_and_inset() {
        let rect = Rect::new(16.0, 24.0, 300.0, 62.0);
        assert!(rect.contains(Point::new(20.0, 30.0)));
        assert!(!rect.contains(Point::new(10.0, 30.0)));
        assert!(rect.contains(Point::new(316.0, 86.0)));

        let moved = rect.translated(Point::new(-10.0, 5.0));
        assert_eq!(moved, Rect::new(6.0, 29.0, 300.0, 62.0));

        let inner = rect.inset(12.0);
        assert_eq!(inner, Rect::new(28.0, 36.0, 276.0, 38.0));
    }

    #[test]
    fn hit_test_prefers_the_topmost_region() {
        let regions =
            [(1, Rect::new(0.0, 0.0, 100.0, 100.0)), (2, Rect::new(40.0, 40.0, 80.0, 80.0))];
        assert_eq!(hit_test(Point::new(10.0, 10.0), &regions), Some(1));
        assert_eq!(hit_test(Point::new(50.0, 50.0), &regions), Some(2));
        assert_eq!(hit_test(Point::new(200.0, 200.0), &regions), None);
    }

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

    fn button_style() -> ButtonStyle {
        let visual = |fill: Color, border: Option<Border>| ButtonVisual {
            fill: Some(fill),
            border,
            text: Color::rgb(255, 255, 255),
        };
        ButtonStyle {
            disabled: visual(Color::rgb(40, 40, 40), None),
            normal: visual(Color::rgb(60, 60, 60), None),
            hovered: visual(Color::rgb(80, 80, 80), None),
            active: visual(Color::rgb(80, 80, 80), Some(Border { color: Color::rgb(255, 255, 255), width: 1.0 })),
            corner_radius: 10.0,
            text_scale: 0.5,
        }
    }

    #[test]
    fn button_handles_enter_hover_active_and_disable() {
        let t0 = Instant::now();
        let rect = Rect::new(10.0, 20.0, 40.0, 40.0);
        let mut button = Button::new(Point::ZERO);
        assert_eq!(button.state(), ButtonState::Disabled);
        assert!(!button.pointer_down(Point::new(15.0, 25.0), t0));

        assert!(button.update_layout(rect, 8.0, true, t0));
        assert_eq!(button.state(), ButtonState::Normal);
        assert!(button.pointer_move(Some(Point::new(15.0, 25.0)), t0));
        assert_eq!(button.state(), ButtonState::Hovered);
        assert!(button.is_animating(t0));

        assert!(button.pointer_down(Point::new(15.0, 25.0), t0));
        assert_eq!(button.state(), ButtonState::Active);
        assert!(button.pointer_up());
        assert_eq!(button.state(), ButtonState::Hovered);

        // 移出命中区后回到普通状态并开始淡出。
        let mid = t0 + Duration::from_millis(100);
        assert!(button.pointer_move(Some(Point::new(200.0, 200.0)), mid));
        assert_eq!(button.state(), ButtonState::Normal);
        assert!(button.is_animating(mid));

        // 禁用时忽略悬停和点击，并清除按下状态。
        assert!(button.pointer_move(Some(Point::new(15.0, 25.0)), mid));
        assert!(button.pointer_down(Point::new(15.0, 25.0), mid));
        assert_eq!(button.state(), ButtonState::Active);
        assert!(button.update_layout(rect, 8.0, false, mid));
        assert_eq!(button.state(), ButtonState::Disabled);
        assert!(!button.pointer_down(Point::new(15.0, 25.0), mid));
        let _ = button.pointer_move(None, mid);
        assert_eq!(button.state(), ButtonState::Disabled);
    }

    #[test]
    fn button_draw_only_adds_active_border_and_respects_hidden_reveal() {
        let t0 = Instant::now();
        let rect = Rect::new(10.0, 20.0, 40.0, 40.0);
        let mut button = Button::new(Point::ZERO);
        let style = button_style();
        let mut commands = Vec::new();
        button.draw(&mut commands, t0, ">", &style);
        assert!(commands.is_empty());

        button.update_layout(rect, 0.0, true, t0);
        button.pointer_down(Point::new(15.0, 25.0), t0);
        let shown = t0 + Duration::from_millis(300);
        button.draw(&mut commands, shown, ">", &style);
        assert_eq!(commands.len(), 2);
        match commands[0] {
            UiCommand::RoundedRect { border, .. } => assert!(border.is_some()),
            _ => panic!("第一个命令应为按钮圆角矩形"),
        }
        match commands[1] {
            UiCommand::Text { text, .. } => assert_eq!(text, ">"),
            _ => panic!("第二个命令应为按钮文字"),
        }

        button.pointer_up();
        commands.clear();
        button.draw(&mut commands, shown, ">", &style);
        match commands[0] {
            UiCommand::RoundedRect { border, .. } => assert!(border.is_none()),
            _ => panic!("第一个命令应为按钮圆角矩形"),
        }
    }
}
