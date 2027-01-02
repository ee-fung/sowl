use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

fn sowl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_sowl")
}

fn run_sowl(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(sowl_bin())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("failed to run sowl binary");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn data_str(path: &Path) -> &str {
    path.to_str().expect("temp path utf8")
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("bind free port")
        .local_addr()
        .expect("local addr")
        .port()
}

fn write_executable(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().expect("parent dir")).expect("create parent");
    fs::write(path, content).expect("write fake binary");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod fake binary");
    }
}

fn fake_core_script(version: &str) -> String {
    format!(
        r#"#!/usr/bin/env python3
import json, os, signal, socket, sys, time

args = sys.argv[1:]
VERSION = "{version}"

def arg_val(flag):
    if flag in args:
        i = args.index(flag)
        if i + 1 < len(args):
            return args[i + 1]
    return None

if "version" in args and "run" not in args:
    print("sing-box version " + VERSION + " linux/android")
    sys.exit(0)

if "check" in args and "run" not in args:
    work = arg_val("-D")
    if work and os.path.exists(os.path.join(work, "run", "remove-core-on-check")):
        os.remove(os.path.join(work, "bin", "sing-box"))
        sys.exit(0)
    cfg = arg_val("-c")
    try:
        text = open(cfg, encoding="utf-8").read()
        json.loads(text)
        if "INVALID" in text:
            sys.exit(1)
    except Exception:
        sys.exit(1)
    sys.exit(0)

if "run" in args:
    cfg = arg_val("-c")
    work = arg_val("-D") or os.path.dirname(os.path.dirname(cfg))
    conf = json.load(open(cfg, encoding="utf-8"))
    port = 0
    for svc in conf.get("services", []):
        if svc.get("type") == "api":
            port = int(svc.get("listen_port", 0))
    counter_path = os.path.join(work, "run", "fake-runs")
    count = 0
    try:
        count = int(open(counter_path).read().strip())
    except Exception:
        count = 0
    count += 1
    with open(counter_path, "w") as f:
        f.write(str(count))
    max_runs_env = os.environ.get("FAKE_FAIL_FIRST_N_RUNS")
    fail_runs = int(max_runs_env) if max_runs_env else int(conf.get("fake_fail_first_n_runs", 0))
    if fail_runs and count <= fail_runs:
        sys.exit(7)
    sock = None
    if port:
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind(("127.0.0.1", port))
        sock.listen(8)
    print("sing-box started " + str(count), flush=True)
    stopping = [False]
    def handler(signum, frame):
        stopping[0] = True
    signal.signal(signal.SIGTERM, handler)
    signal.signal(signal.SIGINT, handler)
    while not stopping[0]:
        time.sleep(0.05)
    if sock is not None:
        sock.close()
    sys.exit(0)

sys.exit(2)
"#,
        version = version
    )
}

fn write_core_config(dir: &Path, port: u16, extra: &str) {
    fs::create_dir_all(dir.join("bin")).expect("mkdir bin");
    fs::create_dir_all(dir.join("run")).expect("mkdir run");
    let cfg = format!(
        "{{\"services\":[{{\"type\":\"api\",\"listen\":\"127.0.0.1\",\"listen_port\":{port}}}]{extra}}}"
    );
    fs::write(dir.join("config.json"), cfg).expect("write config");
}

fn is_port_open(port: u16) -> bool {
    TcpStream::connect_timeout(
        &format!("127.0.0.1:{port}").parse().expect("socket addr"),
        Duration::from_millis(200),
    )
    .is_ok()
}

type RouteReply = (u16, Vec<(String, String)>, Vec<u8>);
type RouterFn = dyn Fn(&str) -> RouteReply + Send + Sync;

struct HttpMock {
    addr: std::net::SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl HttpMock {
    fn start(router: Arc<RouterFn>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind http mock");
        listener.set_nonblocking(true).expect("nonblocking");
        let addr = listener.local_addr().expect("local addr");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let handle = thread::spawn(move || {
            while !stop_thread.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let router = router.clone();
                        thread::spawn(move || {
                            serve_one(&mut stream, &*router);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(20));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            stop,
            handle: Some(handle),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }
}

impl Drop for HttpMock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn serve_one(stream: &mut TcpStream, router: &RouterFn) {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    if reader.read_line(&mut first).unwrap_or(0) == 0 {
        return;
    }
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) if line == "\r\n" || line == "\n" => break,
            Ok(_) => {}
        }
    }
    let parts: Vec<&str> = first.split_whitespace().collect();
    let path = parts.get(1).copied().unwrap_or("/");
    let (code, headers, body) = router(path);
    let reason = match code {
        200 => "OK",
        302 => "Found",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let inner = reader.get_mut();
    let _ = inner.write_all(head.as_bytes());
    let _ = inner.write_all(&body);
    let _ = inner.flush();
}

fn make_tarball(inner_path: &str, binary: &[u8]) -> Vec<u8> {
    let mut tar_bytes = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar_bytes);
        let mut hdr = tar::Header::new_gnu();
        hdr.set_size(binary.len() as u64);
        hdr.set_mode(0o755);
        hdr.set_cksum();
        builder
            .append_data(&mut hdr, inner_path, binary)
            .expect("append tar entry");
        let mut h2 = tar::Header::new_gnu();
        h2.set_size(4);
        h2.set_mode(0o644);
        h2.set_cksum();
        builder
            .append_data(&mut h2, "sing-box-pkg/LICENSE", b"MIT\n" as &[u8])
            .expect("append license");
        builder.finish().expect("finish tar");
    }
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    enc.write_all(&tar_bytes).expect("gzip write");
    enc.finish().expect("gzip finish")
}

