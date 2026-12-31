use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW, StrCmpLogicalW,
};
use windows::core::PCWSTR;

use crate::image_source::ImageSource;
use crate::shell_props::{ShellNeeds, ShellPropertyReader, ShellSortValues};

/// ZIP 图库的浏览范围：默认当前图片所在包内目录，也可临时切到整个压缩包。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ArchiveScope {
    #[default]
    Folder,
    Archive,
}

pub const EXTENSIONES: [&str; 13] = [
    "jpg", "jpeg", "jpe", "jfif", "png", "webp", "gif", "bmp", "heic", "heif", "hif", "avif", "svg",
];

/// 图库排序方式，配置项 `sort_mode` 与右键菜单共用。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SortMode {
    /// 默认自然名称升序。
    #[default]
    Default,
    /// 文件大小，默认从大到小。
    Size,
    /// 修改时间，默认从新到旧。
    Modified,
    /// 跟随资源管理器的排序状态；无法读取时回退默认名称升序。
    Explorer,
}

/// 实际参与比较的列。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortColumn {
    Name,
    Type,
    Size,
    Modified,
    Created,
    /// 资源管理器的“日期”（System.ItemDate）：图片优先拍摄时间，否则取创建/修改中较早者。
    ItemDate,
    /// 资源管理器的“标记”（System.Keywords），多值文本按显示顺序拼接后自然比较。
    Keywords,
    /// 资源管理器的“拍摄日期”（System.Photo.DateTaken）。
    DateTaken,
    /// 资源管理器的“分辨率”（System.Image.Dimensions）。
    Dimensions,
    /// 资源管理器的“分级”（System.Rating）。
    Rating,
}

/// 单列排序条件。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SortCriterion {
    pub column: SortColumn,
    pub descending: bool,
}

/// 一次完整的图库排序描述。
#[derive(Clone, Debug)]
pub struct SortSpec {
    /// 多列排序条件；为空时回退默认名称升序。
    pub criteria: Vec<SortCriterion>,
    /// 是否把最终排序结果整体反转。
    pub reverse: bool,
}

impl SortSpec {
    pub fn for_mode(mode: SortMode, reverse: bool) -> Self {
        let criterion = |column, descending| SortCriterion { column, descending };
        let criteria = match mode {
            SortMode::Default => vec![criterion(SortColumn::Name, false)],
            SortMode::Size => vec![criterion(SortColumn::Size, true)],
            SortMode::Modified => vec![criterion(SortColumn::Modified, true)],
            SortMode::Explorer => Vec::new(),
        };
        Self { criteria, reverse }
    }
}

impl Default for SortSpec {
    fn default() -> Self {
        Self::for_mode(SortMode::Default, false)
    }
}

/// Las imágenes de una carpeta, en el orden en que las muestra el Explorador por nombre.
#[derive(Clone)]
pub struct Galeria {
    rutas: Vec<ImageSource>,
    actual: usize,
    /// 目录枚举或上一次兜底取得的基础元数据；切换排序时优先复用，避免重复读盘。
    metas: HashMap<ImageSource, CachedMeta>,
    /// ZIP 来源时记录压缩包路径和当前浏览范围。
    archivo: Option<(PathBuf, ArchiveScope)>,
}

impl Galeria {
    /// Solo la foto abierta, hasta que se termine de leer la carpeta.
    pub fn de_una(ruta: impl Into<ImageSource>) -> Self {
        Self::with_zip_scope(ruta, ArchiveScope::Folder)
    }

    /// 按指定排序条件返回压缩包内排序后的第一张图片。
    /// 仅传入压缩包路径时，用它作为默认首张图片，保证与图库展示顺序一致。
    pub fn first_zip_entry(archivo: &Path, sort_spec: &SortSpec) -> Option<String> {
        let lista = crate::zip_source::list_images(archivo).ok()?;
        let primera = lista.first()?.name.clone();
        let galeria = Self::from_zip_with_sort(archivo, &primera, ArchiveScope::Archive, sort_spec);
        galeria.sources().iter().find_map(|source| match source {
            ImageSource::Zip { entry, .. } => Some(entry.clone()),
            ImageSource::File(_) => None,
        })
    }

