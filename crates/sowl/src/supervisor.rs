use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::Child;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use sowl_core::backoff::BackoffPolicy;
use sowl_core::error::SowlError;
use sowl_core::net::IfaceDebouncer;
use sowl_core::protocol::{ControlRequest, ControlResponse, CoreStatus};

use crate::layout::Layout;
use crate::netlink;
use crate::process::{graceful_stop_child, spawn_core, try_acquire_exclusive_lock};

const LOOP_TICK: Duration = Duration::from_millis(100);
const NETLINK_POLL: Duration = Duration::from_secs(2);
const IFACE_DEBOUNCE_MS: u64 = 2000;
const DEFAULT_CORE_TIMEOUT: Duration = Duration::from_secs(30);
const STABLE_RESET_SECS: u64 = 30;

type ClientMsg = (ControlRequest, SyncSender<ControlResponse>);

struct StartWaiter {
    reply: SyncSender<ControlResponse>,
    deadline: Instant,
}

pub struct Supervisor {
    layout: Layout,
    child: Option<Child>,
    spawned_at: Option<Instant>,
    status: CoreStatus,
    failures: u32,
    next_retry_at: Option<Instant>,
    child_start_deadline: Option<Instant>,
    ready_addr: String,
    start_waiters: Vec<StartWaiter>,
    debouncer: IfaceDebouncer,
    spawn_iface: Option<String>,
    last_iface_poll: Instant,
    boot_instant: Instant,
    should_exit: bool,
    backoff: BackoffPolicy,
}

