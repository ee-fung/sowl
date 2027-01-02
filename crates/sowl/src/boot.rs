use std::fs::{self, File, OpenOptions};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::app::start_flow;
use crate::layout::Layout;
use crate::process::try_acquire_exclusive_lock;

fn token_path(layout: &Layout) -> PathBuf {
    layout.run_dir().join("boot-wait.token")
}

fn wait_lock_path(layout: &Layout) -> PathBuf {
    layout.run_dir().join("boot-wait.lock")
}

fn gate_lock_path(layout: &Layout) -> PathBuf {
    layout.run_dir().join("boot-wait.gate.lock")
}

fn line_has_validated_agent(line: &str) -> bool {
    if !line.contains("NetworkAgentInfo{") {
        return false;
    }
    if let Some((_, rest)) = line
        .split_once("isUsable=")
        .or_else(|| line.split_once("isUsable:"))
    {
        let value: String = rest
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        if value != "true" {
            return false;
        }
    }
    let Some((_, after)) = line.split_once("Capabilities:") else {
        return false;
    };
    let Some(caps) = after.split_whitespace().next() else {
        return false;
    };
    let mut validated = false;
    let mut internet = false;
    for cap in caps.split('&') {
        let cap = cap.trim_end_matches(|c: char| !c.is_ascii_uppercase() && c != '_');
        if cap == "VALIDATED" {
            validated = true;
        } else if cap == "INTERNET" {
            internet = true;
        }
    }
    validated && internet
}

fn has_validated_network(text: &str) -> bool {
    text.lines().any(line_has_validated_agent)
}

fn tool_output(program: &str, args: &[&str]) -> Option<String> {
    let abs = format!("/system/bin/{program}");
    let bin = if Path::new(&abs).exists() {
        abs
    } else {
        program.to_string()
    };
    let out = Command::new(bin).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn network_ready() -> bool {
    let booted = tool_output("getprop", &["sys.boot_completed"])
        .map(|s| s.trim() == "1")
        .unwrap_or(false);
    if !booted {
        return false;
    }
    tool_output("dumpsys", &["connectivity"])
        .map(|s| has_validated_network(&s))
        .unwrap_or(false)
}

fn new_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}", std::process::id())
}

fn token_matches(path: &Path, token: &str) -> bool {
    fs::read_to_string(path)
        .map(|s| s.trim() == token)
        .unwrap_or(false)
}

fn remove_own_token(path: &Path, token: &str) {
    if token_matches(path, token) {
        let _ = fs::remove_file(path);
    }
}

fn open_lock(path: &Path) -> Option<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .ok()
}

fn acquire_gate(layout: &Layout) -> Option<File> {
    let file = open_lock(&gate_lock_path(layout))?;
    fs2::FileExt::lock_exclusive(&file).ok()?;
    Some(file)
}

/// Invalidates any pending boot waiter and waits out an in-flight boot start.
pub fn cancel_wait(layout: &Layout) {
    let Some(_gate) = acquire_gate(layout) else {
        return;
    };
    let _ = fs::remove_file(token_path(layout));
}

pub fn run_boot_start(
    layout: &Layout,
    interval_ms: u64,
    worker: bool,
    token: Option<String>,
) -> i32 {
    if worker {
        return run_worker(layout, interval_ms, token);
    }
    if fs::create_dir_all(layout.run_dir()).is_err() {
        eprintln!("sowl boot-start: cannot create run dir");
        return 1;
    }
    let Some(_gate) = acquire_gate(layout) else {
        return 1;
    };
    let probe = match try_acquire_exclusive_lock(&wait_lock_path(layout)) {
        Ok(Some(file)) => file,
        Ok(None) => return 0,
        Err(_) => return 1,
    };

    let token = new_token();
    let path = token_path(layout);
    if fs::write(&path, &token).is_err() {
        return 1;
    }

    let log = match OpenOptions::new()
        .create(true)
        .append(true)
        .open(layout.run_dir().join("boot-wait.log"))
    {
        Ok(f) => f,
        Err(e) => {
            eprintln!("sowl boot-start: cannot open log: {e}");
            remove_own_token(&path, &token);
            return 1;
        }
    };
    let log_err = match log.try_clone() {
        Ok(f) => f,
        Err(_) => {
            remove_own_token(&path, &token);
            return 1;
        }
    };
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("sowl boot-start: cannot locate executable: {e}");
            remove_own_token(&path, &token);
            return 1;
        }
    };
    let mut cmd = Command::new(exe);
    cmd.arg("--data-dir")
        .arg(&layout.data_dir)
        .arg("boot-start")
        .arg("--worker")
        .arg("--token")
        .arg(&token)
        .arg("--interval-ms")
        .arg(interval_ms.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err));
    unsafe {
        cmd.pre_exec(|| {
            let _ = rustix::process::setsid();
            Ok(())
        });
    }
    let result = cmd.spawn();
    drop(probe);
    match result {
        Ok(_) => 0,
        Err(e) => {
            eprintln!("sowl boot-start: failed to spawn waiter: {e}");
            remove_own_token(&path, &token);
            1
        }
    }
}

