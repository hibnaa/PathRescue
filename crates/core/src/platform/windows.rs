use super::*;
use crate::error::{Error, IoExt, Result};
use ::windows::core::{Interface, HSTRING, PCWSTR};
use ::windows::Win32::Foundation::*;
use ::windows::Win32::Storage::FileSystem::*;
use ::windows::Win32::System::Com::*;
use ::windows::Win32::System::Diagnostics::ToolHelp::*;
use ::windows::Win32::System::Ioctl::*;
use ::windows::Win32::System::Threading::*;
use ::windows::Win32::System::IO::DeviceIoControl;
use ::windows::Win32::UI::Shell::*;
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;

const SHARE_ALL: u32 = 7;
const BACKUP: u32 = 0x0200_0000;
const OPEN_REPARSE: u32 = 0x0020_0000;

fn handle(f: &impl AsRawHandle) -> HANDLE {
    HANDLE(f.as_raw_handle())
}

fn win(path: &Path, e: ::windows::core::Error) -> Error {
    let code = e.code().0 as u32;
    let raw = if code & 0xFFFF_0000 == 0x8007_0000 { (code & 0xFFFF) as i32 } else { code as i32 };
    Error::io(path, std::io::Error::from_raw_os_error(raw))
}

/// `\\?\` form, so that raw API calls work beyond MAX_PATH.
fn wide(path: &Path) -> HSTRING {
    let s: Vec<u16> = path.as_os_str().encode_wide().collect();
    let t = String::from_utf16_lossy(&s);
    if t.starts_with(r"\\?\") {
        HSTRING::from(t)
    } else if let Some(unc) = t.strip_prefix(r"\\") {
        HSTRING::from(format!(r"\\?\UNC\{unc}"))
    } else {
        HSTRING::from(format!(r"\\?\{t}"))
    }
}

/// Opens without following links and without asking for more than attribute access.
fn open_attrs(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode(SHARE_ALL)
        .custom_flags(BACKUP | OPEN_REPARSE)
        .open(path)
}

pub fn presence(path: &Path) -> Presence {
    match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => Presence::Dir,
        Ok(_) => Presence::File,
        Err(e) => match e.raw_os_error() {
            Some(2 | 3) => {
                let root = crate::paths::root(path);
                if std::fs::metadata(&root).is_ok() {
                    Presence::Missing
                } else {
                    Presence::Offline
                }
            }
            // Bad network path/name, device not ready, unavailable, unreachable.
            Some(21 | 51 | 53 | 55 | 64 | 67 | 1167 | 1231 | 1232) => Presence::Offline,
            _ => Presence::Denied,
        },
    }
}

fn is_link(attrs: u32, tag: u32) -> bool {
    // The "name surrogate" bit marks tags that stand for another named entity. Cloud placeholders
    // and deduplicated files are reparse points as well, but not links.
    attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && tag & 0x2000_0000 != 0
}

fn is_remote(attrs: u32) -> bool {
    attrs & (FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0) != 0
}

pub fn meta(path: &Path) -> Result<Meta> {
    let f = open_attrs(path).at(path)?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(handle(&f), &mut i) }.map_err(|e| win(path, e))?;
    let mut tag = FILE_ATTRIBUTE_TAG_INFO::default();
    if i.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        let _ = unsafe {
            GetFileInformationByHandleEx(
                handle(&f),
                FileAttributeTagInfo,
                &mut tag as *mut _ as *mut c_void,
                size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
            )
        };
    }
    let time = |t: FILETIME| ((t.dwHighDateTime as i64) << 32) | t.dwLowDateTime as i64;
    let is_dir = i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    Ok(Meta {
        is_dir,
        size: if is_dir { 0 } else { (i.nFileSizeHigh as u64) << 32 | i.nFileSizeLow as u64 },
        mtime: time(i.ftLastWriteTime),
        ctime: time(i.ftCreationTime),
        id: Some(FileId {
            volume: i.dwVolumeSerialNumber,
            id: (i.nFileIndexHigh as u64) << 32 | i.nFileIndexLow as u64,
        }),
        is_link: is_link(i.dwFileAttributes, tag.ReparseTag),
        is_remote: is_remote(i.dwFileAttributes),
    })
}

