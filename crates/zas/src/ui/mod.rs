//! 通用视口 UI 基础库：几何、颜色、基础组件状态机和绘制命令。
//! 不包含任何具体图片查看器业务逻辑。

use std::ops::{Add, Mul};

mod animation;
mod button;
mod toast;

pub use animation::{Easing, Lerp, Reveal, Tween};
pub use button::{Button, ButtonStyle, ButtonTransition, ButtonTransitionScope, ButtonVisual};
pub use toast::{Toast, ToastSnapshot, ToastStyle, ToastTransition};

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

/// 单行文本的水平对齐方式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// 圆角矩形边框。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Border {
    pub color: Color,
    pub width: f32,
}

/// 渲染无关的 UI 绘制命令；所有尺寸和坐标都已换算成物理像素。
#[derive(Clone, Copy, Debug)]
pub enum UiCommand<'a> {
    RoundedRect { rect: Rect, radius: f32, fill: Option<Color>, border: Option<Border> },
    Text { rect: Rect, text: &'a str, size: f32, color: Color, align: TextAlign },
    Pill {
        text: &'a str,
        top: f32,
        max_width: f32,
        font_size: f32,
        padding_x: f32,
        padding_y: f32,
        fill: Color,
        text_color: Color,
    },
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
}

