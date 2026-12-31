//! 与其他软件的命令行集成扩展。
//!
//! 每个集成模块负责识别对应软件传入的参数，并在匹配时转换成 Zas 自己的位置参数。

use std::ffi::OsString;
use std::path::PathBuf;

pub mod bandiview;

/// 尝试将外部软件的命令行转发为 Zas 可识别的参数。
/// 返回 `None` 表示没有匹配任何扩展，继续使用 Zas 原有解析逻辑。
pub fn forward_args(args: &[OsString]) -> Option<Vec<PathBuf>> {
    bandiview::forward_args(args)
}