    /// 以指定 ZIP 浏览范围创建只含当前图片的占位图库。
    pub fn with_zip_scope(ruta: impl Into<ImageSource>, scope: ArchiveScope) -> Self {
        let source = ruta.into();
        let archivo = source
            .zip_parts()
            .map(|(a, _)| (a.to_path_buf(), scope));
        Self { rutas: vec![source], actual: 0, metas: HashMap::new(), archivo }
    }

    /// Lee la carpeta de `ruta` con el orden predeterminado. Si no se puede, queda la foto sola.
    pub fn de_carpeta(ruta: &Path) -> Self {
        Self::from_folder_with_sort(ruta, &SortSpec::default())
    }

    /// 按指定排序条件读取文件夹，并保持当前打开的图片为选中项。
    pub fn from_folder_with_sort(ruta: &Path, sort_spec: &SortSpec) -> Self {
        let fuente_actual = ImageSource::File(ruta.to_path_buf());
        let needs = SortNeeds::for_spec(sort_spec);
        let shell_reader = needs.shell.any().then(ShellPropertyReader::new);
        let mut metas = HashMap::new();
        let mut type_cache = TypeNameCache::default();
        let mut entries: Vec<Entry> = Vec::new();
        if let Some(read_dir) = ruta.parent().and_then(|c| std::fs::read_dir(c).ok()) {
            for dir_entry in read_dir.flatten() {
                let path = dir_entry.path();
                if !es_imagen(&path) {
                    continue;
                }
                // Windows 下 DirEntry::metadata 直接复用 FindNextFileW 返回的 WIN32_FIND_DATAW，
                // 不会再次打开文件，省掉每张图一次 CreateFileW / GetFileInformationByHandle。
                let mut cached = CachedMeta::from_metadata(dir_entry.metadata().ok());
                Entry::prepare_cached(&path, &mut cached, needs, shell_reader.as_ref());
                let source = ImageSource::File(path.clone());
                let entry = Entry::from_cached(
                    source.clone(),
                    &cached,
                    needs,
                    &mut type_cache,
                );
                metas.insert(source, cached);
                entries.push(entry);
            }
        }
        // El archivo abierto entra siempre, aunque tenga una extensión rara.
        if !entries.iter().any(|e| e.path == fuente_actual) {
            let mut cached = CachedMeta::from_path(ruta);
            Entry::prepare_cached(ruta, &mut cached, needs, shell_reader.as_ref());
            let entry = Entry::from_cached(
                fuente_actual.clone(),
                &cached,
                needs,
                &mut type_cache,
            );
            metas.insert(fuente_actual.clone(), cached);
            entries.push(entry);
        }
        sort_entries(&mut entries, sort_spec);
        let rutas: Vec<ImageSource> = entries.into_iter().map(|e| e.path).collect();
        let actual = rutas.iter().position(|p| p == &fuente_actual).unwrap_or(0);
        Self { rutas, actual, metas, archivo: None }
    }

