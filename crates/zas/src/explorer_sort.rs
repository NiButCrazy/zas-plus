//! 读取 Windows 资源管理器的当前排序状态，并为“跟随资源管理器”生成排序条件。
//!
//! 优先读取已打开的资源管理器窗口（IFolderView2::GetSortColumns）；读不到时回退到
//! 持久化的 Shell 视图状态属性包（SHGetViewStatePropertyBag）。全部是只读查询。

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::IPropertyBag;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, IErrorLog, IServiceProvider, IStream,
};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR, VT_I4, VT_UNKNOWN, VariantClear};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IFolderView2, ILFree, IShellBrowser, IShellItem, IShellWindows, SHGetViewStatePropertyBag,
    SHParseDisplayName, SID_STopLevelBrowser, SIGDN_FILESYSPATH, SORTCOLUMN, ShellWindows,
    SHGVSPB_PERFOLDER, SHGVSPB_PERUSER,
};
use windows::core::{GUID, IUnknown, Interface, PCWSTR};
use zas_nucleo::{SortColumn, SortCriterion, SortMode, SortSpec};

const VIEW_STATE_FLAGS: u32 = SHGVSPB_PERUSER | SHGVSPB_PERFOLDER;
const MAX_SORT_COLUMNS: i32 = 16;
const MAX_STREAM_BYTES: usize = 4096;

const FMTID_SHELL: GUID = GUID::from_u128(0xB725F130_47EF_101A_A5F1_02608C9EEBAC);
const FMTID_ITEM_DATE: GUID = GUID::from_u128(0xF7DB74B4_4287_4103_AFBA_F1B13DCD75CF);
const FMTID_LEGACY_SUMMARY: GUID = GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9);
const FMTID_PHOTO: GUID = GUID::from_u128(0x14B81DA1_0135_4D31_96D9_6CBFC9671A99);
const FMTID_IMAGE: GUID = GUID::from_u128(0x6444048F_4C8B_11D1_8B70_080036B11A03);
const FMTID_RATING: GUID = GUID::from_u128(0x64440492_4C8B_11D1_8B70_080036B11A03);

const BAG_GENERIC: &str = "Shell\\{5C4F28B5-F869-4E84-8E60-F11DB97C5CC7}";
const BAG_DOCUMENTS: &str = "Shell\\{7D49D726-3C21-4F05-99AA-FDC2C9474656}";
const BAG_PICTURES: &str = "Shell\\{B3690E58-E961-423B-B687-386EBFD83239}";
const BAG_MUSIC: &str = "Shell\\{94D6DDCC-4A68-4175-A374-BD584A510B78}";
const BAG_VIDEOS: &str = "Shell\\{5FA96407-7E77-483C-AC93-691D05850DE8}";
const BAG_DOWNLOADS: &str = "Shell\\{885A186E-A440-4ADA-812B-DB871B942259}";

/// 根据排序模式和倒序开关生成当前图库的排序描述。
pub fn build_sort_spec(folder: &Path, mode: SortMode, reverse: bool) -> SortSpec {
    if mode != SortMode::Explorer {
        return SortSpec::for_mode(mode, reverse);
    }
    let criteria = resolve_explorer_criteria(folder).unwrap_or_default();
    SortSpec { criteria, reverse }
}

fn resolve_explorer_criteria(folder: &Path) -> Option<Vec<SortCriterion>> {
    let _com = ComGuard::init();
    let folder = std::path::absolute(folder).unwrap_or_else(|_| PathBuf::from(folder));
    let target = normalize_path(&folder);
    if let Some(criteria) = unsafe { read_open_explorer_criteria(&target) } {
        return Some(criteria);
    }
    unsafe { read_saved_view_state(&folder) }
}

/// 确保调用期间 COM 已初始化；如果是本函数初始化的，离开作用域时负责反初始化。
struct ComGuard(bool);

