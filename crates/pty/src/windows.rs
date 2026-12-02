//! ConPTY backend (Windows 10 1809+).
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetExitCodeProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION, STARTUPINFOEXW,
    UpdateProcThreadAttribute, WaitForSingleObject,
};

use crate::{CommandSpec, PtySize};

pub fn default_shell() -> CommandSpec {
    for candidate in ["pwsh.exe", "powershell.exe"] {
        if let Some(path) = find_in_path(candidate) {
            // Absolute path: a bare name lets CreateProcessW try the current directory first,
            // where a planted pwsh.exe would run instead.
            return CommandSpec {
                program: path.to_string_lossy().into_owned(),
                args: vec!["-NoLogo".into()],
            };
        }
    }
    let comspec = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
    CommandSpec {
        program: comspec,
        args: Vec::new(),
    }
}

fn find_in_path(exe: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(exe))
        .find(|p| p.is_file())
}

fn coord(size: PtySize) -> COORD {
    COORD {
        X: size.cols as i16,
        Y: size.rows as i16,
    }
}

fn last_error() -> io::Error {
    io::Error::last_os_error()
}

fn hresult(hr: i32) -> io::Result<()> {
    if hr >= 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(hr))
    }
}

/// Quote one argument following the MSVC CommandLineToArgvW rules.
fn quote_arg(arg: &str, out: &mut String) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
}

pub struct Pty {
    hpc: HPCON,
    process: OwnedHandle,
    /// Our end of the child's stdin.
    input: File,
    /// Our end of the child's stdout.
    output: File,
}

// SAFETY: HPCON is an opaque handle usable from any thread; all other fields are Send.
unsafe impl Send for Pty {}
unsafe impl Sync for Pty {}

impl Pty {
    pub fn spawn(cmd: &CommandSpec, size: PtySize) -> io::Result<Pty> {
        // SAFETY: plain Win32 calls with valid out-pointers; every handle created here is
        // either moved into an owning type or closed on every path below.
        unsafe {
            let (mut in_read, mut in_write): (HANDLE, HANDLE) = (ptr::null_mut(), ptr::null_mut());
            let (mut out_read, mut out_write): (HANDLE, HANDLE) =
                (ptr::null_mut(), ptr::null_mut());
            if CreatePipe(&mut in_read, &mut in_write, ptr::null(), 0) == 0 {
                return Err(last_error());
            }
            let input = File::from_raw_handle(in_write);
            if CreatePipe(&mut out_read, &mut out_write, ptr::null(), 0) == 0 {
                CloseHandle(in_read);
                return Err(last_error());
            }
            let output = File::from_raw_handle(out_read);

            let mut hpc: HPCON = 0;
            let hr = CreatePseudoConsole(coord(size), in_read, out_write, 0, &mut hpc);
            // The pseudoconsole duplicated these; our copies would keep the pipes open.
            CloseHandle(in_read);
            CloseHandle(out_write);
            hresult(hr)?;

            match spawn_attached(hpc, cmd) {
                Ok(process) => Ok(Pty {
                    hpc,
                    process,
                    input,
                    output,
                }),
                Err(e) => {
                    ClosePseudoConsole(hpc);
                    Err(e)
                }
            }
        }
    }

    pub fn reader(&self) -> io::Result<Box<dyn io::Read + Send>> {
        Ok(Box::new(self.output.try_clone()?))
    }

    pub fn writer(&self) -> io::Result<Box<dyn io::Write + Send>> {
        Ok(Box::new(self.input.try_clone()?))
    }

    pub fn resize(&self, size: PtySize) -> io::Result<()> {
        // SAFETY: `hpc` is valid until drop.
        hresult(unsafe { ResizePseudoConsole(self.hpc, coord(size)) })
    }

    pub fn try_wait(&mut self) -> io::Result<Option<i32>> {
        use std::os::windows::io::AsRawHandle;
        let h = self.process.as_raw_handle() as HANDLE;
        // SAFETY: `h` is a valid process handle owned by `self`.
        unsafe {
            if WaitForSingleObject(h, 0) != WAIT_OBJECT_0 {
                return Ok(None);
            }
            let mut code: u32 = 0;
            if GetExitCodeProcess(h, &mut code) == 0 {
                return Err(last_error());
            }
            Ok((code != STILL_ACTIVE as u32).then_some(code as i32))
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // Closing the pseudoconsole ends the session; readers then see EOF.
        // SAFETY: `hpc` is valid and closed exactly once here.
        unsafe { ClosePseudoConsole(self.hpc) };
    }
}

/// Start `cmd` with the pseudoconsole as its console.
///
/// # Safety
/// `hpc` must be a live pseudoconsole handle.
unsafe fn spawn_attached(hpc: HPCON, cmd: &CommandSpec) -> io::Result<OwnedHandle> {
    let mut line = String::new();
    quote_arg(&cmd.program, &mut line);
    for a in &cmd.args {
        line.push(' ');
        quote_arg(a, &mut line);
    }
    let mut wide: Vec<u16> = std::ffi::OsStr::new(&line)
        .encode_wide()
        .chain([0])
        .collect();

    // SAFETY: attribute list buffer sized by the first InitializeProcThreadAttributeList
    // call; the list is deleted before the buffer is freed; `hpc` outlives CreateProcessW.
    unsafe {
        let mut bytes: usize = 0;
        InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut bytes);
        let mut attr_buf = vec![0u8; bytes];
        let attrs = attr_buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
        if InitializeProcThreadAttributeList(attrs, 1, 0, &mut bytes) == 0 {
            return Err(last_error());
        }
        let result = (|| {
            if UpdateProcThreadAttribute(
                attrs,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                hpc as *const core::ffi::c_void,
                std::mem::size_of::<HPCON>(),
                ptr::null_mut(),
                ptr::null(),
            ) == 0
            {
                return Err(last_error());
            }
            let mut si: STARTUPINFOEXW = std::mem::zeroed();
            si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            si.lpAttributeList = attrs;
            // Without this the child inherits our std handles instead of the pseudoconsole.
            si.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
            si.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
            si.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
            si.StartupInfo.dwFlags = windows_sys::Win32::System::Threading::STARTF_USESTDHANDLES;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            if CreateProcessW(
                ptr::null(),
                wide.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT,
                ptr::null(),
                ptr::null(),
                &si.StartupInfo,
                &mut pi,
            ) == 0
            {
                return Err(last_error());
            }
            CloseHandle(pi.hThread);
            Ok(OwnedHandle::from_raw_handle(pi.hProcess as _))
        })();
        DeleteProcThreadAttributeList(attrs);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::quote_arg;

    #[test]
    fn quoting_follows_commandlinetoargvw() {
        let q = |s: &str| {
            let mut o = String::new();
            quote_arg(s, &mut o);
            o
        };
        assert_eq!(q("plain"), "plain");
        assert_eq!(q("two words"), "\"two words\"");
        assert_eq!(q(""), "\"\"");
        assert_eq!(q(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(q(r"C:\dir with space\"), r#""C:\dir with space\\""#);
    }
}
