use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand};
use serde::Serialize;
use sowl_core::config::ready_addr_from_config_bytes;
use sowl_core::error::SowlError;
use sowl_core::protocol::{ControlRequest, ControlResponse, CoreStatus};

use crate::control::{is_connection_absent, send_request, socket_reachable, wait_server_ready};
use crate::layout::Layout;
use crate::process::{is_lock_file_held, run_config_check};
use crate::supervisor::Supervisor;
use crate::update_ops::{ApplyOptions, apply_update, check_latest, rollback_update};

#[derive(Parser, Debug)]
#[command(
    name = "sowl",
    version,
    about = "Sowl sing-box transparent proxy supervisor"
)]
pub struct Cli {
    #[arg(long, global = true, default_value = "/data/adb/sowl")]
    pub data_dir: PathBuf,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    Status,
    Start {
        #[arg(long, default_value_t = 30)]
        timeout: u64,
        #[arg(long)]
        ready_addr: Option<String>,
    },
    Stop,
    Restart {
        #[arg(long, default_value_t = 30)]
        timeout: u64,
        #[arg(long)]
        ready_addr: Option<String>,
    },
    Logs {
        #[arg(long, default_value_t = 65536)]
        tail_bytes: u64,
    },
    Install {
        #[arg(long)]
        template: Option<PathBuf>,
    },
    Update {
        #[command(subcommand)]
        sub: UpdateCmd,
    },
    #[command(hide = true)]
    Supervise,
    #[command(hide = true)]
    BootStart {
        #[arg(long, default_value_t = 1000)]
        interval_ms: u64,
        #[arg(long, hide = true)]
        token: Option<String>,
        #[arg(long, hide = true)]
        worker: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum UpdateCmd {
    Version,
    Check {
        #[arg(
            long,
            default_value = "https://github.com/SagerNet/sing-box/releases/latest"
        )]
        latest_url: String,
    },
    Apply {
        #[arg(long)]
        version: String,
        #[arg(
            long,
            default_value = "https://github.com/SagerNet/sing-box/releases/download"
        )]
        download_base: String,
        #[arg(long)]
        arch: Option<String>,
    },
    Rollback,
}

#[derive(Serialize)]
struct LogsReport {
    content: String,
    truncated: bool,
}

#[derive(Serialize)]
struct InstallReport {
    installed: bool,
    config_created: bool,
}

#[derive(Serialize)]
struct VersionReport {
    version: Option<String>,
}

pub fn entry() -> i32 {
    let cli = Cli::parse();
    run_cli(cli, &mut io::stdout(), &mut io::stderr())
}