    /// 从 ZIP 压缩包构建图库；中央目录解析结果会缓存复用。
    pub fn from_zip_with_sort(
        archivo: &Path,
        entrada: &str,
        scope: ArchiveScope,
        sort_spec: &SortSpec,
    ) -> Self {
        let canonica = crate::zip_source::list_images(archivo)
            .ok()
            .and_then(|lista| {
                lista
                    .iter()
                    .find(|item| item.name.eq_ignore_ascii_case(entrada))
                    .map(|item| item.name.clone())
            })
            .unwrap_or_else(|| entrada.to_string());
        let actual = ImageSource::from_zip(archivo.to_path_buf(), canonica.clone());
        let directorio = directorio_entrada(&canonica);
        let mut metas = HashMap::new();
        let mut type_cache = TypeNameCache::default();
        let mut entries: Vec<Entry> = Vec::new();
        if let Ok(lista) = crate::zip_source::list_images(archivo) {
            for item in lista.iter() {
                if scope == ArchiveScope::Folder
                    && directorio_entrada(&item.name) != directorio
                {
                    continue;
                }
                let source = ImageSource::from_zip(archivo.to_path_buf(), item.name.clone());
                let cached = CachedMeta {
                    size: item.size,
                    modified: item.modified,
                    created: item.modified,
                    item_date: Some(item.modified),
                    shell: ShellSortValues::default(),
                };
                let entry = Entry::from_cached(source.clone(), &cached, SortNeeds::default(), &mut type_cache);
                metas.insert(source, cached);
                entries.push(entry);
            }
        }
        if !entries.iter().any(|e| e.path == actual) {
            let mut cached = CachedMeta::default();
            if let Some((size, modified)) = crate::zip_source::entry_metadata(archivo, &canonica) {
                cached = CachedMeta {
                    size,
                    modified,
                    created: modified,
                    item_date: Some(modified),
                    shell: ShellSortValues::default(),
                };
            }
            let entry = Entry::from_cached(actual.clone(), &cached, SortNeeds::default(), &mut type_cache);
            metas.insert(actual.clone(), cached);
            entries.push(entry);
        }
        // ZIP 没有资源管理器 Shell 属性；Explorer 模式在业务层已回退为默认名称排序。
        sort_entries(&mut entries, sort_spec);
        let rutas: Vec<ImageSource> = entries.into_iter().map(|e| e.path).collect();
        let actual = rutas.iter().position(|p| p == &actual).unwrap_or(0);
        Self {
            rutas,
            actual,
            metas,
            archivo: Some((archivo.to_path_buf(), scope)),
        }
    }

    pub fn is_zip(&self) -> bool {
        self.archivo.is_some()
    }

    pub fn zip_scope(&self) -> Option<ArchiveScope> {
        self.archivo.as_ref().map(|(_, scope)| *scope)
    }

    pub fn current_source(&self) -> &ImageSource {
        &self.rutas[self.actual]
    }

    /// 当前图库按排序后的全部来源。
    pub fn sources(&self) -> &[ImageSource] {
        &self.rutas
    }

    /// 仅对当前图库重新排序，不重新枚举目录，并保留当前图片。
    pub fn reorder(&mut self, sort_spec: &SortSpec) {
        let is_zip = self.archivo.is_some();
        let needs = if is_zip { SortNeeds::default() } else { SortNeeds::for_spec(sort_spec) };
        let shell_reader = (!is_zip && needs.shell.any()).then(ShellPropertyReader::new);
        let mut type_cache = TypeNameCache::default();
        let current_source = self.current_source().clone();
        let rutas = std::mem::take(&mut self.rutas);
        let mut entries: Vec<Entry> = Vec::with_capacity(rutas.len());
        for source in rutas {
            if let ImageSource::File(path) = &source {
                if !self.metas.contains_key(&source) {
                    let mut cached = CachedMeta::from_path(path);
                    Entry::prepare_cached(path, &mut cached, needs, shell_reader.as_ref());
                    self.metas.insert(source.clone(), cached);
                } else if needs.shell.any() {
                    let cached = self.metas.get_mut(&source).expect("meta recién comprobada");
                    Entry::prepare_cached(path, cached, needs, shell_reader.as_ref());
                }
            } else if !self.metas.contains_key(&source) {
                let cached = CachedMeta::default();
                self.metas.insert(source.clone(), cached);
            }
            let cached = &self.metas[&source];
            entries.push(Entry::from_cached(source.clone(), cached, needs, &mut type_cache));
        }
        sort_entries(&mut entries, sort_spec);
        self.rutas = entries.into_iter().map(|e| e.path).collect();
        self.actual = self.rutas.iter().position(|p| p == &current_source).unwrap_or(0);
    }

    pub fn actual(&self) -> &ImageSource {
        &self.rutas[self.actual]
    }

