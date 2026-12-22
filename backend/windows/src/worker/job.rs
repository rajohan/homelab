use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io,
    mem::{size_of, size_of_val},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Security::SECURITY_ATTRIBUTES,
    System::{JobObjects::*, Pipes::CreatePipe, Threading::*},
};

fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
unsafe fn owned(raw: HANDLE) -> io::Result<OwnedHandle> {
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}
fn pipe(parent_reads: bool) -> io::Result<(OwnedHandle, OwnedHandle)> {
    let security = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as _,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let (mut read, mut write) = (null_mut(), null_mut());
    unsafe {
        check(CreatePipe(&mut read, &mut write, &security, 0))?;
        let (read, write) = (owned(read)?, owned(write)?);
        let (parent, child) = if parent_reads {
            (read, write)
        } else {
            (write, read)
        };
        check(SetHandleInformation(
            parent.as_raw_handle(),
            HANDLE_FLAG_INHERIT,
            0,
        ))?;
        Ok((parent, child))
    }
}
struct Attributes(Vec<usize>);
impl Attributes {
    fn new() -> io::Result<Self> {
        let mut bytes = 0;
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut bytes);
        }
        if !(1..65536).contains(&bytes) {
            return Err(io::Error::other("Invalid attribute list size"));
        }
        let mut words = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        unsafe {
            check(InitializeProcThreadAttributeList(
                words.as_mut_ptr().cast(),
                2,
                0,
                &mut bytes,
            ))?
        };
        Ok(Self(words))
    }
    fn set(&mut self, key: u32, handles: &[HANDLE]) -> io::Result<()> {
        unsafe {
            check(UpdateProcThreadAttribute(
                self.0.as_mut_ptr().cast(),
                0,
                key as _,
                handles.as_ptr().cast(),
                size_of_val(handles),
                null_mut(),
                null(),
            ))
        }
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast()) }
    }
}
fn wide(value: &OsStr) -> io::Result<Vec<u16>> {
    let mut units: Vec<_> = value.encode_wide().collect();
    if units.len() > 32766 || units.contains(&0) {
        return Err(io::Error::other("Invalid Windows argument"));
    }
    units.push(0);
    Ok(units)
}
fn quote(line: &mut Vec<u16>, value: &OsStr) -> io::Result<()> {
    let value = wide(value)?;
    line.push(34);
    let mut slashes = 0;
    for &c in &value[..value.len() - 1] {
        if c == 92 {
            slashes += 1;
            continue;
        }
        line.extend(std::iter::repeat_n(
            92,
            if c == 34 { 2 * slashes + 1 } else { slashes },
        ));
        slashes = 0;
        line.push(c);
    }
    line.extend(std::iter::repeat_n(92, slashes * 2));
    line.push(34);
    Ok(())
}
pub(crate) fn environment() -> Vec<u16> {
    let mut output = Vec::new();
    for name in [
        "HOME",
        "PATH",
        "ProgramData",
        "SystemDrive",
        "SystemRoot",
        "TEMP",
        "TMP",
        "TMPDIR",
        "USERPROFILE",
        "WINDIR",
    ] {
        if let Some(v) = std::env::var_os(name) {
            let mut entry = OsString::from(name);
            entry.push("=");
            entry.push(v);
            output.extend(entry.encode_wide());
            output.push(0);
        }
    }
    if output.is_empty() {
        output.push(0);
    }
    output.push(0);
    output
}

