//! `openpty` backend (Linux, macOS).
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};

use crate::{CommandSpec, PtySize};

pub fn default_shell() -> CommandSpec {
    let program = std::env::var("SHELL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/bin/sh".into());
    CommandSpec {
        program,
        args: Vec::new(),
    }
}

fn winsize(size: PtySize) -> libc::winsize {
    libc::winsize {
        ws_row: size.rows,
        ws_col: size.cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

pub struct Pty {
    master: File,
    child: Child,
}

impl Pty {
    pub fn spawn(cmd: &CommandSpec, size: PtySize) -> io::Result<Pty> {
        let (mut master, mut slave) = (0, 0);
        let mut ws = winsize(size);
        // SAFETY: out-pointers valid; NULL name/termios selects defaults. Raw `*mut` pointers
        // because macOS declares termios/winsize as `*mut` and Linux as `*const` (`*mut`
        // coerces to both; a `&mut` would trip clippy's unnecessary_mut_passed on Linux).
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &raw mut ws,
            )
        };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openpty returned two fresh descriptors that we now own.
        let (master, slave) =
            unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        // Neither end may leak into the shell (or into a process another thread spawns): the
        // child gets the slave only through the dup2'd stdin/stdout/stderr below.
        set_cloexec(master.as_raw_fd())?;
        set_cloexec(slave.as_raw_fd())?;

        let mut command = Command::new(&cmd.program);
        command
            .args(&cmd.args)
            .env("TERM", "xterm-256color")
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        // SAFETY: only async-signal-safe calls between fork and exec.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command.spawn()?;
        Ok(Pty {
            master: File::from(master),
            child,
        })
    }

    pub fn reader(&self) -> io::Result<Box<dyn io::Read + Send>> {
        Ok(Box::new(EioIsEof(self.master.try_clone()?)))
    }

    pub fn writer(&self) -> io::Result<Box<dyn io::Write + Send>> {
        Ok(Box::new(self.master.try_clone()?))
    }

    pub fn resize(&self, size: PtySize) -> io::Result<()> {
        let ws = winsize(size);
        // SAFETY: valid master fd and winsize pointer.
        if unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &ws) } == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn try_wait(&mut self) -> io::Result<Option<i32>> {
        Ok(self.child.try_wait()?.map(|s| s.code().unwrap_or(-1)))
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // Hang up the session like a closed terminal window would: SIGHUP to the whole process
        // group (the shell is its leader after setsid), then make sure the shell is gone.
        let pid = self.child.id() as libc::pid_t;
        // SAFETY: signalling a process group we created; failure (already gone) is harmless.
        unsafe { libc::kill(-pid, libc::SIGHUP) };
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn set_cloexec(fd: i32) -> io::Result<()> {
    // SAFETY: fcntl on an fd we own.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFD);
        if flags == -1 || libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Linux reports EIO on the master once the child side closes; that is end-of-file.
struct EioIsEof(File);
impl io::Read for EioIsEof {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buf) {
            Err(e) if e.raw_os_error() == Some(libc::EIO) => Ok(0),
            other => other,
        }
    }
}