impl ComGuard {
    fn init() -> Self {
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        Self(initialized)
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn normalize_path(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = resolved.to_string_lossy().into_owned();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    text.trim_end_matches(['\\', '/']).to_lowercase()
}

fn column_from_parts(fmtid: GUID, pid: u32) -> Option<SortColumn> {
    if fmtid == FMTID_SHELL {
        return match pid {
            4 => Some(SortColumn::Type),
            10 => Some(SortColumn::Name),
            12 => Some(SortColumn::Size),
            14 => Some(SortColumn::Modified),
            15 => Some(SortColumn::Created),
            _ => None,
        };
    }
    if fmtid == FMTID_ITEM_DATE && pid == 100 {
        return Some(SortColumn::ItemDate);
    }
    if fmtid == FMTID_LEGACY_SUMMARY {
        return match pid {
            5 => Some(SortColumn::Keywords),
            14 => Some(SortColumn::Modified),
            _ => None,
        };
    }
    if fmtid == FMTID_PHOTO && pid == 36867 {
        return Some(SortColumn::DateTaken);
    }
    if fmtid == FMTID_IMAGE && pid == 13 {
        return Some(SortColumn::Dimensions);
    }
    if fmtid == FMTID_RATING && pid == 9 {
        return Some(SortColumn::Rating);
    }
    None
}

fn column_from_key(key: &PROPERTYKEY) -> Option<SortColumn> {
    column_from_parts(key.fmtid, key.pid)
}

/// 优先从已经打开的资源管理器窗口读取实时排序列与方向。
unsafe fn read_open_explorer_criteria(target: &str) -> Option<Vec<SortCriterion>> {
    let shell_windows: IShellWindows =
        unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER) }.ok()?;
    let count = unsafe { shell_windows.Count() }.ok()?;
    for index in 0..count {
        let mut argument = VARIANT::default();
        {
            let inner = unsafe { &mut *argument.Anonymous.Anonymous };
            inner.vt = VT_I4;
            inner.Anonymous.lVal = index;
        }
        let Ok(item) = (unsafe { shell_windows.Item(&argument) }) else { continue };
        let Some(folder_view) = (unsafe { folder_view_from_dispatch(&item) }) else { continue };
        let Ok(shell_item) = (unsafe { folder_view.GetFolder::<IShellItem>() }) else { continue };
        let Ok(raw_path) = (unsafe { shell_item.GetDisplayName(SIGDN_FILESYSPATH) }) else {
            continue;
        };
        let path = unsafe { raw_path.to_string() }.ok();
        unsafe { CoTaskMemFree(Some(raw_path.0.cast())) };
        let Some(path) = path else { continue };
        if normalize_path(Path::new(&path)) != target {
            continue;
        }
        if let Some(criteria) = unsafe { read_sort_columns(&folder_view) } {
            return Some(criteria);
        }
    }
    None
}

unsafe fn folder_view_from_dispatch(
    item: &windows::Win32::System::Com::IDispatch,
) -> Option<IFolderView2> {
    let service: IServiceProvider = item.cast().ok()?;
    let browser = unsafe { service.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) }
        .ok()
        .or_else(|| item.cast::<IShellBrowser>().ok())?;
    let view = unsafe { browser.QueryActiveShellView() }.ok()?;
    view.cast::<IFolderView2>().ok()
}

unsafe fn read_sort_columns(view: &IFolderView2) -> Option<Vec<SortCriterion>> {
    let count = unsafe { view.GetSortColumnCount() }.ok()?;
    if count <= 0 {
        return None;
    }
    let count = count.min(MAX_SORT_COLUMNS) as usize;
    let mut columns = vec![SORTCOLUMN::default(); count];
    unsafe { view.GetSortColumns(&mut columns) }.ok()?;
    let mut criteria = Vec::new();
    for (index, column) in columns.into_iter().enumerate() {
        let Some(kind) = column_from_key(&column.propkey) else {
            // 主排序列不受支持时直接回退默认名称升序，避免误用次要列。
            if index == 0 {
                return None;
            }
            continue;
        };
        criteria.push(SortCriterion { column: kind, descending: column.direction.0 < 0 });
    }
    (!criteria.is_empty()).then_some(criteria)
}

/// 读取文件夹保存的视图状态（关闭资源管理器后仍保留的 Sort 属性）。
unsafe fn read_saved_view_state(folder: &Path) -> Option<Vec<SortCriterion>> {
    let wide_path: Vec<u16> =
        folder.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    unsafe { SHParseDisplayName(PCWSTR(wide_path.as_ptr()), None, &mut pidl, 0, None) }.ok()?;
    if pidl.is_null() {
        return None;
    }
    let guard = PidlGuard(pidl);
    let bag_name = template_bag_name(unsafe { read_folder_type(guard.0) });
    let bag_name_wide = wide_null(bag_name);
    let bag: IPropertyBag = unsafe {
        SHGetViewStatePropertyBag(
            Some(guard.0),
            PCWSTR(bag_name_wide.as_ptr()),
            VIEW_STATE_FLAGS,
        )
    }
    .ok()?;
    let data = unsafe { read_stream_property(&bag, "Sort") }?;
    parse_sort_stream(&data)
}