pub fn run_cli(cli: Cli, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let layout = Layout::new(&cli.data_dir);
    match cli.command {
        Commands::Status => match query_status_strict(&layout) {
            Ok(Some(status)) => write_json_stdout(out, &status),
            Ok(None) => write_json_stdout(out, &CoreStatus::Stopped),
            Err(e) => fail_stderr(err, &e),
        },
        Commands::Stop => {
            crate::boot::cancel_wait(&layout);
            match stop_supervisor_and_wait(&layout) {
                Ok(()) => write_json_stdout(out, &CoreStatus::Stopped),
                Err(e) => fail_stderr(err, &e),
            }
        }
        Commands::Start {
            timeout,
            ready_addr,
        } => {
            crate::boot::cancel_wait(&layout);
            if let Err(e) = preflight_start(&layout) {
                return fail_stderr(err, &e);
            }
            let addr = resolve_ready_addr(&layout, ready_addr);
            match start_flow_with_ready(&layout, timeout, &addr, false) {
                Ok(status) => write_json_stdout(out, &status),
                Err(e) => fail_stderr(err, &e),
            }
        }
        Commands::Restart {
            timeout,
            ready_addr,
        } => {
            crate::boot::cancel_wait(&layout);
            if let Err(e) = preflight_start(&layout) {
                return fail_stderr(err, &e);
            }
            let addr = resolve_ready_addr(&layout, ready_addr);
            match start_flow_with_ready(&layout, timeout, &addr, true) {
                Ok(status) => write_json_stdout(out, &status),
                Err(e) => fail_stderr(err, &e),
            }
        }
        Commands::Logs { tail_bytes } => {
            let path = if layout.startup_log().exists() {
                layout.startup_log()
            } else {
                layout.previous_startup_log()
            };
            match read_tail_log(&path, tail_bytes) {
                Ok((content, truncated)) => {
                    write_json_stdout(out, &LogsReport { content, truncated })
                }
                Err(e) => fail_stderr(err, &e),
            }
        }
        Commands::Install { template } => match run_install(&layout, template) {
            Ok(created) => write_json_stdout(
                out,
                &InstallReport {
                    installed: true,
                    config_created: created,
                },
            ),
            Err(e) => fail_stderr(err, &e),
        },
        Commands::Update { sub } => match sub {
            UpdateCmd::Version => write_json_stdout(
                out,
                &VersionReport {
                    version: crate::process::binary_version(&layout.core_bin()),
                },
            ),
            UpdateCmd::Check { latest_url } => {
                finish_stream_result(check_latest(&layout, &latest_url, out), err)
            }
            UpdateCmd::Apply {
                version,
                download_base,
                arch,
            } => {
                let starter = |l: &Layout| start_flow(l);
                finish_stream_result(
                    apply_update(
                        &layout,
                        &ApplyOptions {
                            version: &version,
                            download_base: &download_base,
                            arch: arch.as_deref(),
                        },
                        &starter,
                        out,
                    ),
                    err,
                )
            }
            UpdateCmd::Rollback => {
                let starter = |l: &Layout| start_flow(l);
                finish_stream_result(rollback_update(&layout, &starter, out), err)
            }
        },
        Commands::Supervise => Supervisor::run(layout),
        Commands::BootStart {
            interval_ms,
            token,
            worker,
        } => crate::boot::run_boot_start(&layout, interval_ms, worker, token),
    }
}

fn finish_stream_result(
    res: Result<(), crate::update_ops::UpdateFailure>,
    err_out: &mut dyn Write,
) -> i32 {
    match res {
        Ok(()) => 0,
        Err(f) if f.streamed => 1,
        Err(f) => fail_stderr(err_out, &f.error),
    }
}

fn write_json_stdout<T: Serialize>(out: &mut dyn Write, value: &T) -> i32 {
    match serde_json::to_string(value) {
        Ok(mut s) => {
            s.push('\n');
            if out
                .write_all(s.as_bytes())
                .and_then(|()| out.flush())
                .is_ok()
            {
                0
            } else {
                1
            }
        }
        Err(_) => 1,
    }
}

fn fail_stderr(err_out: &mut dyn Write, e: &SowlError) -> i32 {
    let mut line = e.to_json_line();
    line.push('\n');
    let _ = err_out
        .write_all(line.as_bytes())
        .and_then(|()| err_out.flush());
    1
}

fn resolve_ready_addr(layout: &Layout, explicit: Option<String>) -> String {
    if let Some(a) = explicit
        && !a.trim().is_empty()
    {
        return a;
    }
    match fs::read(layout.config_file()) {
        Ok(bytes) => ready_addr_from_config_bytes(&bytes),
        Err(_) => sowl_core::config::DEFAULT_READY_ADDR.to_string(),
    }
}

/// Returns `Ok(None)` only when no supervisor socket is listening (absent/refused);
/// timeouts and protocol errors are surfaced as errors.
pub fn query_status_strict(layout: &Layout) -> Result<Option<CoreStatus>, SowlError> {
    match send_request(
        &layout.control_socket(),
        &ControlRequest::Status,
        Duration::from_secs(2),
    ) {
        Ok(resp) => {
            if resp.ok {
                resp.status
                    .map(Some)
                    .ok_or_else(|| SowlError::new("control_error", "missing status"))
            } else {
                let code = resp
                    .error
                    .as_ref()
                    .map(|e| e.code.as_str())
                    .unwrap_or("control_error");
                Err(SowlError::new(code, "supervisor status request failed"))
            }
        }
        Err(e) if is_connection_absent(&e) => Ok(None),
        Err(_) => Err(SowlError::new(
            "control_timeout",
            "supervisor status request timed out",
        )),
    }
}