#[test]
fn install_preserves_existing_config_bytes() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    fs::create_dir_all(&data).expect("mkdir data");
    let existing = b"{\"my\":\"config\", \"keep\": 1}\n";
    fs::write(data.join("config.json"), existing).expect("write existing config");
    let template = tmp.path().join("template.json");
    fs::write(&template, b"{\"default\":true}").expect("write template");

    let (code, out, err) = run_sowl(&[
        "--data-dir",
        data_str(&data),
        "install",
        "--template",
        data_str(&template),
    ]);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out.trim(), "{\"installed\":true,\"config_created\":false}");
    assert_eq!(
        fs::read(data.join("config.json")).expect("read back config"),
        existing
    );

    let fresh = tmp.path().join("fresh");
    let (code2, out2, _) = run_sowl(&[
        "--data-dir",
        data_str(&fresh),
        "install",
        "--template",
        data_str(&template),
    ]);
    assert_eq!(code2, 0);
    assert_eq!(out2.trim(), "{\"installed\":true,\"config_created\":true}");
    assert_eq!(
        fs::read(fresh.join("config.json")).expect("read fresh config"),
        b"{\"default\":true}"
    );
}

#[test]
fn update_version_reads_fake_core() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    write_executable(
        &data.join("bin/sing-box"),
        "#!/bin/sh\necho 'sing-box version 1.14.3'\n",
    );
    let (code, out, err) = run_sowl(&["--data-dir", data_str(&data), "update", "version"]);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out.trim(), "{\"version\":\"1.14.3\"}");
}

#[test]
fn supervisor_start_status_restart_stop_lifecycle() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    let port = free_port();
    write_core_config(&data, port, "");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.0"));
    let ds = data_str(&data);
    let addr = format!("127.0.0.1:{port}");

    let (code, out, err) = run_sowl(&["--data-dir", ds, "start", "--ready-addr", &addr]);
    assert_eq!(code, 0, "start failed stderr={err} out={out}");
    let v: Value = serde_json::from_str(&out).expect("status json");
    assert_eq!(v["state"], "running");
    let first_pid = v["pid"].as_u64().expect("pid") as i32;
    assert!(is_port_open(port), "ready port should be open");

    let (code, out, _) = run_sowl(&["--data-dir", ds, "status"]);
    assert_eq!(code, 0);
    let st: Value = serde_json::from_str(&out).expect("status json");
    assert_eq!(st["state"], "running");

    let (code, out, err) = run_sowl(&["--data-dir", ds, "restart", "--ready-addr", &addr]);
    assert_eq!(code, 0, "restart stderr={err}");
    let rv: Value = serde_json::from_str(&out).expect("restart json");
    assert_eq!(rv["state"], "running");
    let second_pid = rv["pid"].as_u64().expect("new pid") as i32;
    assert_ne!(first_pid, second_pid, "restart should spawn a fresh child");

    let (code, out, err) = run_sowl(&["--data-dir", ds, "stop"]);
    assert_eq!(code, 0, "stop stderr={err}");
    assert_eq!(out.trim(), "{\"state\":\"stopped\"}");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!is_port_open(port), "port should close after stop");
    assert!(!PathBuf::from(format!("/proc/{second_pid}")).exists() || !is_pid_running(second_pid));
}

fn core_log_file_count(run_dir: &Path) -> usize {
    fs::read_dir(run_dir)
        .expect("read run dir")
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("startup.log")
        })
        .count()
}

