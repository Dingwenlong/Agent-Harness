//! Small Win32 boundary. No user-supplied paths. Files inherit an owner-only ACL.
use super::{Outcome, FAIL, UNBOUND};
use std::{
    ffi::{c_void, OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::ErrorKind,
    mem::{size_of, zeroed},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree},
    Security::{Authorization::*, Cryptography::*, *},
    Storage::FileSystem::*,
    System::{
        Com::CoTaskMemFree,
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
    UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath},
};
use zeroize::Zeroize;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

// SAFETY: caller supplies an owned live NUL-terminated Windows API result.
unsafe fn from_wide(p: *const u16) -> OsString {
    let mut len = 0;
    while *p.add(len) != 0 {
        len += 1;
    }
    OsString::from_wide(std::slice::from_raw_parts(p, len))
}

pub(super) fn location() -> Outcome<PathBuf> {
    Ok(local_data()?.join("Centaurus Personal Preview"))
}
pub(crate) fn local_data() -> Outcome<PathBuf> {
    // SAFETY: shell supplies a NUL-terminated buffer on success. Release once.
    unsafe {
        let mut path = null_mut();
        if SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, null_mut(), &mut path) < 0
            || path.is_null()
        {
            CoTaskMemFree(path.cast());
            return Err(FAIL);
        }
        let base = PathBuf::from(from_wide(path));
        CoTaskMemFree(path.cast());
        Ok(base)
    }
}

struct Alloc(*mut c_void);
impl Drop for Alloc {
    fn drop(&mut self) {
        // SAFETY: only initialized with a LocalAlloc family allocation.
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn with_sid<T>(check: impl FnOnce(PSID) -> Outcome<T>) -> Outcome<T> {
    // SAFETY: token is held for both size and read operations and closed once.
    // The TOKEN_USER points into the suitably aligned live buffer throughout check.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(FAIL);
        }
        let mut size = 0;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut size);
        if !(size_of::<TOKEN_USER>()..=4096).contains(&(size as usize)) {
            CloseHandle(token);
            return Err(FAIL);
        }
        let mut buf = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), size, &mut size);
        CloseHandle(token);
        if ok == 0 {
            return Err(FAIL);
        }
        check((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

/// Protect new project data at creation. Never rewrite an existing ACL.
/// An old database can still be opened locally. Its cloud binding performs
/// the stricter identity and access checks below.
pub(crate) fn prepare_tasks(path: &Path) -> Outcome<()> {
    if !path.ends_with("project-tasks") || !path.is_absolute() {
        return Err(FAIL);
    }
    match path.symlink_metadata() {
        Ok(m) if m.is_dir() && !m.is_symlink() => directory(path).map(drop),
        Err(e) if e.kind() == ErrorKind::NotFound => root(path, true).map(drop),
        _ => Err(FAIL),
    }
}
fn create_private(path: &Path) -> Outcome<()> {
    create_dir(path, false)
}
pub(crate) fn create_new_private(path: &Path) -> Outcome<()> {
    create_dir(path, true)
}
fn create_dir(path: &Path, exclusive: bool) -> Outcome<()> {
    // SAFETY: SID belongs to the current token, SDDL is compiled from it and
    // applied on creation. We never change ACLs on pre-existing directories.
    with_sid(|sid| unsafe {
        let mut text = null_mut();
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(FAIL);
        }
        let _sid = Alloc(text.cast());
        let user = from_wide(text).into_string().map_err(|_| FAIL)?;
        let sddl = wide(OsStr::new(&format!("O:{user}D:P(A;OICI;FA;;;{user})")));
        let mut sd = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        ) == 0
        {
            return Err(FAIL);
        }
        let _sd = Alloc(sd);
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        if CreateDirectoryW(wide(path.as_os_str()).as_ptr(), &sa) == 0
            && (exclusive || std::io::Error::last_os_error().kind() != ErrorKind::AlreadyExists)
        {
            return Err(FAIL);
        }
        Ok(())
    })
}

