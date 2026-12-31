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