    /// 按来源选中当前图片；不在图库中时返回 `false` 并保持原选中项。
    pub fn select_source(&mut self, source: &ImageSource) -> bool {
        let Some(index) = self.rutas.iter().position(|p| p == source) else {
            return false;
        };
        self.actual = index;
        true
    }

    /// 兼容旧调用：按磁盘路径选中。
    pub fn select_path(&mut self, path: &Path) -> bool {
        self.select_source(&ImageSource::File(path.to_path_buf()))
    }

    /// Posición para mostrar, desde 1, y total.
    pub fn posicion(&self) -> (usize, usize) {
        (self.actual + 1, self.rutas.len())
    }

    /// Avanza o retrocede dando la vuelta en los extremos. `false` si no hay a dónde ir.
    pub fn mover(&mut self, pasos: isize) -> bool {
        let nuevo = self.a_distancia(pasos);
        std::mem::replace(&mut self.actual, nuevo) != nuevo
    }

    /// 指定步数和是否循环时，图片列表是否还能向该方向移动。
    pub fn can_move(&self, steps: isize, wrap: bool) -> bool {
        if steps == 0 || self.rutas.len() < 2 {
            return false;
        }
        if wrap {
            return true;
        }
        let target = self.actual as isize + steps;
        target >= 0 && (target as usize) < self.rutas.len()
    }

    /// 按指定步数移动；`wrap` 为 true 时首尾循环，否则到边界停止。
    pub fn move_by(&mut self, steps: isize, wrap: bool) -> bool {
        if !self.can_move(steps, wrap) {
            return false;
        }
        self.mover(steps)
    }

    pub fn ir_al_extremo(&mut self, final_: bool) -> bool {
        let nuevo = if final_ { self.rutas.len() - 1 } else { 0 };
        std::mem::replace(&mut self.actual, nuevo) != nuevo
    }

    /// La actual y sus vecinas, por orden de urgencia según hacia dónde se viene avanzando.
    pub fn cercanas(&self, hacia: isize) -> Vec<ImageSource> {
        let mut lista: Vec<ImageSource> = Vec::new();
        for pasos in [0, hacia, 2 * hacia, -hacia] {
            let p = &self.rutas[self.a_distancia(pasos)];
            if !lista.contains(p) {
                lista.push(p.clone());
            }
        }
        lista
    }

    /// 按浏览方向返回最多三张预加载目标：前方两张、后方一张。
    /// 是否绕回由 `wrap` 决定，方向为 0 时按向前处理。
    pub fn preload_order(&self, direction: isize, wrap: bool) -> Vec<ImageSource> {
        let direction = if direction < 0 { -1 } else { 1 };
        let mut list = Vec::new();
        for steps in [direction, 2 * direction, -direction] {
            if !self.can_move(steps, wrap) {
                continue;
            }
            let path = &self.rutas[self.a_distancia(steps)];
            if !list.contains(path) {
                list.push(path.clone());
            }
        }
        list
    }

    fn a_distancia(&self, pasos: isize) -> usize {
        (self.actual as isize + pasos).rem_euclid(self.rutas.len() as isize) as usize
    }
}

/// 排序时使用的条目信息，避免每次比较都访问文件系统或 EXIF。
struct Entry {
    path: ImageSource,
    /// 以 0 结尾的 UTF-16 文件名，供 StrCmpLogicalW 直接比较。
    name: Vec<u16>,
    /// 以 0 结尾的 UTF-16 文件类型显示名（SHGetFileInfoW 返回的本地化名称）。
    type_name: Vec<u16>,
    size: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    item_date: Option<SystemTime>,
    keywords: Option<Vec<u16>>,
    date_taken: Option<SystemTime>,
    dimensions: Option<Vec<u16>>,
    rating: Option<u32>,
}

#[derive(Clone, Copy, Default)]
struct SortNeeds {
    shell: ShellNeeds,
    type_name: bool,
}

