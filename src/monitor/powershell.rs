//! Runs external commands (PowerShell, powercfg) with a timeout and without
//! opening a console window.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Default timeout for a single external query.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Runs a PowerShell script and returns its standard output, or `None` if
/// PowerShell is unavailable, fails, or does not finish in time.
pub fn run_powershell(script: &str, timeout: Duration) -> Option<String> {
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    run(cmd, timeout)
}

/// Runs a command and returns its standard output if it exits successfully
/// within `timeout`. The child is killed on timeout.
pub fn run(mut cmd: Command, timeout: Duration) -> Option<String> {
    hide_window(&mut cmd);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    // Read stdout on a separate thread so a full pipe cannot block the child.
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let output = reader.join().ok()?;
    if status?.success() {
        Some(String::from_utf8_lossy(&output).into_owned())
    } else {
        None
    }
}

#[cfg(windows)]
fn hide_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_window(_cmd: &mut Command) {}