struct PidlGuard(*const ITEMIDLIST);

impl Drop for PidlGuard {
    fn drop(&mut self) {
        unsafe { ILFree(Some(self.0)) };
    }
}

unsafe fn read_folder_type(pidl: *const ITEMIDLIST) -> Option<String> {
    let bag_name = wide_null("Shell");
    let bag: IPropertyBag = unsafe {
        SHGetViewStatePropertyBag(Some(pidl), PCWSTR(bag_name.as_ptr()), VIEW_STATE_FLAGS)
    }
    .ok()?;
    unsafe { read_bag_string(&bag, "FolderType") }
}

fn template_bag_name(folder_type: Option<String>) -> &'static str {
    let Some(folder_type) = folder_type else { return BAG_GENERIC };
    match folder_type.trim().to_ascii_lowercase().as_str() {
        "documents" => BAG_DOCUMENTS,
        "pictures" => BAG_PICTURES,
        "music" => BAG_MUSIC,
        "videos" => BAG_VIDEOS,
        "downloads" => BAG_DOWNLOADS,
        _ => BAG_GENERIC,
    }
}

unsafe fn read_bag_string(bag: &IPropertyBag, key: &str) -> Option<String> {
    let key_wide = wide_null(key);
    let mut value = VARIANT::default();
    unsafe { bag.Read(PCWSTR(key_wide.as_ptr()), &mut value, None::<&IErrorLog>) }.ok()?;
    let text = unsafe { variant_string(&value) };
    let _ = unsafe { VariantClear(&mut value) };
    text
}

unsafe fn read_stream_property(bag: &IPropertyBag, key: &str) -> Option<Vec<u8>> {
    let key_wide = wide_null(key);
    let mut value = VARIANT::default();
    unsafe { bag.Read(PCWSTR(key_wide.as_ptr()), &mut value, None::<&IErrorLog>) }.ok()?;
    let stream: Option<IStream> = unsafe { variant_unknown(&value) }
        .and_then(|unknown| unknown.cast::<IStream>().ok());
    let data = stream.and_then(|stream| unsafe { read_stream_bytes(&stream) });
    let _ = unsafe { VariantClear(&mut value) };
    data
}

unsafe fn variant_string(value: &VARIANT) -> Option<String> {
    let inner = unsafe { &*value.Anonymous.Anonymous };
    if inner.vt != VT_BSTR {
        return None;
    }
    let text: &windows::core::BSTR = unsafe { &inner.Anonymous.bstrVal };
    Some(String::from_utf16_lossy(text))
}

unsafe fn variant_unknown(value: &VARIANT) -> Option<IUnknown> {
    let inner = unsafe { &*value.Anonymous.Anonymous };
    if inner.vt != VT_UNKNOWN {
        return None;
    }
    let unknown: &Option<IUnknown> = unsafe { &inner.Anonymous.punkVal };
    unknown.clone()
}

unsafe fn read_stream_bytes(stream: &IStream) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let mut buffer = [0u8; 256];
    loop {
        let mut read = 0u32;
        let result = unsafe {
            stream.Read(buffer.as_mut_ptr().cast::<c_void>(), buffer.len() as u32, Some(&mut read))
        };
        if result.is_err() || read == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..read as usize]);
        if data.len() >= MAX_STREAM_BYTES {
            break;
        }
    }
    (!data.is_empty()).then_some(data)
}

/// Sort 流格式：4 字节列数，后面每列依次为 16 字节 fmtid、4 字节 pid、4 字节有符号方向。
fn parse_sort_stream(data: &[u8]) -> Option<Vec<SortCriterion>> {
    if data.len() < 4 {
        return None;
    }
    let count = u32::from_le_bytes(data[0..4].try_into().ok()?) as usize;
    let mut offset = 4usize;
    let mut criteria = Vec::new();
    for index in 0..count.min(MAX_SORT_COLUMNS as usize) {
        if offset + 24 > data.len() {
            break;
        }
        let fmtid = guid_from_le_bytes(&data[offset..offset + 16])?;
        let pid = u32::from_le_bytes(data[offset + 16..offset + 20].try_into().ok()?);
        let direction = i32::from_le_bytes(data[offset + 20..offset + 24].try_into().ok()?);
        offset += 24;
        let Some(column) = column_from_parts(fmtid, pid) else {
            if index == 0 {
                return None;
            }
            continue;
        };
        criteria.push(SortCriterion { column, descending: direction < 0 });
    }
    (!criteria.is_empty()).then_some(criteria)
}

