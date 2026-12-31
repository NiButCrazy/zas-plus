//! 图片内容来源：普通磁盘文件或 ZIP 压缩包内的单个条目。

use std::path::{Path, PathBuf};

/// 一张图片的来源。ZIP 条目没有真实磁盘路径，因此用“压缩包路径 + 包内条目路径”表示。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ImageSource {
    File(PathBuf),
    Zip { archive: PathBuf, entry: String },
}

impl ImageSource {
    pub fn from_file(path: impl Into<PathBuf>) -> Self {
        Self::File(path.into())
    }

    pub fn from_zip(archive: impl Into<PathBuf>, entry: impl Into<String>) -> Self {
        Self::Zip { archive: archive.into(), entry: entry.into() }
    }

    pub fn is_zip(&self) -> bool {
        matches!(self, Self::Zip { .. })
    }

    /// 用于缓存键等只需要稳定唯一标识的场景。
    pub fn cache_key(&self) -> PathBuf {
        match self {
            Self::File(path) => path.clone(),
            Self::Zip { archive, entry } => {
                PathBuf::from(format!("{}!{}", archive.to_string_lossy(), entry))
            }
        }
    }

    /// 显示给用户的文件名（不含目录）。
    pub fn file_name(&self) -> String {
        match self {
            Self::File(path) => path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            Self::Zip { entry, .. } => {
                entry.rsplit('/').next().unwrap_or(entry).to_string()
            }
        }
    }

    /// 标题栏显示文本：
    /// - 普通文件默认显示文件名；开启父目录名称后显示“父目录名称 > 文件名”；
    /// - 压缩包图片显示“压缩包名称 > 图片名称”；
    /// - 完整路径模式下显示绝对路径，压缩包条目使用“压缩包完整路径 > 包内条目路径”。
    pub fn display_path(&self, full_path: bool, show_parent_folder: bool) -> String {
        let absolute = |path: &Path| {
            std::path::absolute(path)
                .unwrap_or_else(|_| path.to_path_buf())
                .to_string_lossy()
                .into_owned()
        };
        match (self, full_path) {
            (Self::File(path), false) => {
                if show_parent_folder
                    && let Some(parent) = path.parent().and_then(Path::file_name)
                {
                    format!("{} > {}", parent.to_string_lossy(), self.file_name())
                } else {
                    self.file_name()
                }
            }
            (Self::File(path), true) => absolute(path),
            (Self::Zip { archive, entry }, false) => {
                let archive_name = archive
                    .file_name()
                    .unwrap_or(archive.as_os_str())
                    .to_string_lossy();
                let image_name = entry.rsplit('/').next().unwrap_or(entry);
                format!("{archive_name} > {image_name}")
            }
            (Self::Zip { archive, entry }, true) => format!("{} > {entry}", absolute(archive)),
        }
    }

    /// 不带点号的扩展名。
    pub fn extension(&self) -> Option<String> {
        let name = self.file_name();
        Path::new(&name)
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
    }

    /// ZIP 来源返回压缩包路径和包内路径；普通文件返回 `None`。
    pub fn zip_parts(&self) -> Option<(&Path, &str)> {
        match self {
            Self::Zip { archive, entry } => Some((archive.as_path(), entry.as_str())),
            Self::File(_) => None,
        }
    }

    /// 在资源管理器中定位时使用的真实磁盘路径：普通文件是自身，ZIP 条目是其压缩包。
    pub fn disk_path(&self) -> &Path {
        match self {
            Self::File(path) | Self::Zip { archive: path, .. } => path,
        }
    }
}

impl From<PathBuf> for ImageSource {
    fn from(path: PathBuf) -> Self {
        Self::File(path)
    }
}

impl From<&Path> for ImageSource {
    fn from(path: &Path) -> Self {
        Self::File(path.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_shows_file_name_by_default() {
        let file = ImageSource::from_file(r"C:\pics\demo.png");
        assert_eq!(file.display_path(false, false), "demo.png");
        assert_eq!(file.display_path(true, false), r"C:\pics\demo.png");
    }

    #[test]
    fn title_shows_parent_folder_when_enabled() {
        let file = ImageSource::from_file(r"C:\pics\demo.png");
        assert_eq!(file.display_path(false, true), "pics > demo.png");
        assert_eq!(file.display_path(true, true), r"C:\pics\demo.png");
        let root = ImageSource::from_file(r"C:\demo.png");
        assert_eq!(root.display_path(false, true), "demo.png");
    }

    #[test]
    fn title_shows_archive_and_entry_paths() {
        let zip = ImageSource::from_zip(r"C:\mods\ExtendedAE-1.20-1.4.17-forge.jar", "logo.png");
        assert_eq!(
            zip.display_path(false, false),
            "ExtendedAE-1.20-1.4.17-forge.jar > logo.png"
        );
        assert_eq!(
            zip.display_path(false, true),
            "ExtendedAE-1.20-1.4.17-forge.jar > logo.png"
        );
        assert_eq!(
            zip.display_path(true, false),
            r"C:\mods\ExtendedAE-1.20-1.4.17-forge.jar > logo.png"
        );
    }
}

