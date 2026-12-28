//! Local, user-only byte pipes. Use a fresh unpredictable name for each host.
use super::*;
use std::{
    ffi::c_void,
    fs::{self, File, OpenOptions},
    os::windows::{fs::OpenOptionsExt, io::FromRawHandle},
    ptr::null_mut,
};
type Handle = *mut c_void;
pub type Stream = File;
#[repr(C)]
struct Attributes {
    length: u32,
    descriptor: Handle,
    inherit: i32,
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateNamedPipeW(
        name: *const u16,
        open: u32,
        mode: u32,
        instances: u32,
        out: u32,
        input: u32,
        timeout: u32,
        attrs: *mut Attributes,
    ) -> Handle;
    fn ConnectNamedPipe(handle: Handle, overlap: Handle) -> i32;
    fn LocalFree(mem: Handle) -> Handle;
    fn GetCurrentProcess() -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn SetFileSecurityW(path: *const u16, info: u32, descriptor: Handle) -> i32;
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(
        token: Handle,
        class: u32,
        buffer: Handle,
        size: u32,
        needed: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: Handle, output: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        s: *const u16,
        rev: u32,
        out: *mut Handle,
        len: *mut u32,
    ) -> i32;
}
#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(handle: Handle, data: *mut u8, len: u32, flags: u32) -> i32;
}
pub fn random(b: &mut [u8]) -> Result<()> {
    if unsafe { BCryptGenRandom(null_mut(), b.as_mut_ptr(), b.len() as u32, 2) } != 0 {
        return Err(Error::host());
    }
    Ok(())
}
fn dacl() -> Result<Vec<u16>> {
    // TOKEN_USER starts with a SID pointer. The buffer remains live through conversion.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), 8, &mut token) == 0 {
            return Err(Error::host());
        }
        let mut data = [0usize; 128];
        let mut needed = 0;
        let ok = GetTokenInformation(
            token,
            1,
            data.as_mut_ptr().cast(),
            std::mem::size_of_val(&data) as u32,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return Err(Error::host());
        }
        let mut sid = null_mut();
        if ConvertSidToStringSidW(data[0] as Handle, &mut sid) == 0 {
            return Err(Error::host());
        }
        let mut n = 0;
        while *sid.add(n) != 0 {
            n += 1
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(sid, n));
        LocalFree(sid.cast());
        Ok(format!("D:P(A;;GA;;;{text})\0").encode_utf16().collect())
    }
}
pub fn write_key(path: &Path, key: &str) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let tmp = path.with_extension(format!("{}.key", std::process::id()));
    let mut file = File::create_new(&tmp)?;
    let wide: Vec<u16> = tmp.as_os_str().encode_wide().chain([0]).collect();
    let sec = dacl()?;
    // Set a protected user-only DACL while the file is still empty.
    let ok = unsafe {
        let mut sd = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sec.as_ptr(),
            1,
            &mut sd,
            null_mut(),
        ) == 0
        {
            return Err(Error::host());
        }
        let ok = SetFileSecurityW(wide.as_ptr(), 0x80000004, sd);
        LocalFree(sd);
        ok
    };
    if ok == 0 {
        return Err(Error::host());
    }
    writeln!(file, "{}", J::from(key))?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, path)?;
    Ok(())
}
fn pipe(name: &str, security: &[u16], first: bool) -> Result<File> {
    let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let mut sd = null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            security.as_ptr(),
            1,
            &mut sd,
            null_mut(),
        ) == 0
        {
            return Err(Error::host());
        }
        let mut attrs = Attributes {
            length: std::mem::size_of::<Attributes>() as u32,
            descriptor: sd,
            inherit: 0,
        };
        // PIPE_ACCESS_DUPLEX, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_REJECT_REMOTE_CLIENTS
        let h = CreateNamedPipeW(
            wide.as_ptr(),
            if first { 0x80003 } else { 3 },
            8,
            16,
            65536,
            65536,
            1000,
            &mut attrs,
        );
        LocalFree(sd);
        if h as isize == -1 {
            return Err(Error::host());
        }
        Ok(File::from_raw_handle(h))
    }
}
pub fn listen(dir: &Path, tx: mpsc::SyncSender<File>) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    let name = format!(r"\\.\pipe\GraphRelay-{}", secret()?);
    let security = dacl()?;
    let mut f = pipe(&name, &security, true)?;
    fs::write(dir.join("pipe"), &name)?;
    thread::spawn(move || {
        loop {
            let ok = unsafe { ConnectNamedPipe(f.as_raw_handle(), null_mut()) } != 0
                || std::io::Error::last_os_error().raw_os_error() == Some(535);
            let Ok(next) = pipe(&name, &security, false) else {
                break;
            };
            if ok && tx.send(f).is_err() {
                break;
            }
            f = next;
        }
    });
    Ok(())
}
pub fn connect(dir: &Path) -> Result<File> {
    let name = fs::read_to_string(dir.join("pipe"))?;
    if !name
        .strip_prefix(r"\\.\pipe\GraphRelay-")
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(Error::host());
    }
    // SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(0x110000)
        .open(name)?)
}
pub fn finish(s: &File) {
    let _ = s.sync_all();
}