#[test]
fn core_runtime_logs_retain_only_two_most_recent_runs() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    let port = free_port();
    write_core_config(&data, port, "");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.0"));
    let ds = data_str(&data);
    let addr = format!("127.0.0.1:{port}");
    let run_dir = data.join("run");
    let current_log = run_dir.join("startup.log");
    let previous_log = run_dir.join("startup.log.1");

    let (code, out, err) = run_sowl(&["--data-dir", ds, "start", "--ready-addr", &addr]);
    assert_eq!(code, 0, "start failed: {err} {out}");
    assert!(
        fs::read_to_string(&current_log)
            .expect("current log")
            .contains("sing-box started 1")
    );
    assert!(!previous_log.exists());
    assert_eq!(core_log_file_count(&run_dir), 1);

    let (code, out, err) = run_sowl(&["--data-dir", ds, "restart", "--ready-addr", &addr]);
    assert_eq!(code, 0, "restart failed: {err} {out}");
    let current = fs::read_to_string(&current_log).expect("current log");
    let previous = fs::read_to_string(&previous_log).expect("previous log");
    assert!(current.contains("sing-box started 2"), "{current}");
    assert!(!current.contains("sing-box started 1"), "{current}");
    assert!(previous.contains("sing-box started 1"), "{previous}");
    assert_eq!(core_log_file_count(&run_dir), 2);

    let (code, out, err) = run_sowl(&["--data-dir", ds, "restart", "--ready-addr", &addr]);
    assert_eq!(code, 0, "restart failed: {err} {out}");
    let current = fs::read_to_string(&current_log).expect("current log");
    let previous = fs::read_to_string(&previous_log).expect("previous log");
    assert!(current.contains("sing-box started 3"), "{current}");
    assert!(previous.contains("sing-box started 2"), "{previous}");
    assert!(!previous.contains("sing-box started 1"), "{previous}");
    assert_eq!(core_log_file_count(&run_dir), 2);

    let (code, _, err) = run_sowl(&["--data-dir", ds, "stop"]);
    assert_eq!(code, 0, "stop failed: {err}");
    let current = fs::read_to_string(&current_log).expect("current log");
    let previous = fs::read_to_string(&previous_log).expect("previous log");
    assert!(current.contains("sing-box started 3"), "{current}");
    assert!(previous.contains("sing-box started 2"), "{previous}");
    assert_eq!(core_log_file_count(&run_dir), 2);

    let (code, out, err) = run_sowl(&["--data-dir", ds, "logs"]);
    assert_eq!(code, 0, "logs failed: {err}");
    let report: Value = serde_json::from_str(&out).expect("logs json");
    assert!(
        report["content"]
            .as_str()
            .expect("logs content")
            .contains("sing-box started 3")
    );

    let (code, out, err) = run_sowl(&["--data-dir", ds, "start", "--ready-addr", &addr]);
    assert_eq!(code, 0, "start failed: {err} {out}");
    let current = fs::read_to_string(&current_log).expect("current log");
    let previous = fs::read_to_string(&previous_log).expect("previous log");
    assert!(current.contains("sing-box started 4"), "{current}");
    assert!(previous.contains("sing-box started 3"), "{previous}");
    assert!(!previous.contains("sing-box started 2"), "{previous}");
    assert_eq!(core_log_file_count(&run_dir), 2);

    let (code, _, err) = run_sowl(&["--data-dir", ds, "stop"]);
    assert_eq!(code, 0, "cleanup stop failed: {err}");
}

#[test]
fn failed_core_spawn_still_rotates_logs() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    let port = free_port();
    write_core_config(&data, port, "");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.0"));
    let ds = data_str(&data);
    let addr = format!("127.0.0.1:{port}");
    let run_dir = data.join("run");
    let current_log = run_dir.join("startup.log");
    let previous_log = run_dir.join("startup.log.1");

    let (code, out, err) = run_sowl(&["--data-dir", ds, "start", "--ready-addr", &addr]);
    assert_eq!(code, 0, "initial start failed: {err} {out}");
    let (code, out, err) = run_sowl(&["--data-dir", ds, "restart", "--ready-addr", &addr]);
    assert_eq!(code, 0, "second start failed: {err} {out}");

    fs::write(run_dir.join("remove-core-on-check"), b"").expect("marker");
    let (code, out, err) = run_sowl(&["--data-dir", ds, "restart", "--ready-addr", &addr]);
    assert_eq!(code, 1, "spawn failure should fail restart: {err} {out}");
    let ev: Value = serde_json::from_str(&err).expect("error json");
    assert_eq!(ev["error"]["code"], "core_missing");

    let current = fs::read_to_string(&current_log).expect("current log");
    let previous = fs::read_to_string(&previous_log).expect("previous log");
    assert!(current.contains("ERROR sowl: core_missing"), "{current}");
    assert!(previous.contains("sing-box started 2"), "{previous}");
    assert!(!previous.contains("sing-box started 1"), "{previous}");
    assert_eq!(core_log_file_count(&run_dir), 2);

    let (code, out, err) = run_sowl(&["--data-dir", ds, "logs"]);
    assert_eq!(code, 0, "logs failed: {err}");
    let report: Value = serde_json::from_str(&out).expect("logs json");
    assert!(
        report["content"]
            .as_str()
            .expect("logs content")
            .contains("ERROR sowl: core_missing")
    );

    let (code, _, err) = run_sowl(&["--data-dir", ds, "stop"]);
    assert_eq!(code, 0, "cleanup stop failed: {err}");
}

fn is_pid_running(pid: i32) -> bool {
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(s) => s
            .rsplit_once(')')
            .map(|(_, rest)| {
                let t = rest.trim_start();
                !t.starts_with('Z') && !t.starts_with('X')
            })
            .unwrap_or(false),
        Err(_) => false,
    }
}

