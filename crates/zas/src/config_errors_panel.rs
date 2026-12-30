//! 配置错误面板：用现有通用 UI 组件记录并展示 config.toml / input.toml 的诊断信息。

use crate::ui::{Border, Color, Point, Rect, Reveal, TextAlign, UiCommand};
use std::time::{Duration, Instant};

const PANEL_WIDTH: f32 = 500.0;
const CORNER_MARGIN: f32 = 16.0;
const PAD: f32 = 16.0;
const TITLE_HEIGHT: f32 = 21.0;
const TITLE_GAP: f32 = 8.0;
const LINE_HEIGHT: f32 = 20.0;
const FONT_SIZE: f32 = 13.0;
const CHAR_UNIT_PER_PX: f32 = 0.56;

pub struct ConfigErrorPanel {
    reveal: Reveal,
    errors: Vec<String>,
}

impl ConfigErrorPanel {
    pub fn new(errors: Vec<String>) -> Self {
        Self {
            reveal: Reveal::with_durations(
                Point::new(18.0, 0.0),
                Duration::from_millis(160),
                Duration::from_millis(120),
            ),
            errors,
        }
    }

    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    pub fn is_visible(&self) -> bool {
        self.reveal.is_visible()
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.reveal.is_animating(now)
    }

    pub fn show(&mut self, now: Instant) {
        self.reveal.show(now, true);
    }

    pub fn hide(&mut self, now: Instant, animate: bool) {
        self.reveal.hide(now, animate);
    }

    /// 采集一帧的快照并把长错误按面板宽度折行。
    pub fn snapshot(
        &self,
        now: Instant,
        window: (usize, usize),
        density: f32,
        title: &str,
        more_template: &str,
    ) -> Option<ConfigErrorSnapshot> {
        let (opacity, offset) = self.reveal.value(now)?;
        let margin = CORNER_MARGIN * density;
        let width = (PANEL_WIDTH * density).min((window.0 as f32 - margin * 2.0).max(1.0));
        let pad = PAD * density;
        let title_h = TITLE_HEIGHT * density;
        let gap = TITLE_GAP * density;
        let line_h = LINE_HEIGHT * density;
        let font_size = FONT_SIZE * density;
        let inner_width = (width - pad * 2.0).max(1.0);
        let max_units = (inner_width / (font_size * CHAR_UNIT_PER_PX)).floor().max(8.0) as usize;
        let mut lines = Vec::new();
        for error in &self.errors {
            lines.extend(wrap_text(&format!("• {error}"), max_units));
        }
        let header = pad * 2.0 + title_h + gap;
        let max_height = (window.1 as f32 - margin * 2.0).max(1.0);
        let max_lines = (((max_height - header) / line_h).floor() as isize).max(1) as usize;
        if lines.len() > max_lines {
            let omitted = lines.len() - max_lines + 1;
            lines.truncate(max_lines - 1);
            lines.push(more_template.replace("{n}", &omitted.to_string()));
        }
        let height = (header + lines.len() as f32 * line_h).min(max_height);
        let left = window.0 as f32 - margin - width;
        Some(ConfigErrorSnapshot {
            left,
            top: margin,
            width,
            height,
            density,
            opacity,
            offset,
            title: title.to_string(),
            lines,
        })
    }
}

struct Palette {
    fill: Color,
    border: Color,
    title: Color,
    text: Color,
}

/// 面板某一帧的只读快照，持有文字数据以便产出安全的绘制命令。
pub struct ConfigErrorSnapshot {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    density: f32,
    opacity: f32,
    offset: Point,
    title: String,
    lines: Vec<String>,
}

impl ConfigErrorSnapshot {
    pub fn commands<'a>(&'a self, commands: &mut Vec<UiCommand<'a>>) {
        let d = self.density;
        let pad = PAD * d;
        let title_h = TITLE_HEIGHT * d;
        let gap = TITLE_GAP * d;
        let line_h = LINE_HEIGHT * d;
        let x = self.left + self.offset.x;
        let y = self.top + self.offset.y;
        let alpha = self.opacity;
        let palette = Palette {
            fill: Color::rgba(0x16, 0x18, 0x1D, 0.82),
            border: Color::rgba(255, 255, 255, 0.12),
            title: Color::rgba(255, 255, 255, 0.95),
            text: Color::rgba(255, 255, 255, 0.82),
        };
        commands.push(UiCommand::RoundedRect {
            rect: Rect::new(x, y, self.width, self.height),
            radius: 10.0 * d,
            fill: Some(palette.fill.with_alpha(palette.fill.a * alpha)),
            border: Some(Border {
                color: palette.border.with_alpha(palette.border.a * alpha),
                width: d.max(1.0),
            }),
        });
        commands.push(UiCommand::Text {
            rect: Rect::new(x + pad, y + pad, self.width - pad * 2.0, title_h),
            text: &self.title,
            size: 15.0 * d,
            color: palette.title.with_alpha(palette.title.a * alpha),
            align: TextAlign::Left,
        });
        let mut row_y = y + pad + title_h + gap;
        for line in &self.lines {
            commands.push(UiCommand::Text {
                rect: Rect::new(x + pad, row_y, self.width - pad * 2.0, line_h),
                text: line,
                size: FONT_SIZE * d,
                color: palette.text.with_alpha(palette.text.a * alpha),
                align: TextAlign::Left,
            });
            row_y += line_h;
        }
    }
}

/// 按显示宽度折行：ASCII 记 1 个单位，中文等非 ASCII 字符记 2 个单位。
fn wrap_text(text: &str, max_units: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut units = 0;
    for ch in text.chars() {
        let width = if ch.is_ascii() { 1 } else { 2 };
        if units + width > max_units && !current.is_empty() {
            lines.push(std::mem::take(&mut current));
            units = 0;
        }
        current.push(ch);
        units += width;
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn long_errors_wrap_by_display_width() {
        let lines = wrap_text("• config.toml：language 的值无效，中文内容需要按双宽计算", 18);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|line| {
            line.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum::<usize>() <= 18
        }));
    }
}