/// Enumerates a directory, returning names, sizes, times and file ids in a single query per
/// buffer instead of opening every file. Entry ids carry volume 0; the caller knows the volume.
pub fn list_dir(path: &Path, each: &mut dyn FnMut(Entry)) -> Result<()> {
    let f = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY.0)
        .share_mode(SHARE_ALL)
        .custom_flags(BACKUP | OPEN_REPARSE)
        .open(path)
        .at(path)?;
    let mut buf = vec![0u64; 8 * 1024];
    let bytes = (buf.len() * 8) as u32;
    loop {
        let r = unsafe {
            GetFileInformationByHandleEx(handle(&f), FileIdBothDirectoryInfo, buf.as_mut_ptr().cast(), bytes)
        };
        if let Err(e) = r {
            if e.code() == ERROR_NO_MORE_FILES.to_hresult() || e.code() == ERROR_FILE_NOT_FOUND.to_hresult() {
                return Ok(());
            }
            return Err(win(path, e));
        }
        let mut off = 0usize;
        loop {
            // SAFETY: the kernel fills the 8-byte aligned buffer with a chain of records whose
            // NextEntryOffset stays inside it; FileNameLength describes the trailing name.
            let (next, entry) = unsafe {
                let p = buf.as_ptr().cast::<u8>().add(off).cast::<FILE_ID_BOTH_DIR_INFO>();
                let i = &*p;
                let name = std::slice::from_raw_parts(
                    std::ptr::addr_of!((*p).FileName).cast::<u16>(),
                    i.FileNameLength as usize / 2,
                );
                let dot = name == [46] || name == [46, 46];
                // Names that are not valid UTF-16 cannot be stored losslessly and are skipped.
                let entry = if dot { None } else { String::from_utf16(name).ok() }.map(|name| {
                    let is_dir = i.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
                    Entry {
                        name,
                        meta: Meta {
                            is_dir,
                            size: if is_dir { 0 } else { i.EndOfFile as u64 },
                            mtime: i.LastWriteTime,
                            ctime: i.CreationTime,
                            id: Some(FileId { volume: 0, id: i.FileId as u64 }),
                            is_link: is_link(i.FileAttributes, i.EaSize),
                            is_remote: is_remote(i.FileAttributes),
                        },
                    }
                });
                (i.NextEntryOffset as usize, entry)
            };
            if let Some(e) = entry {
                each(e);
            }
            if next == 0 {
                break;
            }
            off += next;
        }
    }
}

/// Current path of a file, given its id. `on_volume` is any existing directory of that volume.
/// Respects permissions: returns `None` if the user may not open the file.
pub fn path_by_id(on_volume: &Path, id: u64) -> Option<PathBuf> {
    let hint = open_attrs(on_volume).ok()?;
    let desc = FILE_ID_DESCRIPTOR {
        dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32,
        Type: FileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: id as i64 },
    };
    let f = unsafe {
        let h = OpenFileById(
            handle(&hint),
            &desc,
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            FILE_FLAGS_AND_ATTRIBUTES(BACKUP | OPEN_REPARSE),
        )
        .ok()?;
        OwnedHandle::from_raw_handle(h.0)
    };
    let mut buf = vec![0u16; 32_768];
    let n = unsafe { GetFinalPathNameByHandleW(handle(&f), &mut buf, FILE_NAME_NORMALIZED) } as usize;
    if n == 0 || n > buf.len() {
        return None;
    }
    crate::paths::parse(&String::from_utf16(&buf[..n]).ok()?).map(|p| p.path)
}

pub fn volume(path: &Path) -> Option<Volume> {
    let root = crate::paths::root(path);
    let mut serial = 0u32;
    let mut fs = [0u16; 64];
    let name = HSTRING::from(root.as_os_str());
    unsafe { GetVolumeInformationW(&name, None, Some(&mut serial), None, None, Some(&mut fs)) }.ok()?;
    let file_system = String::from_utf16_lossy(&fs[..fs.iter().position(|c| *c == 0).unwrap_or(0)]);
    Some(Volume {
        persistent_ids: matches!(file_system.as_str(), "NTFS" | "ReFS"),
        fixed: unsafe { GetDriveTypeW(&name) } == 3,
        root,
        serial,
        file_system,
    })
}

pub fn volumes() -> Vec<Volume> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| PathBuf::from(format!("{}:\\", (b'A' + i) as char)))
        // Do not spin up removable or network drives just to list them.
        .filter(|p| unsafe { GetDriveTypeW(&HSTRING::from(p.as_os_str())) } == 3)
        .filter_map(|p| volume(&p))
        .collect()
}

fn open_volume_root(root: &Path) -> Result<File> {
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode(SHARE_ALL)
        .custom_flags(BACKUP)
        .open(root)
        .at(root)
}

fn query_journal(root: &Path, f: &File) -> Result<USN_JOURNAL_DATA_V0> {
    let mut d = USN_JOURNAL_DATA_V0::default();
    let mut n = 0u32;
    unsafe {
        DeviceIoControl(
            handle(f),
            FSCTL_QUERY_USN_JOURNAL,
            None,
            0,
            Some(&mut d as *mut _ as *mut c_void),
            size_of::<USN_JOURNAL_DATA_V0>() as u32,
            Some(&mut n),
            None,
        )
    }
    .map_err(|e| win(root, e))?;
    Ok(d)
}