fn run_worker(layout: &Layout, interval_ms: u64, token: Option<String>) -> i32 {
    if fs::create_dir_all(layout.run_dir()).is_err() {
        return 1;
    }
    let Ok(wait_file) = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(wait_lock_path(layout))
    else {
        return 1;
    };
    let locked = if token.is_some() {
        fs2::FileExt::lock_exclusive(&wait_file).is_ok()
    } else {
        fs2::FileExt::try_lock_exclusive(&wait_file).is_ok()
    };
    if !locked {
        return 0;
    }

    let path = token_path(layout);
    let token = match token {
        Some(t) => t,
        None => {
            let t = new_token();
            if fs::write(&path, &t).is_err() {
                return 1;
            }
            t
        }
    };
    if !token_matches(&path, &token) {
        drop(wait_file);
        return 0;
    }

    let poll = Duration::from_millis(interval_ms.clamp(20, 10_000));
    let code = loop {
        if !token_matches(&path, &token) {
            eprintln!("sowl boot-wait: cancelled by newer lifecycle action");
            break 0;
        }
        if network_ready() {
            let Some(_gate) = acquire_gate(layout) else {
                break 1;
            };
            if !token_matches(&path, &token) {
                break 0;
            }
            let result = start_flow(layout);
            remove_own_token(&path, &token);
            match result {
                Ok(_) => {
                    eprintln!("sowl boot-wait: network ready, core started");
                    break 0;
                }
                Err(e) => {
                    eprintln!("sowl boot-wait: core start failed: {}", e.message);
                    break 1;
                }
            }
        }
        thread::sleep(poll);
    };

    remove_own_token(&path, &token);
    drop(wait_file);
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validated_agent_matches_exact_capabilities_and_usability() {
        let current = "  NetworkAgentInfo{ni{WIFI CONNECTED} Score: 60} isUsable: true Capabilities: NOT_METERED&INTERNET&NOT_RESTRICTED&TRUSTED&NOT_VPN&VALIDATED&NOT_ROAMING LinkUpBandwidth>=12000Kbps";
        let legacy =
            "  NetworkAgentInfo{ni{WIFI CONNECTED}} Capabilities: INTERNET&TRUSTED&VALIDATED";
        let ever_only = "  NetworkAgentInfo{ni{WIFI CONNECTED}} isUsable=true Capabilities: INTERNET&EVER_VALIDATED&TRUSTED";
        let unvalidated =
            "  NetworkAgentInfo{ni{MOBILE CONNECTED}} isUsable=true Capabilities: INTERNET&TRUSTED";
        let unusable = "  NetworkAgentInfo{ni{WIFI CONNECTED}} isUsable: false Capabilities: INTERNET&VALIDATED&TRUSTED";
        let request_only = "  Requests: [NetworkRequest [ INTERNET&VALIDATED ]]";
        let caps_in_request_line = "  NetworkRequest Capabilities: INTERNET&VALIDATED";

        assert!(has_validated_network(current));
        assert!(has_validated_network(legacy));
        assert!(!has_validated_network(ever_only));
        assert!(!has_validated_network(unvalidated));
        assert!(!has_validated_network(unusable));
        assert!(!has_validated_network(request_only));
        assert!(!has_validated_network(caps_in_request_line));
        assert!(has_validated_network(&format!(
            "{unvalidated}\n{request_only}\n{current}\n"
        )));
    }

    #[test]
    fn cancel_wait_removes_pending_token() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let layout = Layout::new(tmp.path());
        fs::create_dir_all(layout.run_dir()).expect("run dir");
        fs::write(token_path(&layout), "123-456").expect("write token");
        cancel_wait(&layout);
        assert!(!token_path(&layout).exists());
    }
}