pub fn query_status(layout: &Layout) -> Result<CoreStatus, SowlError> {
    query_status_strict(layout).map(|opt| opt.unwrap_or(CoreStatus::Stopped))
}

pub fn stop_supervisor_and_wait(layout: &Layout) -> Result<(), SowlError> {
    let sock = layout.control_socket();
    if !socket_reachable(&sock) && !is_lock_file_held(&layout.supervisor_lock_file()) {
        return Ok(());
    }
    match send_request(&sock, &ControlRequest::Stop, Duration::from_secs(15)) {
        Ok(resp) if resp.ok => {}
        Ok(_) => return Err(SowlError::new("stop_failed", "failed to stop supervisor")),
        Err(e) if is_connection_absent(&e) => {
            if !is_lock_file_held(&layout.supervisor_lock_file()) {
                return Ok(());
            }
        }
        Err(_) => return Err(SowlError::new("stop_failed", "failed to stop supervisor")),
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !is_lock_file_held(&layout.supervisor_lock_file()) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(SowlError::new("stop_failed", "failed to stop supervisor"))
}

fn config_is_readable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    File::open(path).is_ok()
}

fn preflight_start(layout: &Layout) -> Result<(), SowlError> {
    if !layout.core_bin().is_file() {
        return Err(SowlError::core_missing());
    }
    if !config_is_readable_file(&layout.config_file()) {
        return Err(SowlError::config_missing());
    }
    fs::create_dir_all(layout.run_dir())
        .map_err(|_| SowlError::new("run_dir_unavailable", "failed to prepare run directory"))?;
    let check_log = layout.run_dir().join(".startup-check.log");
    let _ = fs::remove_file(&check_log);
    let check = run_config_check(
        &layout.core_bin(),
        &layout.data_dir,
        &layout.config_file(),
        Some(&check_log),
    );
    let output = fs::read(&check_log).unwrap_or_default();
    let _ = fs::remove_file(&check_log);
    if let Err(e) = check {
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(layout.startup_log())
        {
            if output.is_empty() {
                let _ = writeln!(file, "ERROR sowl: {}: {}", e.code, e.message);
            } else {
                let _ = file.write_all(&output);
            }
        }
        return Err(e);
    }
    Ok(())
}

fn spawn_supervisor_process(layout: &Layout) -> Result<(), SowlError> {
    fs::create_dir_all(layout.run_dir())
        .map_err(|_| SowlError::new("run_dir_unavailable", "failed to prepare run directory"))?;
    let exe = std::env::current_exe()
        .map_err(|_| SowlError::new("self_path_failed", "cannot locate sowl executable"))?;
    let log1: File = OpenOptions::new()
        .create(true)
        .append(true)
        .open(layout.supervisor_log())
        .map_err(|_| SowlError::new("log_unwritable", "supervisor log is not writable"))?;
    let log2 = log1
        .try_clone()
        .map_err(|_| SowlError::new("log_unwritable", "supervisor log is not writable"))?;
    Command::new(exe)
        .arg("supervise")
        .arg("--data-dir")
        .arg(&layout.data_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log1))
        .stderr(Stdio::from(log2))
        .spawn()
        .map_err(|_| SowlError::new("supervisor_spawn_failed", "failed to spawn supervisor"))?;
    Ok(())
}

pub fn start_flow(layout: &Layout) -> Result<CoreStatus, SowlError> {
    preflight_start(layout)?;
    let addr = resolve_ready_addr(layout, None);
    start_flow_with_ready(layout, 30, &addr, true)
}