/// Current end of the change journal, and the oldest entry still available.
pub fn journal_position(root: &Path) -> Result<(JournalPos, i64)> {
    let d = query_journal(root, &open_volume_root(root)?)?;
    Ok((JournalPos { journal: d.UsnJournalID, usn: d.NextUsn }, d.FirstUsn))
}

/// Reads the journal without administrator rights.
///
/// Windows deliberately blanks file names in this mode, so records only say which file ids
/// changed; the caller resolves current paths through [`path_by_id`] and old paths from the index.
/// Returns `Refused` when the journal was recreated or truncated past `from`.
pub fn read_journal(root: &Path, from: JournalPos, each: &mut dyn FnMut(JournalRecord)) -> Result<JournalPos> {
    let f = open_volume_root(root)?;
    let d = query_journal(root, &f)?;
    if d.UsnJournalID != from.journal || from.usn < d.FirstUsn {
        return Err(Error::Refused("change journal no longer covers the last position".into()));
    }
    let mut req = READ_USN_JOURNAL_DATA_V1 {
        StartUsn: from.usn,
        ReasonMask: USN_REASON_RENAME_NEW_NAME,
        ReturnOnlyOnClose: 0,
        Timeout: 0,
        BytesToWaitFor: 0,
        UsnJournalID: d.UsnJournalID,
        MinMajorVersion: 2,
        MaxMajorVersion: 2,
    };
    let mut buf = vec![0u64; 16 * 1024];
    loop {
        let mut n = 0u32;
        unsafe {
            DeviceIoControl(
                handle(&f),
                FSCTL_READ_UNPRIVILEGED_USN_JOURNAL,
                Some(&req as *const _ as *const c_void),
                size_of::<READ_USN_JOURNAL_DATA_V1>() as u32,
                Some(buf.as_mut_ptr().cast()),
                (buf.len() * 8) as u32,
                Some(&mut n),
                None,
            )
        }
        .map_err(|e| win(root, e))?;
        let next = buf[0] as i64;
        let mut off = 8usize;
        while off + size_of::<USN_RECORD_V2>() <= n as usize {
            // SAFETY: records are 8-byte aligned and bounded by the returned byte count.
            let r = unsafe { &*buf.as_ptr().cast::<u8>().add(off).cast::<USN_RECORD_V2>() };
            if r.RecordLength == 0 {
                break;
            }
            if r.MajorVersion == 2 {
                each(JournalRecord {
                    file: r.FileReferenceNumber,
                    parent: r.ParentFileReferenceNumber,
                    reason: r.Reason,
                });
            }
            off += r.RecordLength as usize;
        }
        if next <= req.StartUsn || n <= 8 && next >= d.NextUsn {
            return Ok(JournalPos { journal: from.journal, usn: next.max(req.StartUsn) });
        }
        req.StartUsn = next;
    }
}

/// Opens a file so that nobody else can write to it while the handle lives. Fails with
/// [`Error::InUse`] if another program already has it open for writing.
pub fn open_guarded(path: &Path) -> Result<File> {
    OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0).open(path).at(path)
}

/// Number of hard links; replacing a file that has several would silently separate them.
pub fn link_count(path: &Path) -> Result<u32> {
    let f = open_attrs(path).at(path)?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(handle(&f), &mut i) }.map_err(|e| win(path, e))?;
    Ok(i.nNumberOfLinks)
}

/// Swaps in new content, keeping the target's ACL, attributes, creation time and streams.
pub fn replace_file(target: &Path, replacement: &Path) -> Result<()> {
    unsafe { ReplaceFileW(&wide(target), &wide(replacement), PCWSTR::null(), REPLACE_FILE_FLAGS(0), None, None) }
        .map_err(|e| win(target, e))
}

/// Rename that never overwrites and never silently turns into a copy to another volume.
pub fn rename_new(from: &Path, to: &Path) -> Result<()> {
    unsafe { MoveFileExW(&wide(from), &wide(to), MOVEFILE_WRITE_THROUGH) }.map_err(|e| win(from, e))
}

pub fn free_space(path: &Path) -> Option<u64> {
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(&wide(path), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

pub fn running_processes() -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let h = OwnedHandle::from_raw_handle(h.0);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(handle(&h), &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            out.push(String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase());
            ok = Process32NextW(handle(&h), &mut e).is_ok();
        }
    }
    out
}

/// Background mode lowers CPU, disk and memory priority of the calling thread.
pub fn lower_thread_priority() {
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
}