impl SortNeeds {
    fn for_spec(sort_spec: &SortSpec) -> Self {
        let criteria = if sort_spec.criteria.is_empty() {
            &[DEFAULT_CRITERION][..]
        } else {
            sort_spec.criteria.as_slice()
        };
        let mut needs = Self::default();
        for criterion in criteria {
            match criterion.column {
                SortColumn::ItemDate => needs.shell.item_date = true,
                SortColumn::Keywords => needs.shell.keywords = true,
                SortColumn::DateTaken => needs.shell.date_taken = true,
                SortColumn::Dimensions => needs.shell.dimensions = true,
                SortColumn::Rating => needs.shell.rating = true,
                SortColumn::Type => needs.type_name = true,
                _ => {}
            }
        }
        needs
    }
}

#[derive(Clone, Default)]
struct CachedMeta {
    size: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    /// None 表示尚未计算；Some 表示已经算过最终值。
    item_date: Option<Option<SystemTime>>,
    /// Shell 属性缓存；切换排序时复用，避免重复打开属性存储。
    shell: ShellSortValues,
}

impl CachedMeta {
    fn from_metadata(metadata: Option<std::fs::Metadata>) -> Self {
        let Some(metadata) = metadata else {
            return Self {
                size: 0,
                modified: None,
                created: None,
                item_date: None,
                shell: ShellSortValues::default(),
            };
        };
        Self {
            size: metadata.len(),
            modified: metadata.modified().ok(),
            created: metadata.created().ok(),
            item_date: None,
            shell: ShellSortValues::default(),
        }
    }

    fn from_path(path: &Path) -> Self {
        Self::from_metadata(std::fs::metadata(path).ok())
    }

    fn ensure_shell(
        &mut self,
        path: &Path,
        needs: SortNeeds,
        reader: Option<&ShellPropertyReader>,
    ) {
        if needs.shell.any() {
            if let Some(reader) = reader {
                reader.fill(path, &mut self.shell, needs.shell);
            } else {
                self.shell.mark_missing();
            }
        }
        if needs.shell.item_date && self.item_date.is_none() {
            // 直接查询 Shell 的 System.ItemDate，确保与资源管理器（含 EXIF/XMP/IPTC 回退规则）一致。
            let taken = self.shell.item_date.flatten();
            let fallback = earliest(self.created, self.modified);
            self.item_date = Some(taken.or(fallback));
        }
    }

    fn item_date(&self) -> Option<SystemTime> {
        self.item_date.flatten()
    }
}

impl Entry {
    fn prepare_cached(
        path: &Path,
        cached: &mut CachedMeta,
        needs: SortNeeds,
        reader: Option<&ShellPropertyReader>,
    ) {
        cached.ensure_shell(path, needs, reader);
    }

    fn from_cached(
        path: ImageSource,
        cached: &CachedMeta,
        needs: SortNeeds,
        type_cache: &mut TypeNameCache,
    ) -> Self {
        let type_name = if needs.type_name { type_cache.get(&path.file_name()) } else { vec![0] };
        Self {
            name: wide_file_name(&path),
            path,
            type_name,
            size: cached.size,
            modified: cached.modified,
            created: cached.created,
            item_date: cached.item_date(),
            keywords: cached.shell.keywords.clone().flatten(),
            date_taken: cached.shell.date_taken.flatten(),
            dimensions: cached.shell.dimensions.clone().flatten(),
            rating: cached.shell.rating.flatten(),
        }
    }
}

