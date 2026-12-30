use std::cmp::Ordering;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::UI::Shell::StrCmpLogicalW;
use windows::core::PCWSTR;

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
    Size,
    Modified,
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
pub struct Galeria {
    rutas: Vec<PathBuf>,
    actual: usize,
}

impl Galeria {
    /// Solo la foto abierta, hasta que se termine de leer la carpeta.
    pub fn de_una(ruta: PathBuf) -> Self {
        Self { rutas: vec![ruta], actual: 0 }
    }

    /// Lee la carpeta de `ruta` con el orden predeterminado. Si no se puede, queda la foto sola.
    pub fn de_carpeta(ruta: &Path) -> Self {
        Self::from_folder_with_sort(ruta, &SortSpec::default())
    }

    /// 按指定排序条件读取文件夹，并保持当前打开的图片为选中项。
    pub fn from_folder_with_sort(ruta: &Path, sort_spec: &SortSpec) -> Self {
        let load_metadata = needs_metadata(sort_spec);
        let mut entries: Vec<Entry> = Vec::new();
        if let Some(read_dir) = ruta.parent().and_then(|c| std::fs::read_dir(c).ok()) {
            for dir_entry in read_dir.flatten() {
                let path = dir_entry.path();
                if !es_imagen(&path) {
                    continue;
                }
                // Windows 下 DirEntry::metadata 直接复用 FindNextFileW 返回的 WIN32_FIND_DATAW，
                // 不会再次打开文件，省掉每张图一次 CreateFileW / GetFileInformationByHandle。
                entries.push(Entry::from_dir_entry(&dir_entry, path, load_metadata));
            }
        }
        // El archivo abierto entra siempre, aunque tenga una extensión rara.
        if !entries.iter().any(|e| e.path == ruta) {
            entries.push(Entry::from_path(ruta.to_path_buf(), load_metadata));
        }
        sort_entries(&mut entries, sort_spec);
        let rutas: Vec<PathBuf> = entries.into_iter().map(|e| e.path).collect();
        let actual = rutas.iter().position(|p| p == ruta).unwrap_or(0);
        Self { rutas, actual }
    }

    /// 仅对当前图库重新排序，不重新枚举目录，并保留当前图片。
    pub fn reorder(&mut self, sort_spec: &SortSpec) {
        let load_metadata = needs_metadata(sort_spec);
        let actual_path = self.actual().to_path_buf();
        let rutas = std::mem::take(&mut self.rutas);
        let mut entries: Vec<Entry> =
            rutas.into_iter().map(|path| Entry::from_path(path, load_metadata)).collect();
        sort_entries(&mut entries, sort_spec);
        self.rutas = entries.into_iter().map(|e| e.path).collect();
        self.actual = self.rutas.iter().position(|p| p == &actual_path).unwrap_or(0);
    }

    pub fn actual(&self) -> &Path {
        &self.rutas[self.actual]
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
    pub fn cercanas(&self, hacia: isize) -> Vec<PathBuf> {
        let mut lista: Vec<PathBuf> = Vec::new();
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
    pub fn preload_order(&self, direction: isize, wrap: bool) -> Vec<PathBuf> {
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

/// 排序时预先缓存的条目信息，避免每次比较都访问文件系统。
struct Entry {
    path: PathBuf,
    /// 以 0 结尾的 UTF-16 文件名，供 StrCmpLogicalW 直接比较。
    name: Vec<u16>,
    size: u64,
    modified: Option<SystemTime>,
}

impl Entry {
    fn from_dir_entry(dir_entry: &std::fs::DirEntry, path: PathBuf, load_metadata: bool) -> Self {
        let (size, modified) = if load_metadata {
            dir_entry.metadata().map_or((0, None), |m| (m.len(), m.modified().ok()))
        } else {
            (0, None)
        };
        Self { name: wide_file_name(&path), path, size, modified }
    }

    /// 用于无法从目录枚举中拿到条目的兜底路径（例如扩展名特殊、目录读取失败）。
    fn from_path(path: PathBuf, load_metadata: bool) -> Self {
        let (size, modified) = if load_metadata {
            std::fs::metadata(&path).map_or((0, None), |m| (m.len(), m.modified().ok()))
        } else {
            (0, None)
        };
        Self { name: wide_file_name(&path), path, size, modified }
    }
}

fn wide_file_name(path: &Path) -> Vec<u16> {
    path.file_name()
        .unwrap_or_default()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// 只有按大小或修改时间排序时才需要逐个读取文件元数据。
fn needs_metadata(sort_spec: &SortSpec) -> bool {
    sort_spec
        .criteria
        .iter()
        .any(|criterion| matches!(criterion.column, SortColumn::Size | SortColumn::Modified))
}

const DEFAULT_CRITERION: SortCriterion =
    SortCriterion { column: SortColumn::Name, descending: false };

fn compare_entries(a: &Entry, b: &Entry, criterion: &SortCriterion) -> Ordering {
    let ordering = match criterion.column {
        SortColumn::Name => {
            // StrCmpLogicalW 是资源管理器使用的自然排序比较器（如 img2 排在 img10 前）。
            let result = unsafe {
                StrCmpLogicalW(PCWSTR(a.name.as_ptr()), PCWSTR(b.name.as_ptr()))
            };
            result.cmp(&0)
        }
        SortColumn::Size => a.size.cmp(&b.size),
        SortColumn::Modified => a.modified.cmp(&b.modified),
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
            g.rutas.iter().map(|p| p.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(nombres, ["b.webp", "foto1.png", "foto002.gif", "Foto2.JPG", "foto10.jpg"]);
        assert_eq!(g.posicion(), (5, 5));
        assert!(g.mover(1));
        assert_eq!(g.actual(), dir.join("b.webp"));
        assert!(g.mover(-1));
        assert_eq!(g.posicion(), (5, 5));
        assert_eq!(g.cercanas(1).len(), 4);
        assert_eq!(g.preload_order(1, false), vec![dir.join("Foto2.JPG")]);
        assert_eq!(g.preload_order(1, true).len(), 3);
        assert!(g.ir_al_extremo(false) && !g.ir_al_extremo(false));
        assert_eq!(
            g.preload_order(1, true),
            vec![dir.join("foto1.png"), dir.join("foto002.gif"), dir.join("foto10.jpg")]
        );
        assert_eq!(
            g.preload_order(-1, true),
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
        assert_eq!(g.actual(), dir.join("b.png"));
        assert!(!g.move_by(1, false));
        assert!(g.move_by(1, true));
        assert_eq!(g.actual(), dir.join("a.png"));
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
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };

        let mut g = Galeria::from_folder_with_sort(
            &dir.join("a.png"),
            &SortSpec::for_mode(SortMode::Size, false),
        );
        assert_eq!(nombres(&g), ["b.png", "c.png", "a.png"]);
        assert_eq!(g.actual(), dir.join("a.png"));

        g.reorder(&SortSpec::for_mode(SortMode::Size, true));
        assert_eq!(nombres(&g), ["a.png", "c.png", "b.png"]);
        assert_eq!(g.actual(), dir.join("a.png"));

        // Explorer 模式没有可用列时回退默认名称升序，倒序仍然只反转最终结果。
        let g = Galeria::from_folder_with_sort(
            &dir.join("c.png"),
            &SortSpec::for_mode(SortMode::Explorer, false),
        );
        assert_eq!(nombres(&g), ["a.png", "b.png", "c.png"]);

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn el_instalador_registra_las_mismas_extensiones() {
        let guion = include_str!("../../../instalador/zas.nsi");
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