/// A process tree bound atomically during creation, with only the three child pipes inherited.
pub struct Job {
    job: OwnedHandle,
    process: OwnedHandle,
    terminate_on_close: bool,
    pub input: Option<File>,
    pub output: Option<File>,
    pub error: Option<File>,
}
impl Job {
    pub fn spawn(
        exe: &Path,
        args: &[String],
        terminate_on_close: bool,
    ) -> io::Result<Self> {
        if !exe.is_absolute() {
            return Err(io::Error::other("Absolute executable required"));
        }
        let dir = exe
            .parent()
            .ok_or_else(|| io::Error::other("Missing directory"))?;
        let mut line = Vec::new();
        quote(&mut line, exe.as_os_str())?;
        for arg in args {
            line.push(32);
            quote(&mut line, OsStr::new(arg))?;
        }
        let mut line = wide(&OsString::from_wide(&line))?;
        let (executable, directory, environment) = (
            wide(exe.as_os_str())?,
            wide(dir.as_os_str())?,
            environment(),
        );
        let (input, child_in) = pipe(false)?;
        let (output, child_out) = pipe(true)?;
        let (error, child_err) = pipe(true)?;
        unsafe {
            let job = owned(CreateJobObjectW(null(), null()))?;
            let mut limit = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            if terminate_on_close {
                limit.BasicLimitInformation.LimitFlags =
                    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            }
            check(SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limit).cast(),
                size_of_val(&limit) as _,
            ))?;
            let jobs = [job.as_raw_handle()];
            let children = [
                child_in.as_raw_handle(),
                child_out.as_raw_handle(),
                child_err.as_raw_handle(),
            ];
            let mut attributes = Attributes::new()?;
            attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
            attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &children)?;
            let mut startup = STARTUPINFOEXW::default();
            startup.StartupInfo.cb = size_of_val(&startup) as _;
            startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            startup.StartupInfo.hStdInput = children[0];
            startup.StartupInfo.hStdOutput = children[1];
            startup.StartupInfo.hStdError = children[2];
            startup.lpAttributeList = attributes.0.as_mut_ptr().cast();
            let mut info = PROCESS_INFORMATION::default();
            check(CreateProcessW(
                executable.as_ptr(),
                line.as_mut_ptr(),
                null(),
                null(),
                1,
                CREATE_NO_WINDOW
                    | EXTENDED_STARTUPINFO_PRESENT
                    | CREATE_UNICODE_ENVIRONMENT
                    | CREATE_SUSPENDED,
                environment.as_ptr().cast(),
                directory.as_ptr(),
                &startup.StartupInfo,
                &mut info,
            ))?;
            let child_thread = owned(info.hThread)?;
            let mut result = Self {
                job,
                process: owned(info.hProcess)?,
                terminate_on_close: true,
                input: Some(input.into()),
                output: Some(output.into()),
                error: Some(error.into()),
            };
            let mut assigned = 0;
            check(IsProcessInJob(
                result.process.as_raw_handle(),
                result.job.as_raw_handle(),
                &mut assigned,
            ))?;
            if assigned == 0 || ResumeThread(child_thread.as_raw_handle()) != 1 {
                return Err(io::Error::other("Worker ownership failed"));
            }
            result.terminate_on_close = terminate_on_close;
            Ok(result)
        }
    }
    pub fn exited(&self) -> io::Result<bool> {
        match unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }
    pub fn exit_code(&self) -> io::Result<u32> {
        if !self.exited()? {
            return Err(io::Error::other("Process is still active"));
        }
        let mut code = 0;
        unsafe { check(GetExitCodeProcess(self.process.as_raw_handle(), &mut code))? };
        Ok(code)
    }
    fn active(&self) -> io::Result<u32> {
        let mut counts = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        unsafe {
            check(QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut counts).cast(),
                size_of_val(&counts) as _,
                null_mut(),
            ))?;
        }
        Ok(counts.ActiveProcesses)
    }
    pub fn stop_and_confirm(&mut self) -> io::Result<bool> {
        if !self.terminate_on_close {
            return Ok(false);
        }
        unsafe {
            check(TerminateJobObject(self.job.as_raw_handle(), 1))?;
        }
        let deadline = Instant::now() + Duration::from_millis(1500);
        loop {
            if self.active()? == 0 {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
    pub fn finish_installer(&mut self) -> io::Result<bool> {
        if self.terminate_on_close {
            return Err(io::Error::other("Committed installer required"));
        }
        self.input.take();
        let (sender, receiver) = mpsc::channel();
        for reader in [&mut self.output, &mut self.error] {
            let mut reader = reader
                .take()
                .ok_or_else(|| io::Error::other("Installer pipes missing"))?;
            let sender = sender.clone();
            thread::spawn(move || {
                let _ = io::copy(&mut reader, &mut io::sink());
                let _ = sender.send(());
            });
        }
        while self.active()? != 0 {
            thread::sleep(Duration::from_millis(50));
        }
        let timeout = Duration::from_millis(1500);
        Ok(receiver.recv_timeout(timeout).is_ok()
            && receiver.recv_timeout(timeout).is_ok()
            && self.exit_code()? == 0)
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        if self.terminate_on_close {
            unsafe {
                TerminateJobObject(self.job.as_raw_handle(), 1);
            }
        }
    }
}
