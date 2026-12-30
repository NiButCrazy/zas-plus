//! 通用按钮组件：状态机、过渡配置与绘制命令。

use std::time::{Duration, Instant};

use super::{Border, Color, Easing, Lerp, Point, Rect, Reveal, TextAlign, Tween, UiCommand};

/// 按钮的交互状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonState {
    Disabled,
    Normal,
    Hovered,
    Active,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonVisual {
    pub fill: Option<Color>,
    pub border: Option<Border>,
    pub text: Color,
}

impl Lerp for ButtonVisual {
    fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            fill: lerp_optional_color(self.fill, other.fill, t),
            border: lerp_optional_border(self.border, other.border, t),
            text: self.text.lerp(other.text, t),
        }
    }
}

fn lerp_optional_color(a: Option<Color>, b: Option<Color>, t: f32) -> Option<Color> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.lerp(b, t)),
        (Some(a), None) => Some(a.with_alpha(a.a * (1.0 - t))),
        (None, Some(b)) => Some(b.with_alpha(b.a * t)),
        (None, None) => None,
    }
}

fn lerp_optional_border(a: Option<Border>, b: Option<Border>, t: f32) -> Option<Border> {
    match (a, b) {
        (Some(a), Some(b)) => Some(Border {
            color: a.color.lerp(b.color, t),
            width: a.width.lerp(b.width, t),
        }),
        (Some(a), None) => Some(Border {
            color: a.color.with_alpha(a.color.a * (1.0 - t)),
            width: a.width,
        }),
        (None, Some(b)) => Some(Border { color: b.color.with_alpha(b.color.a * t), width: b.width }),
        (None, None) => None,
    }
}

/// 颜色过渡的作用范围；默认全部参与过渡。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonTransitionScope {
    pub fill: bool,
    pub border: bool,
    pub text: bool,
}

impl Default for ButtonTransitionScope {
    fn default() -> Self {
        Self::ALL
    }
}

impl ButtonTransitionScope {
    pub const NONE: Self = Self { fill: false, border: false, text: false };
    pub const ALL: Self = Self { fill: true, border: true, text: true };

    fn affects(self, from: ButtonVisual, to: ButtonVisual) -> bool {
        (self.fill && from.fill != to.fill)
            || (self.border && from.border != to.border)
            || (self.text && from.text != to.text)
    }
}

/// 外部定义的按钮过渡配置；可直接使用默认配置或按需覆盖。
#[derive(Clone, Copy, Debug)]
pub struct ButtonTransition {
    pub duration: Duration,
    pub easing: Easing,
    pub scope: ButtonTransitionScope,
}

impl Default for ButtonTransition {
    fn default() -> Self {
        Self {
            duration: Duration::from_millis(120),
            easing: Easing::EaseOutCubic,
            scope: ButtonTransitionScope::ALL,
        }
    }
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
    pub transition: ButtonTransition,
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
    visual: Option<Tween<ButtonVisual>>,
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
            visual: None,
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
            || self.visual.as_ref().is_some_and(|visual| visual.is_animating(now))
    }

    fn sync_visual(&mut self, target: ButtonVisual, transition: ButtonTransition, now: Instant) {
        match &mut self.visual {
            None => self.visual = Some(Tween::settled(target)),
            Some(visual) => {
                if visual.target() != target && transition.scope.affects(visual.target(), target) {
                    if transition.duration.is_zero() {
                        *visual = Tween::settled(target);
                    } else {
                        visual.retarget(target, now, transition.duration, transition.easing);
                    }
                }
            }
        }
    }

    /// 生成当前帧的按钮绘制命令；显隐动画结束后不再产生命令。
    pub fn draw<'a>(
        &mut self,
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
        let target = style.visual(self.state());
        self.sync_visual(target, style.transition, now);
        let transitioned = self.visual.as_ref().map_or(target, |visual| visual.value(now));
        let scope = style.transition.scope;
        let visual = ButtonVisual {
            fill: if scope.fill { transitioned.fill } else { target.fill },
            border: if scope.border { transitioned.border } else { target.border },
            text: if scope.text { transitioned.text } else { target.text },
        };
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

