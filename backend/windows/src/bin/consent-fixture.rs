#[cfg(windows)]
fn main() {
    if let Err(e) = qualification::run() {
        eprintln!("Local consent qualification failed: {e}");
        std::process::exit(1)
    }
}
#[cfg(not(windows))]
fn main() {
    std::process::exit(2)
}
#[cfg(windows)]
mod qualification {
    use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
    use serde_json::{Value, json};
    use std::{
        io::{self, BufRead, Write},
        process::{Child, ChildStdin, Command, Stdio},
        ptr::null_mut,
        sync::mpsc,
        thread,
        time::{Duration, Instant, SystemTime},
    };
    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
    struct Prompt {
        child: Child,
        input: ChildStdin,
        lines: mpsc::Receiver<String>,
    }
    impl Drop for Prompt {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
    impl Prompt {
        fn start(origin: &str) -> Result<Self> {
            let exe =
                homelab_windows::installation::package_file("mira-computer-consent.exe")?;
            let mut child = Command::new(exe)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let stdout = child.stdout.take().ok_or("Missing stdout")?;
            let input = child.stdin.take().ok_or("Missing stdin")?;
            let (tx, lines) = mpsc::channel();
            thread::spawn(move || {
                for line in io::BufReader::new(stdout)
                    .lines()
                    .map_while(std::result::Result::ok)
                {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            });
            let mut prompt = Self {
                child,
                input,
                lines,
            };
            let now: DateTime<Utc> = SystemTime::now().into();
            let deadline = |secs| {
                (now + TimeDelta::seconds(secs))
                    .to_rfc3339_opts(SecondsFormat::Millis, true)
            };
            let params = json!({"id":uuid::Uuid::new_v4(),"runId":uuid::Uuid::new_v4(),"origin":origin,"scope":"window","mode":"view","keepOpen":false,"consentExpiresAt":deadline(50),"expiresAt":deadline(180)});
            prompt.send(&json!({"id":1,"method":"initialize","params":params}))?;
            Ok(prompt)
        }
        fn send(&mut self, v: &Value) -> Result<()> {
            writeln!(&mut self.input, "{v}")?;
            self.input.flush()?;
            Ok(())
        }
        fn message(&self) -> Result<Value> {
            Ok(serde_json::from_str(
                &self.lines.recv_timeout(Duration::from_secs(12))?,
            )?)
        }
        fn initialized(&self) -> Result<()> {
            if self.message()? != json!({"id":1,"result":{"protocol":1}}) {
                return Err("Initialization failed".into());
            }
            Ok(())
        }
        fn retired(&mut self) -> Result<()> {
            if self.message()? != json!({"method":"consent/stopped","params":{}}) {
                return Err("Unexpected consent or ready event".into());
            }
            self.wait()?;
            if self.lines.try_iter().any(|s| !s.is_empty()) {
                return Err("Access continued after stop".into());
            }
            Ok(())
        }
        fn wait(&mut self) -> Result<std::process::ExitStatus> {
            let start = Instant::now();
            loop {
                if let Some(status) = self.child.try_wait()? {
                    return Ok(status);
                }
                if start.elapsed() > Duration::from_secs(6) {
                    return Err("Prompt did not terminate".into());
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        fn find(&self) -> Result<HWND> {
            let class: Vec<_> = "HomelabMiraComputerConsent"
                .encode_utf16()
                .chain([0])
                .collect();
            let mut previous = null_mut();
            loop {
                let window = unsafe {
                    FindWindowExW(null_mut(), previous, class.as_ptr(), std::ptr::null())
                };
                let mut pid = 0;
                if window.is_null() {
                    return Err("Visible local consent surface missing".into());
                }
                if unsafe { GetWindowThreadProcessId(window, &mut pid) } != 0
                    && pid == self.child.id()
                    && unsafe { IsWindowVisible(window) } != 0
                {
                    return Ok(window);
                }
                previous = window;
            }
        }
    }
    pub fn run() -> Result<()> {
        // Only close the prompt created by this test. Never choose or approve a window.
        let mut p = Prompt::start("http://example.invalid")?;
        if p.wait()?.success() || p.lines.try_iter().any(|s| !s.is_empty()) {
            return Err("Non-HTTPS request accepted".into());
        }
        let mut p = Prompt::start("https://example.invalid")?;
        p.initialized()?;
        let hwnd = p.find()?;
        if unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } == 0 {
            return Err("Could not decline own prompt".into());
        }
        p.retired()?;
        let mut p = Prompt::start("https://example.invalid")?;
        p.initialized()?;
        p.send(&json!({"id":2,"method":"check","params":{}}))?;
        p.retired()?;
        println!(
            "Local consent passed invalid-origin, visible-window close, and check-before-approval checks."
        );
        Ok(())
    }
}
