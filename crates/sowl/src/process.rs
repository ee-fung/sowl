use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use sowl_core::error::SowlError;
use sowl_core::version::parse_binary_version;

pub fn run_config_check(
    core: &Path,
    data_dir: &Path,
    config: &Path,
    log_path: Option<&Path>,
) -> Result<(), SowlError> {
    let mut cmd = Command::new(core);
    cmd.arg("check")
        .arg("--disable-color")
        .arg("-D")
        .arg(data_dir)
        .arg("-c")
        .arg(config)
        .stdin(Stdio::null());

    match log_path {
        Some(path) => {
            let f1 = OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .map_err(|_| SowlError::new("log_unwritable", "startup log is not writable"))?;
            let f2 = f1
                .try_clone()
                .map_err(|_| SowlError::new("log_unwritable", "startup log is not writable"))?;
            cmd.stdout(Stdio::from(f1)).stderr(Stdio::from(f2));
        }
        None => {
            // Silent so streamed commands keep stdout pure NDJSON and stderr empty.
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }

    match cmd.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err(SowlError::config_invalid()),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) =>
        {
            Err(SowlError::core_missing())
        }
        Err(_) => Err(SowlError::config_invalid()),
    }
}

pub fn binary_version(core: &Path) -> Option<String> {
    if !core.is_file() {
        return None;
    }
    let output = Command::new(core)
        .arg("version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_binary_version(&String::from_utf8_lossy(&output.stdout))
}

pub fn spawn_core(
    core: &Path,
    data_dir: &Path,
    config: &Path,
    startup_log: &Path,
    previous_log: &Path,
) -> Result<Child, SowlError> {
    let log_err = || SowlError::new("log_unwritable", "startup log is not writable");
    rotate_logs(startup_log, previous_log).map_err(|_| log_err())?;
    let f1: File = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(startup_log)
        .map_err(|_| log_err())?;
    let f2 = f1.try_clone().map_err(|_| log_err())?;
    let child = Command::new(core)
        .arg("run")
        .arg("--disable-color")
        .arg("-D")
        .arg(data_dir)
        .arg("-c")
        .arg(config)
        .stdin(Stdio::null())
        .stdout(Stdio::from(f1))
        .stderr(Stdio::from(f2))
        .spawn()
        .map_err(|e| {
            let err = if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) {
                SowlError::core_missing()
            } else {
                SowlError::new("process_spawn_failed", "failed to spawn sing-box process")
            };
            append_core_log_error(startup_log, &format!("{}: {} ({e})", err.code, err.message));
            err
        })?;
    Ok(child)
}

/// Records a failure in the latest log so it stays visible in `sowl logs` even
/// when no core process could start to produce output.
fn append_core_log_error(startup_log: &Path, message: &str) {
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(startup_log)
    {
        let _ = writeln!(file, "ERROR sowl: {message}");
    }
}

/// Moves the current log to the previous slot so every start attempt, including
/// failed ones, leaves a fresh current log and keeps only the two most recent.
fn rotate_logs(current: &Path, previous: &Path) -> io::Result<()> {
    match fs::rename(current, previous) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn graceful_stop_child(child: &mut Child, grace: Duration) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    if let Ok(raw_pid) = i32::try_from(child.id())
        && let Some(pid) = rustix::process::Pid::from_raw(raw_pid)
    {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
    }
    let deadline = Instant::now() + grace;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => {
                if Instant::now() >= deadline {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

pub fn is_lock_file_held(path: &Path) -> bool {
    match try_acquire_exclusive_lock(path) {
        Ok(Some(file)) => {
            drop(file);
            false
        }
        Ok(None) => true,
        Err(_) => false,
    }
}

pub fn try_acquire_exclusive_lock(path: &Path) -> io::Result<Option<File>> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    match fs2::FileExt::try_lock_exclusive(&file) {
        Ok(()) => Ok(Some(file)),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn copy_atomic(src: &Path, tmp: &Path, dst: &Path, mode: u32) -> io::Result<()> {
    fs::copy(src, tmp)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(tmp, fs::Permissions::from_mode(mode))?;
    }
    fs::rename(tmp, dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_spawn_rotates_logs_and_records_error() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let run_dir = tmp.path().join("run");
        fs::create_dir_all(&run_dir).expect("run dir");
        let current = run_dir.join("startup.log");
        let previous = run_dir.join("startup.log.1");
        fs::write(&current, "run 2\n").expect("write current");
        fs::write(&previous, "run 1\n").expect("write previous");

        let err = spawn_core(
            &tmp.path().join("bin/sing-box"),
            tmp.path(),
            &tmp.path().join("config.json"),
            &current,
            &previous,
        )
        .expect_err("missing core must fail");
        assert_eq!(err.code, "core_missing");
        let current_text = fs::read_to_string(&current).expect("current");
        assert!(
            current_text.contains("ERROR sowl: core_missing"),
            "{current_text}"
        );
        assert!(!current_text.contains("run 2"), "{current_text}");
        assert_eq!(fs::read_to_string(&previous).expect("previous"), "run 2\n");
        assert_eq!(fs::read_dir(&run_dir).expect("read run dir").count(), 2);
    }

    #[test]
    fn failed_spawn_records_error_when_no_log_exists() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let run_dir = tmp.path().join("run");
        fs::create_dir_all(&run_dir).expect("run dir");
        let current = run_dir.join("startup.log");
        let previous = run_dir.join("startup.log.1");

        let err = spawn_core(
            &tmp.path().join("bin/sing-box"),
            tmp.path(),
            &tmp.path().join("config.json"),
            &current,
            &previous,
        )
        .expect_err("missing core must fail");
        assert_eq!(err.code, "core_missing");
        let current_text = fs::read_to_string(&current).expect("current");
        assert!(
            current_text.contains("ERROR sowl: core_missing"),
            "{current_text}"
        );
        assert!(!previous.exists());
    }

    #[test]
    fn rotate_logs_keeps_current_and_previous_only() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let current = tmp.path().join("startup.log");
        let previous = tmp.path().join("startup.log.1");
        fs::write(&current, "run 2\n").expect("write current");
        fs::write(&previous, "run 1\n").expect("write previous");

        rotate_logs(&current, &previous).expect("rotate logs");

        assert!(!current.exists());
        assert_eq!(fs::read_to_string(&previous).expect("previous"), "run 2\n");
    }
}