fn acl(file: &File, dir: bool) -> Outcome<()> {
    // SAFETY: GetSecurityInfo returns the owner and DACL inside the descriptor.
    // Windows validates on-disk ACLs. Check ACE type and size before casting it.
    with_sid(|sid| unsafe {
        let mut owner = null_mut();
        let mut acl = null_mut();
        let mut desc = null_mut();
        if GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut desc,
        ) != 0
        {
            return Err(FAIL);
        }
        let _sd = Alloc(desc);
        if acl.is_null() || owner.is_null() || EqualSid(sid, owner) == 0 || (*acl).AceCount != 1 {
            return Err(FAIL);
        }
        let mut raw = null_mut();
        if GetAce(acl, 0, &mut raw) == 0 || raw.is_null() {
            return Err(FAIL);
        }
        let head = &*raw.cast::<ACE_HEADER>();
        const ALLOW: u8 = 0; // ACCESS_ALLOWED_ACE_TYPE
        if head.AceType != ALLOW || (head.AceSize as usize) < size_of::<ACCESS_ALLOWED_ACE>() {
            return Err(FAIL);
        }
        let flags = u32::from(head.AceFlags);
        let inherit = OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE;
        let ace = &*raw.cast::<ACCESS_ALLOWED_ACE>();
        if flags & INHERIT_ONLY_ACE != 0
            || (dir && flags & inherit != inherit)
            || ace.Mask != FILE_ALL_ACCESS
            || EqualSid(sid, std::ptr::addr_of!(ace.SidStart).cast_mut().cast()) == 0
        {
            return Err(FAIL);
        }
        Ok(())
    })
}

pub(crate) fn info(file: &File) -> Outcome<BY_HANDLE_FILE_INFORMATION> {
    // SAFETY: file is open, info is filled by Windows before use.
    unsafe {
        let mut info = zeroed();
        if GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0 {
            return Err(FAIL);
        }
        if info.dwFileAttributes
            & (FILE_ATTRIBUTE_REPARSE_POINT
                | FILE_ATTRIBUTE_OFFLINE
                | FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
            != 0
        {
            return Err(FAIL);
        }
        Ok(info)
    }
}

pub(super) fn file_id(file: &File) -> Outcome<String> {
    let i = info(file)?;
    if i.dwVolumeSerialNumber == 0 || i.nFileIndexHigh == 0 && i.nFileIndexLow == 0 {
        return Err(FAIL);
    }
    Ok(format!(
        "{:08x}-{:08x}{:08x}",
        i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow
    ))
}

fn directory(path: &Path) -> Outcome<File> {
    let f = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .map_err(|_| FAIL)?;
    if info(&f)?.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return Err(FAIL);
    }
    Ok(f)
}

pub(super) fn root(path: &Path, create: bool) -> Outcome<File> {
    if !path.is_absolute()
        || !matches!(path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
    {
        return Err(FAIL);
    }
    let drive = path.ancestors().last().ok_or(FAIL)?;
    // SAFETY: pass NUL-terminated drive root, require DRIVE_FIXED.
    if unsafe { GetDriveTypeW(wide(drive.as_os_str()).as_ptr()) } != 3 {
        return Err(FAIL);
    }
    let parent = path.parent().ok_or(FAIL)?;
    let _parent = directory(parent)?;
    for part in parent.ancestors().skip(1) {
        if info(&directory(part)?)?.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
            return Err(FAIL);
        }
    }
    if create {
        create_private(path)?;
    }
    let f = directory(path)?;
    acl(&f, true)?;
    Ok(f)
}

fn checked(file: File) -> Outcome<File> {
    let i = info(&file)?;
    if i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 || i.nNumberOfLinks != 1 {
        return Err(FAIL);
    }
    acl(&file, false)?;
    Ok(file)
}

// The existing tasks ledger inherits the Windows profile DACL. In contrast
// to the credential vault, SYSTEM and local administrators may also appear.
// Never modify ACLs or adopt a file accessible by any other principal.
pub(crate) fn project_file(path: &Path) -> Outcome<(File, String)> {
    let f = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| FAIL)?;
    let i = info(&f)?;
    if i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 || i.nNumberOfLinks != 1 {
        return Err(FAIL);
    }
    project_acl(&f)?;
    let id = file_id(&f)?;
    Ok((f, id))
}
pub(crate) fn project_acl(f: &File) -> Outcome<()> {
    verify_owned_acl(f, false)
}

// Electron grants this one sandbox capability Modify access to three
// Chromium cache directories. It must never authorize a managed root,
// project file, vault or any child we actually read.
pub(crate) fn chromium_cache_acl(f: &File) -> Outcome<()> {
    if info(f)?.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return Err(FAIL);
    }
    verify_owned_acl(f, true)
}