fn wide_file_name(source: &ImageSource) -> Vec<u16> {
    let nombre = source.file_name();
    // 排序默认按包内完整相对路径自然比较（单目录内等价于按文件名）。
    let texto = match source {
        ImageSource::File(_) => nombre,
        ImageSource::Zip { entry, .. } => entry.clone(),
    };
    texto.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 包内目录：条目所在父目录，根目录为空字符串。
fn directorio_entrada(entrada: &str) -> &str {
    match entrada.rfind('/') {
        Some(i) => &entrada[..i],
        None => "",
    }
}

fn earliest(a: Option<SystemTime>, b: Option<SystemTime>) -> Option<SystemTime> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

/// 按扩展名缓存 Windows 资源管理器的类型显示名，避免每个文件都调用一次 Shell API。
#[derive(Default)]
struct TypeNameCache {
    names: HashMap<String, Vec<u16>>,
}

impl TypeNameCache {
    fn get(&mut self, nombre: &str) -> Vec<u16> {
        let extension = Path::new(nombre)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(name) = self.names.get(&extension) {
            return name.clone();
        }
        let name = file_type_name(&extension);
        self.names.insert(extension, name.clone());
        name
    }
}

fn file_type_name(extension: &str) -> Vec<u16> {
    let dummy = wide_null(&format!("file.{extension}"));
    let mut info: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(dummy.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
        )
    };
    if ok == 0 {
        return vec![0];
    }
    let end = info.szTypeName.iter().position(|&c| c == 0).unwrap_or(info.szTypeName.len());
    let mut name = info.szTypeName[..end].to_vec();
    name.push(0);
    name
}

fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

const DEFAULT_CRITERION: SortCriterion =
    SortCriterion { column: SortColumn::Name, descending: false };

fn compare_wide(a: &[u16], b: &[u16]) -> Ordering {
    let result = unsafe { StrCmpLogicalW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr())) };
    result.cmp(&0)
}

fn compare_optional_wide(a: Option<&[u16]>, b: Option<&[u16]>) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(a), Some(b)) => compare_wide(a, b),
    }
}

fn compare_entries(a: &Entry, b: &Entry, criterion: &SortCriterion) -> Ordering {
    let ordering = match criterion.column {
        SortColumn::Name => compare_wide(&a.name, &b.name),
        SortColumn::Type => compare_wide(&a.type_name, &b.type_name),
        SortColumn::Size => a.size.cmp(&b.size),
        SortColumn::Modified => a.modified.cmp(&b.modified),
        SortColumn::Created => a.created.cmp(&b.created),
        SortColumn::ItemDate => a.item_date.cmp(&b.item_date),
        SortColumn::Keywords => compare_optional_wide(a.keywords.as_deref(), b.keywords.as_deref()),
        SortColumn::DateTaken => a.date_taken.cmp(&b.date_taken),
        SortColumn::Dimensions => {
            compare_optional_wide(a.dimensions.as_deref(), b.dimensions.as_deref())
        }
        SortColumn::Rating => a.rating.cmp(&b.rating),
    };
    if criterion.descending { ordering.reverse() } else { ordering }
}

fn sort_entries(entries: &mut [Entry], sort_spec: &SortSpec) {
    let default_criteria = [DEFAULT_CRITERION];
    let criteria = if sort_spec.criteria.is_empty() {
        &default_criteria[..]
    } else {
        sort_spec.criteria.as_slice()
    };
    entries.sort_by(|a, b| {
        for criterion in criteria {
            let ordering = compare_entries(a, b, criterion);
            if ordering != Ordering::Equal {
                return ordering;
            }
        }
        a.path.cmp(&b.path)
    });
    if sort_spec.reverse {
        entries.reverse();
    }
}