#[test]
fn start_invalid_config_leaves_no_supervisor() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    write_core_config(&data, free_port(), ", \"note\": \"INVALID\"");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.0"));
    let ds = data_str(&data);
    let (code, out, err) = run_sowl(&["--data-dir", ds, "start"]);
    assert_eq!(code, 1);
    assert!(out.is_empty());
    let ev: Value = serde_json::from_str(&err).expect("error json");
    assert_eq!(ev["error"]["code"], "config_invalid");
    let (_, status_out, _) = run_sowl(&["--data-dir", ds, "status"]);
    assert_eq!(status_out.trim(), "{\"state\":\"stopped\"}");
}

#[test]
fn update_check_routes_through_local_mixed_inbound_proxy() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    let router = |_path: &str| -> RouteReply {
        (
            302,
            vec![(
                "Location".to_string(),
                "https://github.com/SagerNet/sing-box/releases/tag/v1.15.0".to_string(),
            )],
            Vec::new(),
        )
    };
    let proxy = HttpMock::start(Arc::new(router));
    let proxy_port = proxy.addr.port();
    write_core_config(
        &data,
        free_port(),
        &format!(
            ",\"inbounds\":[{{\"type\":\"mixed\",\"listen\":\"127.0.0.1\",\"listen_port\":{proxy_port}}}]"
        ),
    );
    let ds = data_str(&data);
    let (code, out, err) = run_sowl(&[
        "--data-dir",
        ds,
        "update",
        "check",
        "--latest-url",
        "http://update-test.invalid/latest",
    ]);
    assert_eq!(code, 0, "proxy-backed check failed: err={err} out={out}");
    let ev: Value =
        serde_json::from_str(out.lines().last().expect("check result")).expect("check result json");
    assert_eq!(ev["phase"], "update_available");
    assert_eq!(ev["latest"], "1.15.0");
}

#[test]
fn update_apply_download_routes_through_local_mixed_inbound_proxy() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    write_core_config(&data, free_port(), "");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.0"));
    let pkg = Arc::new(make_tarball(
        "sing-box-1.15.0-android-arm64/sing-box",
        fake_core_script("1.15.0").as_bytes(),
    ));
    let router = move |_path: &str| -> RouteReply { (200, Vec::new(), (*pkg).clone()) };
    let proxy = HttpMock::start(Arc::new(router));
    let proxy_port = proxy.addr.port();
    write_core_config(
        &data,
        free_port(),
        &format!(
            ",\"inbounds\":[{{\"type\":\"mixed\",\"listen\":\"127.0.0.1\",\"listen_port\":{proxy_port}}}]"
        ),
    );
    let ds = data_str(&data);
    let (code, out, err) = run_sowl(&[
        "--data-dir",
        ds,
        "update",
        "apply",
        "--version",
        "1.15.0",
        "--download-base",
        "http://update-test.invalid/download",
        "--arch",
        "arm64",
    ]);
    assert_eq!(code, 0, "proxy-backed apply failed: err={err} out={out}");
    assert_eq!(
        run_sowl(&["--data-dir", ds, "update", "version"]).1.trim(),
        "{\"version\":\"1.15.0\"}"
    );
}