fn verify_owned_acl(f: &File, cache: bool) -> Outcome<()> {
    // SAFETY: each ACE pointer is borrowed from the live security descriptor.
    with_sid(|sid| unsafe {
        let (mut owner, mut acl, mut desc) = (null_mut(), null_mut(), null_mut());
        if GetSecurityInfo(
            f.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut desc,
        ) != 0
        {
            return Err(FAIL);
        }
        let _sd = Alloc(desc);
        if acl.is_null() || owner.is_null() || EqualSid(sid, owner) == 0 {
            return Err(FAIL);
        }
        let mut own = false;
        for index in 0..(*acl).AceCount {
            let mut raw = null_mut();
            if GetAce(acl, index.into(), &mut raw) == 0 || raw.is_null() {
                return Err(FAIL);
            }
            let head = &*raw.cast::<ACE_HEADER>();
            if head.AceType != 0 || (head.AceSize as usize) < size_of::<ACCESS_ALLOWED_ACE>() {
                return Err(FAIL);
            }
            let subject =
                std::ptr::addr_of_mut!((*raw.cast::<ACCESS_ALLOWED_ACE>()).SidStart).cast();
            if EqualSid(sid, subject) != 0 {
                own = true;
            } else if IsWellKnownSid(subject, WinLocalSystemSid) == 0
                && IsWellKnownSid(subject, WinBuiltinAdministratorsSid) == 0
            {
                if cache
                    && matches!(
                        (*raw.cast::<ACCESS_ALLOWED_ACE>()).Mask,
                        0x1301bf | 0xe0010000
                    )
                {
                    const CAPABILITY:&str="S-1-15-3-1024-395641907-2340533657-1796656376-1949871151-3167452726-3934347287-2361051074-3061173417";
                    let mut name = null_mut();
                    if ConvertSidToStringSidW(subject, &mut name) == 0 {
                        return Err(FAIL);
                    }
                    let _name = Alloc(name.cast());
                    if from_wide(name) == CAPABILITY {
                        continue;
                    }
                }
                return Err("ERR_PROJECT_ACL");
            }
        }
        if own {
            Ok(())
        } else {
            Err(FAIL)
        }
    })?;
    Ok(())
}

pub(super) fn lock(path: &Path) -> Outcome<File> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| FAIL)?;
    checked(lock)
}

pub(super) fn create(path: &Path) -> Outcome<File> {
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| FAIL)?;
    checked(f)
}

pub(super) fn existing(path: &Path) -> Outcome<Option<File>> {
    match OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(file) => checked(file).map(Some),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(UNBOUND),
    }
}

pub(super) fn remove(path: &Path) -> Outcome<()> {
    if existing(path)?.is_some() {
        fs::remove_file(path).map_err(|_| FAIL)?;
        if existing(path)?.is_some() {
            return Err(FAIL);
        }
    }
    Ok(())
}

pub(crate) fn publish(source: &Path, target: &Path, replace: bool) -> Outcome<()> {
    let flags = MOVEFILE_WRITE_THROUGH
        | if replace {
            MOVEFILE_REPLACE_EXISTING
        } else {
            0
        };
    // SAFETY: same-directory validated paths, closed handles, no copy fallback.
    if unsafe {
        MoveFileExW(
            wide(source.as_os_str()).as_ptr(),
            wide(target.as_os_str()).as_ptr(),
            flags,
        )
    } == 0
    {
        return Err(FAIL);
    }
    Ok(())
}

pub(crate) fn dpapi(bytes: &[u8], purpose: &[u8], seal: bool) -> Outcome<Vec<u8>> {
    let blob = |b: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: b.len() as u32,
        pbData: b.as_ptr().cast_mut(),
    };
    // SAFETY: synchronous calls borrow bounded input immutably. The returned
    // LocalAlloc buffer is cleared before freeing. No machine key or UI fallback.
    unsafe {
        let input = blob(bytes);
        let entropy = blob(purpose);
        let mut out = zeroed();
        let flags = CRYPTPROTECT_UI_FORBIDDEN;
        let ok = if seal {
            CryptProtectData(&input, null(), &entropy, null(), null(), flags, &mut out)
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                flags,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(FAIL);
        }
        let _allocation = Alloc(out.pbData.cast());
        let result = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = result.to_vec();
        result.zeroize();
        Ok(copy)
    }
}