impl Supervisor {
    pub fn run(layout: Layout) -> i32 {
        if let Err(e) = std::fs::create_dir_all(layout.run_dir()) {
            eprintln!("sowl supervise: cannot create run directory: {e}");
            return 1;
        }
        // Single nonblocking lock attempt: an existing supervisor holds the lock.
        let lock = match try_acquire_exclusive_lock(&layout.supervisor_lock_file()) {
            Ok(Some(file)) => file,
            Ok(None) => return 0,
            Err(e) => {
                eprintln!("sowl supervise: lock error: {e}");
                return 1;
            }
        };

        let sock_path = layout.control_socket();
        if sock_path.exists() {
            let _ = std::fs::remove_file(&sock_path);
        }
        let listener = match UnixListener::bind(&sock_path) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("sowl supervise: bind socket failed: {e}");
                return 1;
            }
        };
        if listener.set_nonblocking(true).is_err() {
            return 1;
        }

        let initial_iface = netlink::default_interface_name();
        let now = Instant::now();
        let mut sup = Self {
            layout: layout.clone(),
            child: None,
            spawned_at: None,
            status: CoreStatus::Stopped,
            failures: 0,
            next_retry_at: None,
            child_start_deadline: None,
            ready_addr: sowl_core::config::DEFAULT_READY_ADDR.to_string(),
            start_waiters: Vec::new(),
            debouncer: IfaceDebouncer::new(initial_iface.clone()),
            spawn_iface: initial_iface,
            last_iface_poll: now,
            boot_instant: now,
            should_exit: false,
            backoff: BackoffPolicy::default(),
        };

        let (tx, rx) = mpsc::channel::<ClientMsg>();
        let exit_code = sup.event_loop(&listener, rx, tx);

        // Unlink socket and release the singleton lock before lingering briefly
        // for handler threads to finish writing replies to already-connected streams.
        drop(listener);
        let _ = std::fs::remove_file(&sock_path);
        drop(lock);
        thread::sleep(Duration::from_millis(100));
        exit_code
    }

    fn event_loop(
        &mut self,
        listener: &UnixListener,
        rx: Receiver<ClientMsg>,
        tx: mpsc::Sender<ClientMsg>,
    ) -> i32 {
        while !self.should_exit {
            match rx.recv_timeout(LOOP_TICK) {
                Ok((req, reply)) => self.handle_request(req, reply),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.accept_pending(listener, &tx);
            self.tick_child();
            self.tick_interface_watch();
        }
        self.stop_child_now();
        0
    }

    fn accept_pending(&self, listener: &UnixListener, tx: &mpsc::Sender<ClientMsg>) {
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    let tx = tx.clone();
                    thread::spawn(move || handle_stream(stream, tx));
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
    }

    fn fail_waiters(&mut self, code: &str, message: &str) {
        let waiters = std::mem::take(&mut self.start_waiters);
        if waiters.is_empty() {
            return;
        }
        let err = SowlError::new(code, message);
        for w in waiters {
            let _ = w.reply.send(ControlResponse::from_error(err.detail()));
        }
    }

    fn handle_request(&mut self, req: ControlRequest, reply: SyncSender<ControlResponse>) {
        match req {
            ControlRequest::Status => {
                let _ = reply.send(ControlResponse::from_status(self.status.clone()));
            }
            ControlRequest::Stop => {
                self.stop_child_now();
                self.failures = 0;
                self.next_retry_at = None;
                self.status = CoreStatus::Stopped;
                self.fail_waiters("process_exited", "core was stopped");
                let _ = reply.send(ControlResponse::from_status(CoreStatus::Stopped));
                self.should_exit = true;
            }
            ControlRequest::Start {
                timeout_secs,
                ready_addr,
            } => {
                self.ready_addr = ready_addr;
                self.failures = 0;
                self.next_retry_at = None;
                if self.child_alive() && matches!(self.status, CoreStatus::Running { .. }) {
                    let _ = reply.send(ControlResponse::from_status(self.status.clone()));
                    return;
                }
                let dur = Duration::from_secs(timeout_secs.max(1));
                let deadline = Instant::now() + dur;
                self.start_waiters.push(StartWaiter { reply, deadline });
                if self.child.is_none() {
                    self.child_start_deadline = Some(deadline);
                    self.spawn_now();
                }
            }
            ControlRequest::Restart {
                timeout_secs,
                ready_addr,
            } => {
                self.stop_child_now();
                self.fail_waiters("process_exited", "restarted by newer request");
                self.ready_addr = ready_addr;
                self.failures = 0;
                self.next_retry_at = None;
                let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
                self.child_start_deadline = Some(deadline);
                self.start_waiters.push(StartWaiter { reply, deadline });
                self.spawn_now();
            }
        }
    }

    fn child_alive(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return false;
        };
        matches!(child.try_wait(), Ok(None))
    }

    fn stop_child_now(&mut self) {
        if let Some(mut child) = self.child.take() {
            graceful_stop_child(&mut child, Duration::from_secs(5));
        }
        self.spawned_at = None;
        self.child_start_deadline = None;
    }

    fn spawn_now(&mut self) {
        match spawn_core(
            &self.layout.core_bin(),
            &self.layout.data_dir,
            &self.layout.config_file(),
            &self.layout.startup_log(),
            &self.layout.previous_startup_log(),
        ) {
            Ok(child) => {
                let pid = child.id();
                self.spawn_iface = self.debouncer.current().map(str::to_string);
                self.child = Some(child);
                self.spawned_at = Some(Instant::now());
                self.status = CoreStatus::Starting { pid: Some(pid) };
                if self.child_start_deadline.is_none() {
                    self.child_start_deadline = Some(Instant::now() + DEFAULT_CORE_TIMEOUT);
                }
            }
            Err(err) => {
                // Spawn failure is terminal for this attempt: no scheduled retry may revive Failed.
                self.child = None;
                self.spawned_at = None;
                self.child_start_deadline = None;
                self.next_retry_at = None;
                self.status = CoreStatus::Failed {
                    error: err.code.clone(),
                };
                self.fail_waiters(&err.code, &err.message);
            }
        }
    }

    fn schedule_retry_or_fail(&mut self) {
        self.child_start_deadline = None;
        match self.backoff.next_delay(self.failures) {
            Some(delay) => {
                self.next_retry_at = Some(Instant::now() + delay);
                self.status = CoreStatus::Restarting {
                    failures: self.failures,
                    next_retry_secs: delay.as_secs(),
                };
            }
            None => {
                self.next_retry_at = None;
                self.status = CoreStatus::Failed {
                    error: "process_exited".to_string(),
                };
            }
        }
    }

    fn expire_waiters(&mut self, now: Instant) {
        if self.start_waiters.is_empty() {
            return;
        }
        let (expired, pending): (Vec<_>, Vec<_>) = std::mem::take(&mut self.start_waiters)
            .into_iter()
            .partition(|w| w.deadline <= now);
        self.start_waiters = pending;
        let err = SowlError::new("startup_timeout", "sing-box startup timed out");
        for w in expired {
            let _ = w.reply.send(ControlResponse::from_error(err.detail()));
        }
    }

    fn tick_child(&mut self) {
        let now = Instant::now();
        self.expire_waiters(now);

        let mut exited = false;
        if let Some(child) = self.child.as_mut()
            && let Ok(Some(_)) = child.try_wait()
        {
            exited = true;
        }
        if exited {
            self.child = None;
            self.spawned_at = None;
            self.child_start_deadline = None;
            self.failures = self.failures.saturating_add(1);
            self.fail_waiters("process_exited", "sing-box exited unexpectedly");
            self.schedule_retry_or_fail();
            return;
        }

        if self.child.is_some()
            && self
                .child_start_deadline
                .is_some_and(|deadline| now >= deadline)
        {
            self.stop_child_now();
            self.failures = self.failures.saturating_add(1);
            self.fail_waiters("startup_timeout", "sing-box startup timed out");
            self.schedule_retry_or_fail();
            return;
        }

        if let Some(at) = self.next_retry_at
            && now >= at
        {
            self.next_retry_at = None;
            self.spawn_now();
            return;
        }

        if matches!(self.status, CoreStatus::Starting { .. }) && self.child.is_some() {
            if probe_ready(&self.ready_addr)
                && let Some(c) = self.child.as_ref()
            {
                let pid = c.id();
                let uptime = self.spawned_at.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                self.status = CoreStatus::Running {
                    pid,
                    uptime_secs: uptime,
                };
                self.child_start_deadline = None;
                let waiters = std::mem::take(&mut self.start_waiters);
                for w in waiters {
                    let _ = w
                        .reply
                        .send(ControlResponse::from_status(self.status.clone()));
                }
            }
        } else if matches!(self.status, CoreStatus::Running { .. }) {
            if self.spawned_at.map(|t| t.elapsed().as_secs()).unwrap_or(0) >= STABLE_RESET_SECS {
                self.failures = 0;
            }
            if let Some(c) = self.child.as_ref() {
                let pid = c.id();
                let uptime = self.spawned_at.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                self.status = CoreStatus::Running {
                    pid,
                    uptime_secs: uptime,
                };
            }
        }
    }

    fn tick_interface_watch(&mut self) {
        if self.last_iface_poll.elapsed() < NETLINK_POLL {
            return;
        }
        self.last_iface_poll = Instant::now();
        let now_ms = self.boot_instant.elapsed().as_millis() as u64;
        let iface = netlink::default_interface_name();
        self.debouncer.observe(iface, now_ms, IFACE_DEBOUNCE_MS);
        if !matches!(self.status, CoreStatus::Running { .. }) {
            return;
        }
        // Compare the debounced stable interface against the interface the current
        // child was started with, so a change confirmed during Starting still applies.
        if let Some(stable) = self.debouncer.current()
            && self.spawn_iface.as_deref() != Some(stable)
        {
            self.stop_child_now();
            self.failures = 0;
            self.next_retry_at = None;
            self.spawn_now();
        }
    }
}