#[test]
fn update_check_apply_rollback_full_cycle_and_stopped_apply() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    let port = free_port();
    write_core_config(&data, port, "");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.0"));

    let pkg_new = make_tarball(
        "sing-box-1.15.0-android-arm64/sing-box",
        fake_core_script("1.15.0").as_bytes(),
    );
    let pkg_wrong = make_tarball(
        "sing-box-1.15.0-android-arm64/sing-box",
        fake_core_script("1.14.99").as_bytes(),
    );
    let pkg_new_arc = Arc::new(pkg_new);
    let pkg_wrong_arc = Arc::new(pkg_wrong);
    let router = move |path: &str| -> RouteReply {
        if path == "/latest" {
            (
                302,
                vec![(
                    "Location".to_string(),
                    "/SagerNet/sing-box/releases/tag/v1.15.0".to_string(),
                )],
                Vec::new(),
            )
        } else if path.contains("1.15.0") && path.ends_with(".tar.gz") && path.contains("good") {
            (200, Vec::new(), (*pkg_new_arc).clone())
        } else if path.contains("bad") {
            (200, Vec::new(), (*pkg_wrong_arc).clone())
        } else if path.contains("download") {
            (200, Vec::new(), (*pkg_new_arc).clone())
        } else {
            (404, Vec::new(), Vec::new())
        }
    };
    let mock = HttpMock::start(Arc::new(router));
    let ds = data_str(&data);
    let addr = format!("127.0.0.1:{port}");

    let (code, out, err) = run_sowl(&["--data-dir", ds, "start", "--ready-addr", &addr]);
    assert_eq!(code, 0, "initial start failed: {err} {out}");

    let check_url = mock.url("/latest");
    let (code, out, err) = run_sowl(&[
        "--data-dir",
        ds,
        "update",
        "check",
        "--latest-url",
        &check_url,
    ]);
    assert_eq!(code, 0, "check stderr={err}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "unexpected check lines: {out}");
    assert_eq!(lines[0], "{\"phase\":\"checking\"}");
    let ev: Value = serde_json::from_str(lines[1]).expect("check result json");
    assert_eq!(ev["phase"], "update_available");
    assert_eq!(ev["latest"], "1.15.0");
    assert_eq!(ev["installed"], "1.14.0");

    let bad_base = mock.url("/bad-download");
    let (code, out, _err) = run_sowl(&[
        "--data-dir",
        ds,
        "update",
        "apply",
        "--version",
        "1.15.0",
        "--download-base",
        &bad_base,
        "--arch",
        "arm64",
    ]);
    assert_eq!(code, 1, "mismatch package should fail: {out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "mismatch events: {out}");
    assert!(lines[1].contains("package_version_mismatch"), "{out}");
    assert_eq!(
        run_sowl(&["--data-dir", ds, "update", "version"]).1.trim(),
        "{\"version\":\"1.14.0\"}",
        "original core preserved after failed pre-swap verification"
    );
    assert!(
        !data.join("bin/sing-box.bak").exists(),
        "backup not created before verification"
    );

    let good_base = mock.url("/download");
    let (code, out, _err) = run_sowl(&[
        "--data-dir",
        ds,
        "update",
        "apply",
        "--version",
        "1.15.0",
        "--download-base",
        &good_base,
        "--arch",
        "arm64",
    ]);
    assert_eq!(code, 0, "apply failed stdout={out}");
    let phases: Vec<String> = out
        .lines()
        .map(|l| {
            let v: Value = serde_json::from_str(l).expect("ndjson line");
            v["phase"].as_str().unwrap_or("").to_string()
        })
        .collect();
    assert_eq!(phases, vec!["downloading", "installing", "updated"]);
    assert_eq!(
        run_sowl(&["--data-dir", ds, "update", "version"]).1.trim(),
        "{\"version\":\"1.15.0\"}"
    );
    assert!(
        run_sowl(&["--data-dir", ds, "status"])
            .1
            .contains("\"state\":\"running\""),
        "core should still be running after update"
    );

    let (code, out, err) = run_sowl(&["--data-dir", ds, "update", "rollback"]);
    assert_eq!(code, 0, "rollback stderr={err} stdout={out}");
    assert!(out.contains("\"phase\":\"rolling_back\""));
    assert!(out.contains("\"phase\":\"rolled_back\",\"version\":\"1.14.0\""));
    assert_eq!(
        run_sowl(&["--data-dir", ds, "update", "version"]).1.trim(),
        "{\"version\":\"1.14.0\"}"
    );
    run_sowl(&["--data-dir", ds, "stop"]);

    let (code, out, err) = run_sowl(&[
        "--data-dir",
        ds,
        "update",
        "apply",
        "--version",
        "1.15.0",
        "--download-base",
        &good_base,
        "--arch",
        "arm64",
    ]);
    assert_eq!(code, 0, "stopped apply stderr={err} out={out}");
    assert_eq!(
        run_sowl(&["--data-dir", ds, "status"]).1.trim(),
        "{\"state\":\"stopped\"}"
    );
    assert_eq!(
        run_sowl(&["--data-dir", ds, "update", "version"]).1.trim(),
        "{\"version\":\"1.15.0\"}"
    );
}

#[test]
fn supervisor_auto_recovers_after_early_crashes() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    let port = free_port();
    write_core_config(&data, port, ", \"fake_fail_first_n_runs\": 2");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.0"));
    let ds = data_str(&data);
    let addr = format!("127.0.0.1:{port}");

    let _ = run_sowl(&[
        "--data-dir",
        ds,
        "start",
        "--timeout",
        "3",
        "--ready-addr",
        &addr,
    ]);

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut running = false;
    while Instant::now() < deadline {
        let (_, out, _) = run_sowl(&["--data-dir", ds, "status"]);
        if out.contains("\"state\":\"running\"") {
            running = true;
            break;
        }
        thread::sleep(Duration::from_millis(300));
    }
    assert!(
        running,
        "supervisor should auto-recover via backoff restarts"
    );
    assert!(is_port_open(port));
    let (code, _, err) = run_sowl(&["--data-dir", ds, "stop"]);
    assert_eq!(code, 0, "cleanup stop failed: {err}");
}

#[test]
fn noisy_staged_check_never_pollutes_ndjson_or_stderr() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    write_core_config(&data, free_port(), "");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.0"));

    let noisy_script = r#"#!/bin/sh
if [ "$1" = "version" ]; then
  echo "sing-box version 1.15.0"
  exit 0
fi
if [ "$1" = "check" ]; then
  echo "garbage stdout from check"
  echo "garbage stderr from check" >&2
  exit 1