fn start_flow_with_ready(
    layout: &Layout,
    timeout_secs: u64,
    ready_addr: &str,
    prefer_restart: bool,
) -> Result<CoreStatus, SowlError> {
    let sock = layout.control_socket();
    if !is_lock_file_held(&layout.supervisor_lock_file()) {
        spawn_supervisor_process(layout)?;
    }
    if !wait_server_ready(&sock, Duration::from_secs(10)) {
        return Err(SowlError::new(
            "control_timeout",
            "supervisor socket did not appear in time",
        ));
    }
    let req = if prefer_restart {
        ControlRequest::Restart {
            timeout_secs,
            ready_addr: ready_addr.to_string(),
        }
    } else {
        ControlRequest::Start {
            timeout_secs,
            ready_addr: ready_addr.to_string(),
        }
    };
    let resp = send_request(
        &sock,
        &req,
        Duration::from_secs(timeout_secs.saturating_add(20)),
    )
    .map_err(|e| {
        if is_connection_absent(&e) {
            SowlError::new("control_unreachable", "supervisor socket is unreachable")
        } else {
            SowlError::new("control_timeout", "supervisor did not respond to start")
        }
    })?;
    interpret_control_response(resp)
}

fn interpret_control_response(resp: ControlResponse) -> Result<CoreStatus, SowlError> {
    if resp.ok
        && let Some(st) = resp.status
    {
        return Ok(st);
    }
    match resp.error {
        Some(detail) => Err(SowlError::new(detail.code, detail.message)),
        None => Err(SowlError::new(
            "start_failed",
            "start failed without detail",
        )),
    }
}

pub fn read_tail_log(path: &Path, tail_bytes: u64) -> Result<(String, bool), SowlError> {
    let mut file = File::open(path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            SowlError::log_missing()
        } else {
            SowlError::new("log_unreadable", "failed to read startup log")
        }
    })?;
    let len = file
        .metadata()
        .map_err(|_| SowlError::new("log_unreadable", "failed to read startup log"))?
        .len();
    let truncated = len > tail_bytes;
    if tail_bytes == 0 {
        return Ok((String::new(), truncated));
    }
    if truncated {
        let offset = i64::try_from(tail_bytes)
            .map_err(|_| SowlError::new("log_unreadable", "invalid tail size"))?;
        file.seek(SeekFrom::End(-offset))
            .map_err(|_| SowlError::new("log_unreadable", "failed to seek startup log"))?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|_| SowlError::new("log_unreadable", "failed to read startup log"))?;
    Ok((String::from_utf8_lossy(&bytes).into_owned(), truncated))
}

pub fn run_install(layout: &Layout, template: Option<PathBuf>) -> Result<bool, SowlError> {
    for dir in [layout.data_dir.clone(), layout.bin_dir(), layout.run_dir()] {
        fs::create_dir_all(&dir).map_err(|_| {
            SowlError::new("install_dir_failed", "failed to create data directories")
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).map_err(|_| {
                SowlError::new(
                    "install_dir_failed",
                    "failed to set data directory permissions",
                )
            })?;
        }
    }
    let config_path = layout.config_file();
    if config_path.is_file() {
        return Ok(false);
    }
    if config_path.exists() {
        return Err(SowlError::new(
            "install_config_failed",
            "config path exists and is not a file",
        ));
    }
    let template_path = match template {
        Some(p) => p,
        None => default_template_path()?,
    };
    if !template_path.is_file() {
        return Err(SowlError::template_missing());
    }
    let tmp = layout.data_dir.join(".config.json.tmp");
    fs::copy(&template_path, &tmp).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            SowlError::template_missing()
        } else {
            SowlError::new("install_config_failed", "failed to write default config")
        }
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o644)).map_err(|_| {
            SowlError::new("install_config_failed", "failed to set config permissions")
        })?;
    }
    fs::rename(&tmp, &config_path)
        .map_err(|_| SowlError::new("install_config_failed", "failed to install default config"))?;
    Ok(true)
}

fn default_template_path() -> Result<PathBuf, SowlError> {
    let exe = std::env::current_exe()
        .map_err(|_| SowlError::new("self_path_failed", "cannot locate sowl executable"))?;
    let bin_dir = exe
        .parent()
        .ok_or_else(|| SowlError::new("self_path_failed", "cannot locate bin directory"))?;
    Ok(bin_dir.join("..").join("config.json"))
}