fn probe_ready(ready_addr: &str) -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    let addrs: Vec<std::net::SocketAddr> = match ready_addr.to_socket_addrs() {
        Ok(it) => it.collect(),
        Err(_) => return false,
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
            return true;
        }
    }
    false
}

fn handle_stream(stream: UnixStream, tx: mpsc::Sender<ClientMsg>) {
    handle_stream_inner(stream, tx);
}

fn handle_stream_inner(mut stream: UnixStream, tx: mpsc::Sender<ClientMsg>) {
    if stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .is_err()
    {
        return;
    }
    if stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .is_err()
    {
        return;
    }
    let clone = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut reader = io::BufReader::new(clone);
    let req: ControlRequest = match crate::control::read_json_line(&mut reader, 64 * 1024) {
        Ok(r) => r,
        Err(_) => {
            let resp = ControlResponse::from_error(
                SowlError::new("invalid_request", "malformed control request").detail(),
            );
            let _ = crate::control::write_json_line(&mut stream, &resp);
            return;
        }
    };
    let timeout_hint = match &req {
        ControlRequest::Start { timeout_secs, .. }
        | ControlRequest::Restart { timeout_secs, .. } => {
            Duration::from_secs(timeout_secs.saturating_add(20))
        }
        _ => Duration::from_secs(15),
    };
    let (rtx, rrx) = mpsc::sync_channel(1);
    if tx.send((req, rtx)).is_err() {
        return;
    }
    match rrx.recv_timeout(timeout_hint) {
        Ok(resp) => {
            let _ = crate::control::write_json_line(&mut stream, &resp);
        }
        Err(_) => {
            let resp = ControlResponse::from_error(
                SowlError::new("control_timeout", "supervisor did not respond in time").detail(),
            );
            let _ = crate::control::write_json_line(&mut stream, &resp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_supervisor() -> (tempfile::TempDir, Supervisor) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let layout = Layout::new(tmp.path());
        std::fs::create_dir_all(layout.run_dir()).expect("create run dir");
        let sup = Supervisor {
            layout,
            child: None,
            spawned_at: None,
            status: CoreStatus::Stopped,
            failures: 0,
            next_retry_at: None,
            child_start_deadline: None,
            ready_addr: "127.0.0.1:9090".to_string(),
            start_waiters: Vec::new(),
            debouncer: IfaceDebouncer::default(),
            spawn_iface: None,
            last_iface_poll: Instant::now(),
            boot_instant: Instant::now(),
            should_exit: false,
            backoff: BackoffPolicy::default(),
        };
        (tmp, sup)
    }

    #[test]
    fn failed_spawn_stays_failed_without_timers() {
        let (_tmp, mut sup) = test_supervisor();
        let (tx, rx) = mpsc::sync_channel(1);
        sup.child_start_deadline = Some(Instant::now() + Duration::from_secs(10));
        sup.start_waiters.push(StartWaiter {
            reply: tx,
            deadline: Instant::now() + Duration::from_secs(10),
        });
        sup.spawn_now(); // bin/sing-box does not exist -> core_missing
        assert!(matches!(sup.status, CoreStatus::Failed { .. }));
        assert!(sup.child_start_deadline.is_none());
        assert!(sup.next_retry_at.is_none());
        let resp = rx.try_recv().expect("spawn error reported");
        assert_eq!(resp.error.map(|e| e.code), Some("core_missing".to_string()));
        sup.tick_child();
        assert!(matches!(sup.status, CoreStatus::Failed { .. }));
        assert!(sup.child.is_none());
    }

    #[test]
    fn waiter_expires_independently_without_killing_other_waiters() {
        let (_tmp, mut sup) = test_supervisor();
        let (short_tx, short_rx) = mpsc::sync_channel(1);
        let (long_tx, _long_rx) = mpsc::sync_channel(1);
        let now = Instant::now();
        sup.start_waiters.push(StartWaiter {
            reply: short_tx,
            deadline: now,
        });
        sup.start_waiters.push(StartWaiter {
            reply: long_tx,
            deadline: now + Duration::from_secs(30),
        });
        sup.expire_waiters(now);
        assert_eq!(sup.start_waiters.len(), 1);
        let resp = short_rx.try_recv().expect("short waiter error");
        assert_eq!(
            resp.error.map(|e| e.code),
            Some("startup_timeout".to_string())
        );
    }

    #[test]
    fn restart_supersedes_old_start_waiters() {
        let (_tmp, mut sup) = test_supervisor();
        let (old_tx, old_rx) = mpsc::sync_channel(1);
        sup.start_waiters.push(StartWaiter {
            reply: old_tx,
            deadline: Instant::now() + Duration::from_secs(30),
        });
        let (new_tx, new_rx) = mpsc::sync_channel(1);
        sup.handle_request(
            ControlRequest::Restart {
                timeout_secs: 5,
                ready_addr: "127.0.0.1:9090".to_string(),
            },
            new_tx,
        );
        let old_resp = old_rx.try_recv().expect("old waiter notified on restart");
        assert_eq!(
            old_resp.error.map(|e| e.code),
            Some("process_exited".to_string())
        );
        let new_resp = new_rx
            .try_recv()
            .expect("new waiter notified of spawn failure");
        assert_eq!(
            new_resp.error.map(|e| e.code),
            Some("core_missing".to_string())
        );
    }

    #[test]
    fn second_supervisor_exits_when_lock_held() {
        let (_tmp, sup) = test_supervisor();
        let lock = try_acquire_exclusive_lock(&sup.layout.supervisor_lock_file())
            .expect("open lock")
            .expect("acquire first lock");
        assert_eq!(Supervisor::run(sup.layout.clone()), 0);
        drop(lock);
    }
}