fn guid_from_le_bytes(bytes: &[u8]) -> Option<GUID> {
    let data1 = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
    let data2 = u16::from_le_bytes(bytes[4..6].try_into().ok()?);
    let data3 = u16::from_le_bytes(bytes[6..8].try_into().ok()?);
    let data4: [u8; 8] = bytes[8..16].try_into().ok()?;
    Some(GUID::from_values(data1, data2, data3, data4))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn stream_for(columns: &[(GUID, u32, i32)]) -> Vec<u8> {
        let mut data = (columns.len() as u32).to_le_bytes().to_vec();
        for (fmtid, pid, direction) in columns {
            data.extend_from_slice(&fmtid.data1.to_le_bytes());
            data.extend_from_slice(&fmtid.data2.to_le_bytes());
            data.extend_from_slice(&fmtid.data3.to_le_bytes());
            data.extend_from_slice(&fmtid.data4);
            data.extend_from_slice(&pid.to_le_bytes());
            data.extend_from_slice(&direction.to_le_bytes());
        }
        data
    }

    #[test]
    fn parse_sort_stream_reads_known_columns_and_directions() {
        let data = stream_for(&[
            (FMTID_SHELL, 14, -1),
            (FMTID_SHELL, 10, 1),
        ]);
        let criteria = parse_sort_stream(&data).unwrap();
        assert_eq!(
            criteria,
            vec![
                SortCriterion { column: SortColumn::Modified, descending: true },
                SortCriterion { column: SortColumn::Name, descending: false },
            ]
        );

        let data = stream_for(&[
            (FMTID_ITEM_DATE, 100, -1),
            (FMTID_SHELL, 4, 1),
            (FMTID_SHELL, 15, -1),
        ]);
        let criteria = parse_sort_stream(&data).unwrap();
        assert_eq!(
            criteria,
            vec![
                SortCriterion { column: SortColumn::ItemDate, descending: true },
                SortCriterion { column: SortColumn::Type, descending: false },
                SortCriterion { column: SortColumn::Created, descending: true },
            ]
        );

        let data = stream_for(&[
            (FMTID_LEGACY_SUMMARY, 5, 1),
            (FMTID_PHOTO, 36867, -1),
            (FMTID_IMAGE, 13, 1),
            (FMTID_RATING, 9, -1),
        ]);
        let criteria = parse_sort_stream(&data).unwrap();
        assert_eq!(
            criteria,
            vec![
                SortCriterion { column: SortColumn::Keywords, descending: false },
                SortCriterion { column: SortColumn::DateTaken, descending: true },
                SortCriterion { column: SortColumn::Dimensions, descending: false },
                SortCriterion { column: SortColumn::Rating, descending: true },
            ]
        );
    }

    #[test]
    fn parse_sort_stream_falls_back_when_primary_column_is_unknown() {
        let unknown = GUID::from_u128(0x11111111_2222_3333_4444_555555555555);
        let data = stream_for(&[(FMTID_SHELL, 12, -1), (unknown, 4, 1)]);
        let criteria = parse_sort_stream(&data).unwrap();
        assert_eq!(
            criteria,
            vec![SortCriterion { column: SortColumn::Size, descending: true }]
        );
        assert!(parse_sort_stream(&stream_for(&[(unknown, 4, 1)])).is_none());
        assert!(parse_sort_stream(&stream_for(&[(unknown, 4, 1), (FMTID_SHELL, 10, 1)])).is_none());
        assert!(parse_sort_stream(&data[..5]).is_none());
    }

    #[test]
    fn maps_folder_types_to_view_template_bags() {
        assert_eq!(template_bag_name(Some("Pictures".into())), BAG_PICTURES);
        assert_eq!(template_bag_name(Some("documents".into())), BAG_DOCUMENTS);
        assert_eq!(template_bag_name(Some("Unknown".into())), BAG_GENERIC);
        assert_eq!(template_bag_name(None), BAG_GENERIC);
    }
}
