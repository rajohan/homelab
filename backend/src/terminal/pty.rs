//! A local pseudoterminal that serves as the SSH client's controlling terminal.
use std::{
    ffi::CStr,
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    process::Stdio,
};
use tokio::{io::unix::AsyncFd, process::Child};

pub(crate) struct Pty {
    master: AsyncFd<OwnedFd>,
}

fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

fn window(cols: u16, rows: u16) -> libc::winsize {
    libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

impl Pty {
    /// Open a pseudoterminal pair. Both descriptors are close-on-exec, so other
    /// sessions' SSH clients never inherit them.
    pub(crate) fn open(cols: u16, rows: u16) -> io::Result<(Self, OwnedFd)> {
        let flags = libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC;
        let master = check(unsafe {
            libc::open(c"/dev/ptmx".as_ptr(), flags | libc::O_NONBLOCK)
        })?;
        let master = unsafe { OwnedFd::from_raw_fd(master) };
        check(unsafe { libc::grantpt(master.as_raw_fd()) })?;
        check(unsafe { libc::unlockpt(master.as_raw_fd()) })?;
        let mut name = [0 as libc::c_char; 128];
        let result =
            unsafe { libc::ptsname_r(master.as_raw_fd(), name.as_mut_ptr(), name.len()) };
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result));
        }
        let path = unsafe { CStr::from_ptr(name.as_ptr()) };
        let replica = check(unsafe { libc::open(path.as_ptr(), flags) })?;
        let replica = unsafe { OwnedFd::from_raw_fd(replica) };
        let size = window(cols, rows);
        check(unsafe { libc::ioctl(replica.as_raw_fd(), libc::TIOCSWINSZ, &size) })?;
        // SAFETY: the AsyncFd owns the descriptor, which stays open until it is dropped.
        let master = unsafe { AsyncFd::register(master) }?;
        Ok((Self { master }, replica))
    }

    /// Run `command` as the leader of a new session with `replica` as its
    /// controlling terminal and standard streams.
    pub(crate) fn spawn(
        mut command: tokio::process::Command,
        replica: OwnedFd,
    ) -> io::Result<Child> {
        command
            .stdin(Stdio::from(replica.try_clone()?))
            .stdout(Stdio::from(replica.try_clone()?))
            .stderr(Stdio::from(replica));
        let parent = std::process::id() as libc::pid_t;
        // Only async-signal-safe calls are made between fork and exec.
        unsafe {
            command.pre_exec(move || {
                // End the shell if the terminal host exits without cleaning up.
                check(libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL))?;
                if libc::getppid() != parent {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                check(libc::setsid())?;
                check(libc::ioctl(0, libc::TIOCSCTTY, 0))?;
                Ok(())
            });
        }
        // Dropping the command afterwards closes this process's copies of the replica.
        command.spawn()
    }

    /// Read output. Returns zero once every process has closed the terminal.
    pub(crate) async fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            let mut ready = self.master.readable().await?;
            match ready.try_io(|fd| {
                let n = unsafe {
                    libc::read(fd.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len())
                };
                if n < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(n as usize)
                }
            }) {
                // Linux reports EIO after the last replica descriptor closes.
                Ok(Err(e)) if e.raw_os_error() == Some(libc::EIO) => return Ok(0),
                Ok(result) => return result,
                Err(_) => continue,
            }
        }
    }

    /// Write `data` while `hold` allows it. `hold` runs right before each write and
    /// returns a guard that is kept until that write returns, so whoever takes the
    /// same lock stops the remaining writes. The descriptor is non-blocking, so no
    /// write waits while the guard is held.
    /// Returns whether all of `data` was written.
    pub(crate) async fn write_while<G>(
        &self,
        mut data: &[u8],
        mut hold: impl FnMut() -> Option<G>,
    ) -> io::Result<bool> {
        while !data.is_empty() {
            let mut ready = self.master.writable().await?;
            match ready.try_io(|fd| {
                let Some(_held) = hold() else {
                    return Ok(None);
                };
                let n = unsafe {
                    libc::write(fd.as_raw_fd(), data.as_ptr().cast(), data.len())
                };
                if n < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(Some(n as usize))
                }
            }) {
                Ok(Ok(None)) => return Ok(false),
                Ok(Ok(Some(0))) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(Ok(Some(n))) => data = &data[n..],
                Ok(Err(e)) => return Err(e),
                Err(_) => continue,
            }
        }
        Ok(true)
    }

    /// The kernel signals the SSH client, which forwards the new size to the remote terminal.
    pub(crate) fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let size = window(cols, rows);
        check(unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &size) })?;
        Ok(())
    }
}
