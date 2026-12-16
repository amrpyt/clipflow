//! Bounded subprocess execution with independent cancellation and disk-backed output.
use crate::adapters::workspace::capture_tempfile;
use std::{
    io::{self, Read},
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

const MAX_STDERR: u64 = 64 * 1024 * 1024;
const MAX_PROCESSES: usize = 8;
static ACTIVE: Mutex<usize> = Mutex::new(0);
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        *ACTIVE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) -= 1;
    }
}

fn check(deadline: Instant, cancel: Option<&AtomicBool>) -> io::Result<()> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Cancelled by user",
        ));
    }
    if Instant::now() >= deadline {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "external process timed out",
        ));
    }
    Ok(())
}

#[cfg(windows)]
struct JobObject(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl JobObject {
    fn new(child: &Child) -> io::Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Self(handle);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        } == 0
            || unsafe { AssignProcessToJobObject(handle, child.as_raw_handle().cast()) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }
}
#[cfg(windows)]
impl Drop for JobObject {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

struct RunningChild(Child);
impl Drop for RunningChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Captured {
    pub status: ExitStatus,
    pub stdout: NamedTempFile,
    pub stderr: NamedTempFile,
}

fn emit_lines(
    reader: &mut std::fs::File,
    pending: &mut Vec<u8>,
    callback: &mut dyn FnMut(&str),
    final_read: bool,
) -> io::Result<()> {
    let mut buf = [0u8; 8192];
    for _ in 0..if final_read { usize::MAX } else { 64 } {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                if !pending.is_empty() {
                    callback(&String::from_utf8_lossy(pending));
                    pending.clear();
                }
            } else if pending.len() < 65536 {
                pending.push(b);
            }
        }
    }
    if final_read && !pending.is_empty() {
        callback(&String::from_utf8_lossy(pending));
        pending.clear();
    }
    Ok(())
}

type Progress<'a> = Option<&'a mut dyn FnMut(bool, &str)>;

pub fn capture(
    cmd: &mut Command,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    max_stdout: u64,
    mut progress: Progress<'_>,
) -> io::Result<Captured> {
    let deadline = Instant::now() + timeout;
    let _permit = loop {
        check(deadline, cancel)?;
        {
            let mut active = ACTIVE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *active < MAX_PROCESSES {
                *active += 1;
                break Permit;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let stdout = capture_tempfile()?;
    let stderr = capture_tempfile()?;
    let mut out_reader = stdout.reopen()?;
    let mut err_reader = stderr.reopen()?;
    cmd.stdin(Stdio::null())
        .stdout(stdout.reopen()?)
        .stderr(stderr.reopen()?);
    let mut child = RunningChild(cmd.spawn()?);
    #[cfg(windows)]
    let job = match JobObject::new(&child.0) {
        Ok(job) => Some(job),
        Err(_) if child.0.try_wait()?.is_some() => None,
        Err(e) => return Err(e),
    };
    let (mut out_line, mut err_line) = (Vec::new(), Vec::new());
    let status = loop {
        check(deadline, cancel)?;
        if stdout.as_file().metadata()?.len() > max_stdout
            || stderr.as_file().metadata()?.len() > MAX_STDERR
        {
            return Err(io::Error::other("external process output exceeded limit"));
        }
        if let Some(cb) = progress.as_deref_mut() {
            emit_lines(
                &mut out_reader,
                &mut out_line,
                &mut |line| cb(false, line),
                false,
            )?;
            emit_lines(
                &mut err_reader,
                &mut err_line,
                &mut |line| cb(true, line),
                false,
            )?;
        }
        if let Some(status) = child.0.try_wait()? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    #[cfg(windows)]
    drop(job);
    if stdout.as_file().metadata()?.len() > max_stdout
        || stderr.as_file().metadata()?.len() > MAX_STDERR
    {
        return Err(io::Error::other("external process output exceeded limit"));
    }
    if let Some(cb) = progress {
        emit_lines(
            &mut out_reader,
            &mut out_line,
            &mut |line| cb(false, line),
            true,
        )?;
        emit_lines(
            &mut err_reader,
            &mut err_line,
            &mut |line| cb(true, line),
            true,
        )?;
    }
    Ok(Captured {
        status,
        stdout,
        stderr,
    })
}

pub fn output(
    cmd: &mut Command,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    max_stdout: u64,
) -> io::Result<Output> {
    let captured = capture(cmd, timeout, cancel, max_stdout, None)?;
    Ok(Output {
        status: captured.status,
        stdout: std::fs::read(captured.stdout.path())?,
        stderr: std::fs::read(captured.stderr.path())?,
    })
}

pub trait BoundedCommand {
    fn bounded_output(&mut self, seconds: u64) -> io::Result<Output>;
}
impl BoundedCommand for Command {
    fn bounded_output(&mut self, seconds: u64) -> io::Result<Output> {
        output(self, Duration::from_secs(seconds), None, 64 * 1024 * 1024)
    }
}

#[cfg(test)]
#[test]
fn regression_silent_child_is_terminated_on_deadline() {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("powershell.exe");
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Sleep -Seconds 3",
        ]);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("sleep");
        c.arg("3");
        c
    };
    let start = std::time::Instant::now();
    let result = output(&mut cmd, Duration::from_millis(150), None, 1024);
    assert!(result.is_err(), "hung process should time out");
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[cfg(test)]
#[test]
fn regression_subprocess_output_cap_and_cancellation() {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("powershell.exe");
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::WriteLine('x' * 4096)",
        ]);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", "printf '%4096s' x"]);
        c
    };
    assert!(output(&mut cmd, Duration::from_secs(5), None, 128).is_err());
    let cancelled = AtomicBool::new(true);
    assert_eq!(
        output(&mut cmd, Duration::from_secs(5), Some(&cancelled), 8192)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
}

#[cfg(all(test, windows))]
#[test]
fn regression_cancellation_terminates_descendant_process() {
    let dir = tempfile::tempdir().unwrap();
    let started = dir.path().join("started");
    let escaped = dir.path().join("escaped");
    let script = dir.path().join("child.ps1");
    std::fs::write(&script, format!(
        "Set-Content -LiteralPath '{}' -Value started; Start-Sleep -Seconds 2; Set-Content -LiteralPath '{}' -Value escaped",
        started.display(), escaped.display()
    )).unwrap();
    let parent = format!(
        "Start-Process powershell.exe -WindowStyle Hidden -ArgumentList '-NoProfile -ExecutionPolicy Bypass -File \"{}\"'; Start-Sleep -Seconds 30",
        script.display()
    );
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &parent]);
    let cancelled = AtomicBool::new(false);
    std::thread::scope(|s| {
        let c = &cancelled;
        let started = &started;
        s.spawn(move || {
            let until = Instant::now() + Duration::from_secs(8);
            while !started.exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            c.store(true, Ordering::Relaxed);
        });
        let result = output(&mut cmd, Duration::from_secs(10), Some(&cancelled), 1024);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    });
    assert!(
        started.exists(),
        "descendant actually started before cancellation"
    );
    std::thread::sleep(Duration::from_millis(2300));
    assert!(!escaped.exists(), "descendant survived cancellation");
}