fi
exit 1
"#;
    let pkg = make_tarball("sing-box-1.15.0/sing-box", noisy_script.as_bytes());
    let pkg_arc = Arc::new(pkg);
    let router = move |_path: &str| -> RouteReply { (200, Vec::new(), (*pkg_arc).clone()) };
    let mock = HttpMock::start(Arc::new(router));
    let ds = data_str(&data);
    let base = mock.url("/dl");

    let (code, out, err) = run_sowl(&[
        "--data-dir",
        ds,
        "update",
        "apply",
        "--version",
        "1.15.0",
        "--download-base",
        &base,
        "--arch",
        "arm64",
    ]);
    assert_eq!(code, 1, "noisy check failure must fail apply: {out}");
    assert_eq!(
        err, "",
        "stderr must be empty on streamed failure, got: {err}"
    );
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "expected exactly two NDJSON lines, got: {out}"
    );
    assert_eq!(
        lines[0],
        "{\"phase\":\"downloading\",\"target\":\"1.15.0\"}"
    );
    let ev: Value = serde_json::from_str(lines[1]).expect("failed event json");
    assert_eq!(ev["phase"], "failed");
    assert_eq!(ev["stage"], "install");
    assert_eq!(ev["error"]["code"], "config_invalid");
    assert_eq!(
        run_sowl(&["--data-dir", ds, "update", "version"]).1.trim(),
        "{\"version\":\"1.14.0\"}"
    );
    assert!(!data.join("bin/.sing-box.new").exists());
    assert!(!data.join("bin/sing-box.bak").exists());
}

#[test]
fn apply_does_not_swap_when_supervisor_refuses_stop() {
    use std::os::unix::net::UnixListener;

    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    write_core_config(&data, free_port(), "");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.0"));
    write_executable(&data.join("bin/sing-box.bak"), &fake_core_script("1.13.0"));
    let original_core = fs::read(data.join("bin/sing-box")).expect("read original core");

    let sock_path = data.join("run/control.sock");
    let _ = fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path).expect("bind fake control socket");
    listener
        .set_nonblocking(true)
        .expect("nonblocking listener");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_t = stop.clone();
    let handle = thread::spawn(move || {
        while !stop_t.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    thread::spawn(move || {
                        use std::io::BufRead;
                        stream.set_read_timeout(Some(Duration::from_secs(3))).ok();
                        let clone = match stream.try_clone() {
                            Ok(c) => c,
                            Err(_) => return,
                        };
                        let mut reader = BufReader::new(clone);
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        let req: Value = match serde_json::from_str(&line) {
                            Ok(v) => v,
                            Err(_) => return,
                        };
                        let mut out_stream = stream;
                        if req["cmd"] == "status" {
                            let _ = out_stream.write_all(b"{\"ok\":true,\"status\":{\"state\":\"running\",\"pid\":99999,\"uptime_secs\":10}}\n");
                            let _ = out_stream.flush();
                        } else if req["cmd"] == "stop" {
                            let _ = out_stream.write_all(b"{\"ok\":false,\"error\":{\"code\":\"stop_failed\",\"message\":\"refused\"}}\n");
                            let _ = out_stream.flush();
                        }
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
    });

    let pkg = make_tarball("pkg/sing-box", fake_core_script("1.15.0").as_bytes());
    let pkg_arc = Arc::new(pkg);
    let router = move |_path: &str| -> RouteReply { (200, Vec::new(), (*pkg_arc).clone()) };
    let mock = HttpMock::start(Arc::new(router));
    let ds = data_str(&data);
    let base = mock.url("/dl");

    let (code, out, err) = run_sowl(&[
        "--data-dir",
        ds,
        "update",
        "apply",
        "--version",
        "1.15.0",
        "--download-base",
        &base,
        "--arch",
        "arm64",
    ]);
    stop.store(true, Ordering::SeqCst);
    let _ = handle.join();

    assert_eq!(code, 1, "apply must fail when stop refused: {out}");
    assert_eq!(err, "", "stderr must be empty on streamed failure: {err}");
    assert!(
        out.contains("\"phase\":\"failed\""),
        "expected failed phase: {out}"
    );
    assert!(out.contains("\"stage\":\"install\""), "{out}");
    assert_eq!(
        fs::read(data.join("bin/sing-box")).expect("read core after"),
        original_core,
        "core must not be swapped when stop fails"
    );
    assert_eq!(
        run_sowl(&["--data-dir", ds, "update", "version"]).1.trim(),
        "{\"version\":\"1.14.0\"}"
    );

    assert!(data.join("bin/sing-box.bak").is_file());
}

#[test]
fn failed_spawn_after_check_stays_failed_and_status_timeout_is_not_stopped() {
    use std::os::unix::net::UnixListener;

    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    write_core_config(&data, free_port(), "");
    write_executable(
        &data.join("bin/sing-box"),
        "#!/bin/sh\nif [ \"$1\" = \"check\" ]; then rm -f \"$0\"; exit 0; fi\nexit 1\n",
    );
    let ds = data_str(&data);

    let (code, _out, err) = run_sowl(&["--data-dir", ds, "start"]);
    assert_eq!(code, 1, "start should fail when binary vanishes: {err}");
    let ev: Value = serde_json::from_str(&err).expect("error json");
    assert_eq!(ev["error"]["code"], "core_missing");
    let (logs_code, logs_out, logs_err) = run_sowl(&["--data-dir", ds, "logs"]);
    assert_eq!(logs_code, 0, "logs failed: {logs_err}");
    let logs: Value = serde_json::from_str(&logs_out).expect("logs json");
    let logs_text = logs["content"].as_str().expect("logs content");
    assert!(
        logs_text.contains("ERROR sowl: core_missing"),
        "spawn failure must be recorded in logs: {logs_text}"
    );

    thread::sleep(Duration::from_millis(2200));
    let (scode, sout, serr) = run_sowl(&["--data-dir", ds, "status"]);
    assert_eq!(scode, 0, "status stderr={serr}");
    assert!(
        sout.contains("\"state\":\"failed\""),
        "failed state must not be revived automatically: {sout}"
    );
    let (stop_code, _, _) = run_sowl(&["--data-dir", ds, "stop"]);
    assert_eq!(stop_code, 0);

    let data2 = tmp.path().join("data2");
    fs::create_dir_all(data2.join("run")).expect("mkdir run");
    let listener = UnixListener::bind(data2.join("run/control.sock")).expect("bind silent socket");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_t = stop.clone();
    let handle = thread::spawn(move || {
        let mut held = Vec::new();
        listener.set_nonblocking(true).ok();
        while !stop_t.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((s, _)) => held.push(s),
                Err(_) => thread::sleep(Duration::from_millis(20)),
            }
        }
    });
    let d2 = data_str(&data2);
    let (c2, o2, e2) = run_sowl(&["--data-dir", d2, "status"]);
    stop.store(true, Ordering::SeqCst);
    let _ = handle.join();
    assert_eq!(c2, 1, "timeout status must exit non-zero");
    assert_eq!(o2, "");
    let ev2: Value = serde_json::from_str(&e2).expect("status error json");
    assert_eq!(ev2["error"]["code"], "control_timeout");
}

