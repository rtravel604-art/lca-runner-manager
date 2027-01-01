use std::{
    fs::{File, OpenOptions},
    io::{self, Error},
    mem::{size_of, zeroed},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::*,
    Storage::FileSystem::*,
    System::{Diagnostics::ToolHelp::*, Services::*},
};
fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::last_os_error())
    }
}
pub fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
pub fn free(p: &Path) -> io::Result<u64> {
    let mut n = 0;
    unsafe { check(GetDiskFreeSpaceExW(wide(p).as_ptr(), &mut n, null_mut(), null_mut()) != 0)? };
    Ok(n)
}
pub fn pin(p: &Path, dir: bool, delete: bool) -> io::Result<(File, BY_HANDLE_FILE_INFORMATION)> {
    let f = OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES | if delete { DELETE } else { 0 })
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(p)?;
    unsafe {
        let mut info = zeroed();
        check(GetFileInformationByHandle(f.as_raw_handle(), &mut info) != 0)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != dir
            || (!dir && info.nNumberOfLinks != 1)
        {
            return Err(Error::other("Unsafe link or changed type"));
        }
        Ok((f, info))
    }
}
pub fn remove(f: &File) -> io::Result<()> {
    let d = FILE_DISPOSITION_INFO { DeleteFile: true };
    unsafe {
        check(
            SetFileInformationByHandle(
                f.as_raw_handle(),
                FileDispositionInfo,
                (&d as *const FILE_DISPOSITION_INFO).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            ) != 0,
        )
    }
}
struct Service(SC_HANDLE);
impl Drop for Service {
    fn drop(&mut self) {
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}
pub fn idle(service: &str, root: &Path) -> io::Result<()> {
    if !service.starts_with("actions.runner.") || service.contains('\0') {
        return Err(Error::other("Official service required"));
    }
    unsafe {
        let scm = Service(OpenSCManagerW(null_mut(), null_mut(), SC_MANAGER_CONNECT));
        check(!scm.0.is_null())?;
        let svc = Service(OpenServiceW(
            scm.0,
            wide(Path::new(service)).as_ptr(),
            SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS,
        ));
        check(!svc.0.is_null())?;
        let mut s = zeroed();
        check(QueryServiceStatus(svc.0, &mut s) != 0)?;
        let mut buf = [0u64; 1024];
        let cfg = buf.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        let mut needed = 0;
        check(QueryServiceConfigW(svc.0, cfg, 8192, &mut needed) != 0)?;
        let account = (*cfg).lpServiceStartName;
        if account.is_null() {
            return Err(Error::other("Missing account"));
        }
        let mut len = 0;
        while len < 256 && *account.add(len) != 0 {
            len += 1
        }
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(account, len));
        if !name.eq_ignore_ascii_case(r"NT AUTHORITY\NETWORK SERVICE")
            && !name.eq_ignore_ascii_case(r"NT AUTHORITY\NetworkService")
        {
            return Err(Error::other("Expected Network Service"));
        }
        let mut expected = wide(&root.join("bin/RunnerService.exe"));
        expected.pop();
        let mut actual = Vec::new();
        let mut ptr = (*cfg).lpBinaryPathName;
        while *ptr != 0 {
            actual.push(*ptr);
            ptr = ptr.add(1)
        }
        if s.dwCurrentState != SERVICE_STOPPED
            || (*cfg).dwStartType != SERVICE_DISABLED
            || !String::from_utf16_lossy(&actual)
                .trim_matches('"')
                .eq_ignore_ascii_case(&String::from_utf16_lossy(&expected).replace('/', "\\"))
        {
            return Err(Error::other(
                "Require matching stopped and disabled service",
            ));
        }
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        check(snap != INVALID_HANDLE_VALUE)?;
        let mut e: PROCESSENTRY32W = zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as _;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let name = String::from_utf16_lossy(&e.szExeFile).to_lowercase();
            if name.starts_with("runner.") || name.starts_with("runnerservice.") {
                CloseHandle(snap);
                return Err(Error::other("Runner process present"));
            }
            ok = Process32NextW(snap, &mut e);
        }
        let end = GetLastError();
        CloseHandle(snap);
        check(end == ERROR_NO_MORE_FILES)
    }
}

/// Hold the official listener entry points closed to new opens throughout maintenance.
pub fn maintenance(root: &Path, service: &str) -> io::Result<Vec<File>> {
    let mut locks = vec![
        pin(root, true, false)?.0,
        pin(&root.join("bin"), true, false)?.0,
    ];
    for name in [
        "Runner.Listener.exe",
        "Runner.Listener.dll",
        "Runner.Worker.exe",
        "Runner.Worker.dll",
        "RunnerService.exe",
    ] {
        let f = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(root.join("bin").join(name))?;
        if std::os::windows::fs::MetadataExt::file_attributes(&f.metadata()?)
            & FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return Err(Error::other("Unsafe listener"));
        }
        locks.push(f)
    }
    idle(service, root)?;
    Ok(locks)
}

/// Return true only for the built-in Network Service SID S-1-5-20.
pub fn runner_owned(file: &File) -> io::Result<bool> {
    use windows_sys::Win32::Security::*;
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn GetSecurityInfo(
            handle: HANDLE,
            object: u32,
            mask: u32,
            owner: *mut PSID,
            group: *mut PSID,
            dacl: *mut *mut ACL,
            sacl: *mut *mut ACL,
            descriptor: *mut PSECURITY_DESCRIPTOR,
        ) -> u32;
    }
    unsafe {
        let mut owner = null_mut();
        let mut descriptor = null_mut();
        let result = GetSecurityInfo(
            file.as_raw_handle(),
            1,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        if result != 0 {
            return Err(Error::from_raw_os_error(result as i32));
        }
        let valid = !owner.is_null() && IsWellKnownSid(owner, WinNetworkServiceSid) != 0;
        LocalFree(descriptor);
        Ok(valid)
    }
}