fn es_imagen(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONES.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn ordena_como_el_explorador_y_da_la_vuelta() {
        let dir = std::env::temp_dir().join(format!("zas-galeria-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["foto10.jpg", "Foto2.JPG", "foto1.png", "foto002.gif", "notas.txt", "b.webp"] {
            std::fs::write(dir.join(n), b"").unwrap();
        }
        let mut g = Galeria::de_carpeta(&dir.join("foto10.jpg"));
        let nombres: Vec<_> =
            g.rutas.iter().map(|p| p.file_name()).collect();
        assert_eq!(nombres, ["b.webp", "foto1.png", "foto002.gif", "Foto2.JPG", "foto10.jpg"]);
        assert_eq!(g.posicion(), (5, 5));
        assert!(g.mover(1));
        assert_eq!(g.actual().cache_key(), dir.join("b.webp"));
        assert!(g.mover(-1));
        assert_eq!(g.posicion(), (5, 5));
        assert_eq!(g.cercanas(1).len(), 4);
        assert_eq!(g.preload_order(1, false).iter().map(|f| f.cache_key()).collect::<Vec<_>>(), vec![dir.join("Foto2.JPG")]);
        assert_eq!(g.preload_order(1, true).len(), 3);
        assert!(g.ir_al_extremo(false) && !g.ir_al_extremo(false));
        assert_eq!(
            g.preload_order(1, true).iter().map(|f| f.cache_key()).collect::<Vec<_>>(),
            vec![dir.join("foto1.png"), dir.join("foto002.gif"), dir.join("foto10.jpg")]
        );
        assert_eq!(
            g.preload_order(-1, true).iter().map(|f| f.cache_key()).collect::<Vec<_>>(),
            vec![dir.join("foto10.jpg"), dir.join("Foto2.JPG"), dir.join("foto1.png")]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn una_foto_sola_no_se_mueve_ni_se_repite() {
        let mut g = Galeria::de_carpeta(Path::new("/no/existe/rara.dat"));
        assert_eq!(g.posicion(), (1, 1));
        assert!(!g.mover(1));
        assert_eq!(g.cercanas(-1).len(), 1);
    }

    #[test]
    fn respeta_el_limite_cuando_no_hay_bucle() {
        let dir = std::env::temp_dir().join(format!("zas-galeria-limite-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["a.png", "b.png"] {
            std::fs::write(dir.join(n), b"").unwrap();
        }
        let mut g = Galeria::de_carpeta(&dir.join("a.png"));
        assert!(g.can_move(1, false));
        assert!(!g.can_move(-1, false));
        assert!(g.can_move(-1, true));
        assert!(!g.move_by(-1, false));
        assert!(g.move_by(1, false));
        assert_eq!(g.actual().cache_key(), dir.join("b.png"));
        assert!(!g.move_by(1, false));
        assert!(g.move_by(1, true));
        assert_eq!(g.actual().cache_key(), dir.join("a.png"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sorts_by_size_and_applies_reverse() {
        let dir = std::env::temp_dir().join(format!("zas-galeria-tamano-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.png"), vec![0u8; 10]).unwrap();
        std::fs::write(dir.join("b.png"), vec![0u8; 30]).unwrap();
        std::fs::write(dir.join("c.png"), vec![0u8; 20]).unwrap();

        let nombres = |g: &Galeria| -> Vec<String> {
            g.rutas
                .iter()
                .map(|p| p.file_name())
                .collect()
        };

        let mut g = Galeria::from_folder_with_sort(
            &dir.join("a.png"),
            &SortSpec::for_mode(SortMode::Size, false),
        );
        assert_eq!(nombres(&g), ["b.png", "c.png", "a.png"]);
        assert_eq!(g.actual().cache_key(), dir.join("a.png"));

        g.reorder(&SortSpec::for_mode(SortMode::Size, true));
        assert_eq!(nombres(&g), ["a.png", "c.png", "b.png"]);
        assert_eq!(g.actual().cache_key(), dir.join("a.png"));

        // Explorer 模式没有可用列时回退默认名称升序，倒序仍然只反转最终结果。
        let g = Galeria::from_folder_with_sort(
            &dir.join("c.png"),
            &SortSpec::for_mode(SortMode::Explorer, false),
        );
        assert_eq!(nombres(&g), ["a.png", "b.png", "c.png"]);

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sorts_by_item_date_with_earlier_file_time_fallback() {
        use std::fs::OpenOptions;
        use std::time::Duration;

        let dir = std::env::temp_dir().join(format!("zas-galeria-fecha-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.png");
        let b = dir.join("b.png");
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        let now = SystemTime::now();
        OpenOptions::new()
            .write(true)
            .open(&a)
            .unwrap()
            .set_modified(now - Duration::from_secs(300))
            .unwrap();
        OpenOptions::new().write(true).open(&b).unwrap().set_modified(now).unwrap();

        let spec = SortSpec {
            criteria: vec![SortCriterion { column: SortColumn::ItemDate, descending: true }],
            reverse: false,
        };
        let mut g = Galeria::from_folder_with_sort(&a, &spec);
        let nombres = |g: &Galeria| -> Vec<String> {
            g.rutas
                .iter()
                .map(|p| p.file_name())
                .collect()
        };
        assert_eq!(nombres(&g), ["b.png", "a.png"]);
        g.reorder(&SortSpec { reverse: true, ..spec });
        assert_eq!(nombres(&g), ["a.png", "b.png"]);

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sorts_by_type_name_and_created_time() {
        let dir = std::env::temp_dir().join(format!("zas-galeria-tipo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["a.jpg", "b.png", "c.webp"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let type_spec = SortSpec {
            criteria: vec![SortCriterion { column: SortColumn::Type, descending: false }],
            reverse: false,
        };
        let g = Galeria::from_folder_with_sort(&dir.join("a.jpg"), &type_spec);
        assert_eq!(g.rutas.len(), 3);
        let png_name = file_type_name("png");
        assert!(png_name.len() > 1 && png_name[0] != 0);

        let created_spec = SortSpec {
            criteria: vec![SortCriterion { column: SortColumn::Created, descending: true }],
            reverse: false,
        };
        let g = Galeria::from_folder_with_sort(&dir.join("b.png"), &created_spec);
        assert_eq!(g.rutas.len(), 3);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sorts_by_keywords_date_taken_dimensions_and_rating() {
        use std::time::{Duration, UNIX_EPOCH};

        let entry = |name: &str,
                     keywords: Option<&str>,
                     date_taken: Option<SystemTime>,
                     dimensions: Option<&str>,
                     rating: Option<u32>| Entry {
            path: ImageSource::from(PathBuf::from(name)),
            name: wide_null(name),
            type_name: vec![0],
            size: 0,
            modified: None,
            created: None,
            item_date: None,
            keywords: keywords.map(wide_null),
            date_taken,
            dimensions: dimensions.map(wide_null),
            rating,
        };
        let names = |entries: &[Entry]| -> Vec<String> {
            entries
                .iter()
                .map(|e| e.path.file_name())
                .collect()
        };
        let sort_by = |column: SortColumn, descending: bool| -> Vec<Entry> {
            let mut entries = vec![
                entry(
                    "c.png",
                    Some("beta"),
                    Some(UNIX_EPOCH + Duration::from_secs(30)),
                    Some("3840 x 1870"),
                    Some(99),
                ),
                entry(
                    "a.png",
                    None,
                    None,
                    Some("400 x 400"),
                    None,
                ),
                entry(
                    "b.png",
                    Some("alpha"),
                    Some(UNIX_EPOCH + Duration::from_secs(10)),
                    Some("1202 x 676"),
                    Some(25),
                ),
            ];
            let spec = SortSpec {
                criteria: vec![SortCriterion { column, descending }],
                reverse: false,
            };
            sort_entries(&mut entries, &spec);
            entries
        };

        assert_eq!(names(&sort_by(SortColumn::Keywords, false)), ["a.png", "b.png", "c.png"]);
        assert_eq!(names(&sort_by(SortColumn::DateTaken, true)), ["c.png", "b.png", "a.png"]);
        assert_eq!(names(&sort_by(SortColumn::Dimensions, false)), ["a.png", "b.png", "c.png"]);
        assert_eq!(names(&sort_by(SortColumn::Rating, true)), ["c.png", "b.png", "a.png"]);
    }

    #[test]
    fn el_instalador_registra_las_mismas_extensiones() {
        let guion = include_str!("../../../installer/installer.nsi");
        let mut registradas: Vec<&str> = guion
            .lines()
            .filter_map(|l| l.trim().strip_prefix("!insertmacro ${ACCION} \""))
            .filter_map(|l| l.split('"').next())
            .collect();
        let mut leidas = EXTENSIONES.to_vec();
        registradas.sort();
        leidas.sort();
        assert_eq!(registradas, leidas);
    }
}