fn write_boot_network_mocks(tools_dir: &Path, state_dir: &Path) {
    let sd = data_str(state_dir);
    write_executable(
        &tools_dir.join("getprop"),
        &format!("#!/bin/sh\ncat {sd}/boot_completed 2>/dev/null || echo 0\n"),
    );
    write_executable(
        &tools_dir.join("dumpsys"),
        &format!("#!/bin/sh\ncat {sd}/dumpsys 2>/dev/null\n"),
    );
}

fn write_boot_state(state_dir: &Path, boot: &str, dumpsys: &str) {
    fs::create_dir_all(state_dir).expect("state dir");
    fs::write(state_dir.join("boot_completed"), boot).expect("boot prop");
    fs::write(state_dir.join("dumpsys"), dumpsys).expect("dumpsys");
}

fn agent_line(caps: &str, usable: Option<bool>) -> String {
    let usable_part = usable.map(|u| format!("isUsable={u} ")).unwrap_or_default();
    format!(
        "  NetworkAgentInfo{{ni{{WIFI CONNECTED}} Score: 60}} {usable_part}Capabilities: {caps} LinkUpBandwidth>=12000Kbps\n"
    )
}

fn run_boot_worker(data: &Path, tools_dir: &Path) -> std::process::Child {
    let path_env = format!("{}:/usr/bin:/bin", data_str(tools_dir));
    Command::new(sowl_bin())
        .arg("--data-dir")
        .arg(data_str(data))
        .arg("boot-start")
        .arg("--worker")
        .arg("--interval-ms")
        .arg("50")
        .env("PATH", path_env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn boot worker")
}

fn run_boot_start_parent(data: &Path, tools_dir: &Path) {
    let path_env = format!("{}:/usr/bin:/bin", data_str(tools_dir));
    let out = Command::new(sowl_bin())
        .arg("--data-dir")
        .arg(data_str(data))
        .arg("boot-start")
        .arg("--interval-ms")
        .arg("50")
        .env("PATH", path_env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("run boot-start parent");
    assert!(
        out.status.success(),
        "boot-start failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn wait_for_runs(data: &Path, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Ok(text) = fs::read_to_string(data.join("run/fake-runs"))
            && text.trim() == expected
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "core run count did not reach {expected}"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

fn stop_and_assert_no_core(data: &Path) {
    let (code, _, err) = run_sowl(&["--data-dir", data_str(data), "stop"]);
    assert_eq!(code, 0, "stop stderr={err}");
}

#[test]
fn boot_wait_requires_current_validated_agent_and_starts_once() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    let tools = tmp.path().join("tools");
    let state = tmp.path().join("state");
    write_core_config(&data, free_port(), "");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.3"));
    write_boot_network_mocks(&tools, &state);

    write_boot_state(
        &state,
        "1",
        &agent_line("INTERNET&EVER_VALIDATED&TRUSTED", Some(true)),
    );
    let mut worker = run_boot_worker(&data, &tools);
    thread::sleep(Duration::from_millis(300));
    assert!(
        !data.join("run/fake-runs").exists(),
        "EVER_VALIDATED without current VALIDATED must not start core"
    );

    write_boot_state(
        &state,
        "1",
        &format!(
            "{}{}",
            agent_line("INTERNET&VALIDATED&TRUSTED", Some(false)),
            "  NetworkRequest [ Capabilities: INTERNET&VALIDATED ]\n"
        ),
    );
    thread::sleep(Duration::from_millis(300));
    assert!(
        worker.try_wait().expect("try_wait").is_none(),
        "unusable agent and request-only text must keep waiting"
    );
    assert!(!data.join("run/fake-runs").exists());

    write_boot_state(
        &state,
        "1",
        &agent_line("INTERNET&VALIDATED&TRUSTED", Some(true)),
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    let status = loop {
        if let Some(st) = worker.try_wait().expect("try_wait") {
            break st;
        }
        assert!(Instant::now() < deadline, "worker did not finish");
        thread::sleep(Duration::from_millis(100));
    };
    assert!(status.success(), "worker exit status {status}");
    assert_eq!(
        fs::read_to_string(data.join("run/fake-runs"))
            .expect("runs")
            .trim(),
        "1"
    );
    stop_and_assert_no_core(&data);
}

#[test]
fn boot_wait_remains_pending_indefinitely_then_starts_when_ready() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    let tools = tmp.path().join("tools");
    let state = tmp.path().join("state");
    write_core_config(&data, free_port(), "");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.3"));
    write_boot_network_mocks(&tools, &state);
    write_boot_state(&state, "1", &agent_line("INTERNET&TRUSTED", Some(true)));

    let mut first = run_boot_worker(&data, &tools);
    thread::sleep(Duration::from_millis(2200));
    assert!(
        first.try_wait().expect("try_wait").is_none(),
        "worker must keep waiting without a ready network"
    );

    let mut second = run_boot_worker(&data, &tools);
    assert!(second.wait().expect("second exits").success());
    assert!(first.try_wait().expect("try_wait").is_none());

    write_boot_state(&state, "1", &agent_line("INTERNET&VALIDATED", Some(true)));
    let deadline = Instant::now() + Duration::from_secs(15);
    while first.try_wait().expect("try_wait").is_none() {
        assert!(Instant::now() < deadline, "worker did not start core later");
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        fs::read_to_string(data.join("run/fake-runs"))
            .expect("runs")
            .trim(),
        "1"
    );
    stop_and_assert_no_core(&data);
}

#[test]
fn immediate_stop_after_boot_start_cancels_before_worker_initializes() {
    for _ in 0..8 {
        let tmp = tempfile::tempdir().expect("tempdir");
        let data = tmp.path().join("data");
        let tools = tmp.path().join("tools");
        let state = tmp.path().join("state");
        write_core_config(&data, free_port(), "");
        write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.3"));
        write_boot_network_mocks(&tools, &state);
        write_boot_state(&state, "1", &agent_line("INTERNET&VALIDATED", Some(true)));

        run_boot_start_parent(&data, &tools);
        // Cancel immediately after parent returns, while the worker may still be initializing.
        assert!(data.join("run/boot-wait.token").exists());
        stop_and_assert_no_core(&data);

        thread::sleep(Duration::from_millis(250));
        assert!(
            !data.join("run/fake-runs").exists(),
            "cancelled waiter started core after immediate stop"
        );
        let (scode, sout, _) = run_sowl(&["--data-dir", data_str(&data), "status"]);
        assert_eq!(scode, 0);
        assert!(sout.contains("\"state\":\"stopped\""), "status={sout}");
    }
}

#[test]
fn duplicate_boot_starts_during_initialization_leave_one_active_waiter() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    let tools = tmp.path().join("tools");
    let state = tmp.path().join("state");
    write_core_config(&data, free_port(), "");
    write_executable(&data.join("bin/sing-box"), &fake_core_script("1.14.3"));
    write_boot_network_mocks(&tools, &state);
    write_boot_state(&state, "1", &agent_line("INTERNET", Some(true)));

    for _ in 0..4 {
        run_boot_start_parent(&data, &tools);
    }
    thread::sleep(Duration::from_millis(400));
    assert!(!data.join("run/fake-runs").exists());

    write_boot_state(&state, "1", &agent_line("INTERNET&VALIDATED", Some(true)));
    wait_for_runs(&data, "1");
    thread::sleep(Duration::from_millis(400));
    assert_eq!(
        fs::read_to_string(data.join("run/fake-runs"))
            .expect("runs")
            .trim(),
        "1"
    );
    stop_and_assert_no_core(&data);
}