#[cfg(test)]
mod tests {
    use super::*;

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
            active: visual(Color::rgb(100, 100, 100), Some(Border { color: Color::rgb(255, 255, 255), width: 1.0 })),
            corner_radius: 10.0,
            text_scale: 0.5,
            transition: ButtonTransition::default(),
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
        let settled = shown + style.transition.duration;
        commands.clear();
        button.draw(&mut commands, settled, ">", &style);
        match commands[0] {
            UiCommand::RoundedRect { border, .. } => assert!(border.is_none()),
            _ => panic!("第一个命令应为按钮圆角矩形"),
        }
    }

    fn button_fill(commands: &[UiCommand]) -> Option<Color> {
        match commands.first() {
            Some(UiCommand::RoundedRect { fill, .. }) => *fill,
            _ => None,
        }
    }

    #[test]
    fn button_colors_transition_between_states() {
        let t0 = Instant::now();
        let rect = Rect::new(10.0, 20.0, 40.0, 40.0);
        let style = button_style();
        let mut button = Button::new(Point::ZERO);
        button.update_layout(rect, 0.0, true, t0);
        button.pointer_move(Some(Point::new(15.0, 25.0)), t0);
        let shown = t0 + Duration::from_millis(200);
        let mut commands = Vec::new();
        button.draw(&mut commands, shown, ">", &style);
        let hover_fill = button_fill(&commands).expect("悬停时应绘制填充");
        assert_eq!(Some(hover_fill), style.hovered.fill);

        button.pointer_down(Point::new(15.0, 25.0), shown);
        commands.clear();
        button.draw(&mut commands, shown, ">", &style);
        assert!(button.is_animating(shown));

        let mid = shown + Duration::from_millis(60);
        commands.clear();
        button.draw(&mut commands, mid, ">", &style);
        let mid_fill = button_fill(&commands).expect("过渡中应绘制填充");
        assert_ne!(Some(mid_fill), style.hovered.fill);
        assert_ne!(Some(mid_fill), style.active.fill);

        let end = shown + style.transition.duration;
        commands.clear();
        button.draw(&mut commands, end, ">", &style);
        assert_eq!(button_fill(&commands), style.active.fill);
        assert!(!button.is_animating(end));
    }

    #[test]
    fn button_transition_respects_external_scope_and_duration() {
        let t0 = Instant::now();
        let rect = Rect::new(10.0, 20.0, 40.0, 40.0);
        let mut style = button_style();
        style.transition.scope = ButtonTransitionScope { fill: true, border: false, text: false };
        let mut button = Button::new(Point::ZERO);
        button.update_layout(rect, 0.0, true, t0);
        button.pointer_move(Some(Point::new(15.0, 25.0)), t0);
        let shown = t0 + Duration::from_millis(200);
        let mut commands = Vec::new();
        button.draw(&mut commands, shown, ">", &style);
        button.pointer_down(Point::new(15.0, 25.0), shown);
        commands.clear();
        button.draw(&mut commands, shown, ">", &style);
        let mid = shown + Duration::from_millis(60);
        commands.clear();
        button.draw(&mut commands, mid, ">", &style);
        let mid_fill = button_fill(&commands).expect("应绘制填充");
        assert_ne!(Some(mid_fill), style.hovered.fill);
        assert_ne!(Some(mid_fill), style.active.fill);
        match commands[0] {
            UiCommand::RoundedRect { border, .. } => assert_eq!(border, style.active.border),
            _ => panic!("第一个命令应为按钮圆角矩形"),
        }

        style.transition.duration = Duration::ZERO;
        let mut instant = Button::new(Point::ZERO);
        instant.update_layout(rect, 0.0, true, t0);
        instant.pointer_move(Some(Point::new(15.0, 25.0)), t0);
        commands.clear();
        instant.draw(&mut commands, shown, ">", &style);
        instant.pointer_down(Point::new(15.0, 25.0), shown);
        commands.clear();
        instant.draw(&mut commands, shown, ">", &style);
        assert_eq!(button_fill(&commands), style.active.fill);
        assert!(!instant.is_animating(shown));
    }
}