/// Desktop, Start menu and taskbar folders: (path, shared by all users).
pub fn shortcut_folders() -> Vec<(PathBuf, bool)> {
    let known = |id| unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s.map(PathBuf::from)
    };
    let mut v = vec![];
    for (id, shared) in [
        (&FOLDERID_Desktop, false),
        (&FOLDERID_Programs, false),
        (&FOLDERID_PublicDesktop, true),
        (&FOLDERID_CommonPrograms, true),
    ] {
        v.extend(known(id).map(|p| (p, shared)));
    }
    v.extend(known(&FOLDERID_RoamingAppData).map(|p| (p.join(r"Microsoft\Internet Explorer\Quick Launch"), false)));
    v
}

struct Com(bool);

impl Com {
    fn new() -> Self {
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn load_link(path: &Path, mode: STGM) -> Result<(IShellLinkW, IPersistFile)> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| win(path, e))?;
        let file: IPersistFile = link.cast().map_err(|e| win(path, e))?;
        file.Load(&HSTRING::from(path.as_os_str()), mode).map_err(|e| win(path, e))?;
        Ok((link, file))
    }
}

pub fn read_shortcut(path: &Path) -> Result<Shortcut> {
    let _com = Com::new();
    let (link, _file) = load_link(path, STGM_READ)?;
    let mut buf = [0u16; 1024];
    let text = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]);
    let mut s = Shortcut::default();
    unsafe {
        let mut fd = WIN32_FIND_DATAW::default();
        // SLGP_RAWPATH returns the stored text and does not trigger link resolution.
        if link.GetPath(&mut buf, &mut fd, SLGP_RAWPATH.0 as u32).is_ok() {
            s.target = text(&buf);
            let t = |f: FILETIME| Some(((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64).filter(|v| *v != 0);
            s.mtime = t(fd.ftLastWriteTime);
            s.ctime = t(fd.ftCreationTime);
            if fd.dwFileAttributes != 0 {
                let dir = fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
                s.is_dir = Some(dir);
                // The format stores the low 32 bits only.
                s.size = (!dir && fd.nFileSizeLow != 0).then_some(fd.nFileSizeLow as u64);
            }
        }
        if link.GetWorkingDirectory(&mut buf).is_ok() {
            s.working_dir = text(&buf);
        }
        if link.GetArguments(&mut buf).is_ok() {
            s.arguments = text(&buf);
        }
        if link.GetDescription(&mut buf).is_ok() {
            s.description = text(&buf);
        }
        let mut idx = 0;
        if link.GetIconLocation(&mut buf, &mut idx).is_ok() {
            s.icon = text(&buf);
        }
    }
    Ok(s)
}

/// Loads `source`, changes the given fields and saves the result as `dest`.
/// All other properties (arguments, hotkey, console settings, app id) are carried over by the shell.
pub fn write_shortcut(
    source: &Path,
    dest: &Path,
    target: Option<&str>,
    working_dir: Option<&str>,
    icon: Option<&str>,
) -> Result<()> {
    let _com = Com::new();
    let (link, file) = load_link(source, STGM_READ)?;
    unsafe {
        let run = || -> ::windows::core::Result<()> {
            let mut old_dir = [0u16; 1024];
            link.GetWorkingDirectory(&mut old_dir)?;
            if let Some(t) = target {
                link.SetPath(&HSTRING::from(t))?;
            }
            // SetPath silently moves the working directory along if it was the target's folder.
            // Write it explicitly so that only what the user approved changes.
            match working_dir {
                Some(w) => link.SetWorkingDirectory(&HSTRING::from(w))?,
                None => link.SetWorkingDirectory(PCWSTR(old_dir.as_ptr()))?,
            }
            if let Some(i) = icon {
                let mut buf = [0u16; 1024];
                let mut idx = 0;
                link.GetIconLocation(&mut buf, &mut idx)?;
                link.SetIconLocation(&HSTRING::from(i), idx)?;
            }
            file.Save(&HSTRING::from(dest.as_os_str()), false)
        };
        run().map_err(|e| win(dest, e))
    }
}

/// Creates a new shortcut. Used by the test-suite to build fixtures.
pub fn create_shortcut(dest: &Path, target: &Path, working_dir: &Path, args: &str) -> Result<()> {
    let _com = Com::new();
    unsafe {
        let run = || -> ::windows::core::Result<()> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(target.as_os_str()))?;
            link.SetWorkingDirectory(&HSTRING::from(working_dir.as_os_str()))?;
            link.SetArguments(&HSTRING::from(args))?;
            link.SetDescription(&HSTRING::from("fixture"))?;
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(dest.as_os_str()), true)
        };
        run().map_err(|e| win(dest, e))
    }
}
