use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use flate2::read::GzDecoder;
use fs2::FileExt;
use reqwest::StatusCode;
use reqwest::blocking::Client;
use reqwest::redirect::Policy;
use sowl_core::config::local_proxy_url_from_config_bytes;
use sowl_core::error::SowlError;
use sowl_core::protocol::CoreStatus;
use sowl_core::update::{UpdateEvent, UpdateStage, decide_check, release_asset_url};
use sowl_core::version::{parse_target_version, resolve_arch};
use tar::Archive;

use crate::layout::Layout;
use crate::process::{binary_version, copy_atomic, run_config_check};

const MAX_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_BINARY_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug)]
pub struct UpdateFailure {
    pub error: SowlError,
    pub streamed: bool,
}

impl From<SowlError> for UpdateFailure {
    fn from(error: SowlError) -> Self {
        Self {
            error,
            streamed: false,
        }
    }
}

impl UpdateFailure {
    fn in_stream(error: SowlError) -> Self {
        Self {
            error,
            streamed: true,
        }
    }
}

struct StagingGuard {
    path: PathBuf,
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn emit(out: &mut dyn Write, event: &UpdateEvent) -> Result<(), UpdateFailure> {
    crate::control::write_json_line(out, event)
        .map_err(|_| UpdateFailure::from(SowlError::new("io_error", "failed to write output")))
}

fn emit_failed(
    out: &mut dyn Write,
    stage: UpdateStage,
    err: SowlError,
) -> Result<(), UpdateFailure> {
    let event = UpdateEvent::failed(stage, &err);
    emit(out, &event).map_err(|e| UpdateFailure::in_stream(e.error))?;
    Err(UpdateFailure::in_stream(err))
}

fn acquire_update_lock(layout: &Layout) -> Result<File, SowlError> {
    fs::create_dir_all(layout.run_dir())
        .map_err(|_| SowlError::new("run_dir_unavailable", "failed to prepare run directory"))?;
    let path = layout.update_lock_file();
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|_| SowlError::new("io_error", "failed to open update lock"))?;
    match FileExt::try_lock_exclusive(&file) {
        Ok(()) => Ok(file),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Err(SowlError::update_busy()),
        Err(_) => Err(SowlError::new("io_error", "failed to lock update state")),
    }
}

/// Root traffic bypasses the Android TUN interface, so prefer the local
/// sing-box mixed/http inbound when the core is running.
fn local_proxy_url(layout: &Layout) -> Option<String> {
    let bytes = fs::read(layout.config_file()).ok()?;
    let proxy = local_proxy_url_from_config_bytes(&bytes)?;
    let addr = proxy.strip_prefix("http://")?.parse::<SocketAddr>().ok()?;
    TcpStream::connect_timeout(&addr, Duration::from_millis(500)).ok()?;
    Some(proxy)
}

fn build_client(timeout: Duration, redirect: Policy, proxy: Option<&str>) -> Option<Client> {
    let mut builder = Client::builder()
        .timeout(timeout)
        .redirect(redirect)
        .no_proxy();
    if let Some(proxy) = proxy {
        builder = builder.proxy(reqwest::Proxy::all(proxy).ok()?);
    }
    builder.build().ok()
}

pub fn check_latest(
    layout: &Layout,
    latest_url: &str,
    out: &mut dyn Write,
) -> Result<(), UpdateFailure> {
    let _guard = acquire_update_lock(layout)?;
    emit(out, &UpdateEvent::Checking)?;

    let proxy = local_proxy_url(layout);
    let Some(client) = build_client(Duration::from_secs(30), Policy::none(), proxy.as_deref())
    else {
        return emit_failed(out, UpdateStage::Check, SowlError::check_request_failed());
    };

    let resp = match client.get(latest_url).send() {
        Ok(r) => r,
        Err(_) => return emit_failed(out, UpdateStage::Check, SowlError::check_request_failed()),
    };
    if !resp.status().is_redirection() {
        return emit_failed(out, UpdateStage::Check, SowlError::check_request_failed());
    }
    let location = resp
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let Some(location) = location else {
        return emit_failed(out, UpdateStage::Check, SowlError::check_request_failed());
    };
    let latest = match sowl_core::update::latest_from_location(&location) {
        Ok(v) => v,
        Err(e) => return emit_failed(out, UpdateStage::Check, e),
    };
    let installed = binary_version(&layout.core_bin());
    let event = decide_check(&latest, installed.as_deref());
    emit(out, &event)
}

pub struct ApplyOptions<'a> {
    pub version: &'a str,
    pub download_base: &'a str,
    pub arch: Option<&'a str>,
}

/// Returns `(was_active, had_supervisor)` only when we know for sure and, if a
/// supervisor existed, have stopped it and verified its lock is released.
fn ensure_core_stopped_if_present(layout: &Layout) -> Result<(bool, bool), SowlError> {
    let Some(status) = crate::app::query_status_strict(layout)? else {
        return Ok((false, false));
    };
    let was_active = status.is_active();
    crate::app::stop_supervisor_and_wait(layout)?;
    Ok((was_active, true))
}

pub fn apply_update(
    layout: &Layout,
    opts: &ApplyOptions<'_>,
    start_core: &dyn Fn(&Layout) -> Result<CoreStatus, SowlError>,
    out: &mut dyn Write,
) -> Result<(), UpdateFailure> {
    // Pre-flight order: version -> core exists -> update lock -> arch -> stream.
    let target = parse_target_version(opts.version)?;
    if !layout.core_bin().is_file() {
        return Err(SowlError::core_missing().into());
    }
    let _guard = acquire_update_lock(layout)?;
    let arch = resolve_arch(opts.arch)?;

    emit(
        out,
        &UpdateEvent::Downloading {
            target: target.clone(),
        },
    )?;

    let staged = layout.bin_dir().join(".sing-box.new");
    let _staging_guard = StagingGuard {
        path: staged.clone(),
    };
    let _ = fs::remove_file(&staged);

    let url = release_asset_url(opts.download_base, &target, arch);
    let proxy = local_proxy_url(layout);
    if let Err(e) = download_and_extract(&url, &staged, proxy.as_deref()) {
        let err = if e.code == "download_failed" {
            SowlError::download_failed()
        } else {
            SowlError::package_invalid()
        };
        return emit_failed(out, UpdateStage::Download, err);
    }

    let got = binary_version(&staged);
    if got.as_deref() != Some(target.as_str()) {
        return emit_failed(
            out,
            UpdateStage::Download,
            SowlError::package_version_mismatch(),
        );
    }

    if run_config_check(&staged, &layout.data_dir, &layout.config_file(), None).is_err() {
        return emit_failed(out, UpdateStage::Install, SowlError::config_invalid());
    }

    emit(
        out,
        &UpdateEvent::Installing {
            target: target.clone(),
        },
    )?;

    let (was_active, had_supervisor) = match ensure_core_stopped_if_present(layout) {
        Ok(pair) => pair,
        Err(err) => return emit_failed(out, UpdateStage::Install, err),
    };
    let _ = had_supervisor;

    let backup_tmp = layout.bin_dir().join(".sing-box.bak.tmp");
    if copy_atomic(&layout.core_bin(), &backup_tmp, &layout.backup_bin(), 0o755).is_err() {
        let _ = fs::remove_file(&backup_tmp);
        return emit_failed(
            out,
            UpdateStage::Install,
            SowlError::new("backup_failed", "failed to back up current binary"),
        );
    }

    if fs::rename(&staged, layout.core_bin()).is_err() {
        return emit_failed(
            out,
            UpdateStage::Install,
            SowlError::new("replace_failed", "failed to replace core binary"),
        );
    }

    if was_active && start_core(layout).is_err() {
        return emit_failed(
            out,
            UpdateStage::Install,
            SowlError::new("start_failed", "failed to start updated core"),
        );
    }

    emit(out, &UpdateEvent::Updated { version: target })
}

pub fn rollback_update(
    layout: &Layout,
    start_core: &dyn Fn(&Layout) -> Result<CoreStatus, SowlError>,
    out: &mut dyn Write,
) -> Result<(), UpdateFailure> {
    if !layout.backup_bin().is_file() {
        return Err(SowlError::backup_missing().into());
    }
    let _guard = acquire_update_lock(layout)?;

    emit(out, &UpdateEvent::RollingBack)?;

    let (was_active, _) = match ensure_core_stopped_if_present(layout) {
        Ok(pair) => pair,
        Err(err) => return emit_failed(out, UpdateStage::Rollback, err),
    };

    let tmp = layout.bin_dir().join(".sing-box.rollback");
    if copy_atomic(&layout.backup_bin(), &tmp, &layout.core_bin(), 0o755).is_err() {
        let _ = fs::remove_file(&tmp);
        return emit_failed(
            out,
            UpdateStage::Rollback,
            SowlError::new("restore_failed", "failed to restore backup binary"),
        );
    }

    if was_active && start_core(layout).is_err() {
        return emit_failed(
            out,
            UpdateStage::Rollback,
            SowlError::new("start_failed", "failed to start core after rollback"),
        );
    }

    let version = binary_version(&layout.core_bin());
    emit(out, &UpdateEvent::RolledBack { version })
}

fn download_and_extract(url: &str, staged: &Path, proxy: Option<&str>) -> Result<(), SowlError> {
    let client = build_client(Duration::from_secs(60), Policy::limited(10), proxy)
        .ok_or_else(SowlError::download_failed)?;
    let resp = client
        .get(url)
        .send()
        .map_err(|_| SowlError::download_failed())?;
    if resp.status() != StatusCode::OK {
        return Err(SowlError::download_failed());
    }
    let mut bytes = Vec::new();
    resp.take(MAX_ARCHIVE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SowlError::download_failed())?;
    if bytes.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err(SowlError::package_invalid());
    }
    extract_sing_box(&bytes, staged)
}

fn extract_sing_box(archive_bytes: &[u8], staged: &Path) -> Result<(), SowlError> {
    let decoder = GzDecoder::new(archive_bytes);
    let mut archive = Archive::new(decoder);
    let mut candidate: Option<Vec<u8>> = None;

    {
        let entries = archive
            .entries()
            .map_err(|_| SowlError::package_invalid())?;
        for entry in entries {
            let mut entry = entry.map_err(|_| SowlError::package_invalid())?;
            let etype = entry.header().entry_type();
            if etype.is_dir() {
                continue;
            }
            if !etype.is_file() {
                return Err(SowlError::package_invalid());
            }
            let path = entry
                .path()
                .map_err(|_| SowlError::package_invalid())?
                .into_owned();
            if !safe_relative_path(&path) {
                return Err(SowlError::package_invalid());
            }
            if path.file_name() == Some(OsStr::new("sing-box")) && candidate.is_none() {
                let mut data = Vec::new();
                (&mut entry)
                    .take(MAX_BINARY_BYTES + 1)
                    .read_to_end(&mut data)
                    .map_err(|_| SowlError::package_invalid())?;
                if data.is_empty() || data.len() as u64 > MAX_BINARY_BYTES {
                    return Err(SowlError::package_invalid());
                }
                candidate = Some(data);
            } else {
                // Consume remaining entry bytes so tar header checksums and stream framing
                // are validated all the way through.
                io::copy(&mut (&mut entry).take(MAX_ARCHIVE_BYTES), &mut io::sink())
                    .map_err(|_| SowlError::package_invalid())?;
            }
        }
    }

    // Drain the gzip decoder past tar end markers to EOF so CRC32 / ISIZE trailer
    // validation runs and truncated archives are rejected.
    let mut tail_decoder = archive.into_inner();
    let drained =
        io::copy(&mut tail_decoder, &mut io::sink()).map_err(|_| SowlError::package_invalid())?;
    if drained > MAX_ARCHIVE_BYTES {
        return Err(SowlError::package_invalid());
    }

    let data = candidate.ok_or_else(SowlError::package_invalid)?;
    if let Some(parent) = staged.parent() {
        fs::create_dir_all(parent).map_err(|_| SowlError::package_invalid())?;
    }
    fs::write(staged, &data).map_err(|_| SowlError::package_invalid())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(staged, fs::Permissions::from_mode(0o755))
            .map_err(|_| SowlError::package_invalid())?;
    }
    Ok(())
}

fn safe_relative_path(path: &Path) -> bool {
    let mut saw_normal = false;
    for comp in path.components() {
        match comp {
            Component::Normal(_) => saw_normal = true,
            Component::CurDir => {}
            _ => return false,
        }
    }
    saw_normal
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_pkg(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            for (name, content) in files {
                let mut hdr = tar::Header::new_gnu();
                hdr.set_size(content.len() as u64);
                hdr.set_mode(0o755);
                hdr.set_cksum();
                builder
                    .append_data(&mut hdr, *name, *content)
                    .expect("append data");
            }
            builder.finish().expect("finish tar");
        }
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(&tar_bytes).expect("write gz");
        enc.finish().expect("finish gz")
    }

    #[test]
    fn valid_nested_archive_extracts() {
        let pkg = make_pkg(&[
            ("pkg-1.0.0/sing-box", b"binary"),
            ("pkg-1.0.0/LICENSE", b"license"),
        ]);
        let tmp = tempfile::tempdir().expect("tempdir");
        let staged = tmp.path().join("out/sing-box");
        extract_sing_box(&pkg, &staged).expect("extract ok");
        assert_eq!(fs::read(&staged).expect("read staged"), b"binary");
    }

    #[test]
    fn truncated_gzip_trailer_is_rejected_without_staging_file() {
        let mut pkg = make_pkg(&[("pkg/sing-box", b"binary")]);
        pkg.truncate(pkg.len() - 8);
        let tmp = tempfile::tempdir().expect("tempdir");
        let staged = tmp.path().join("out/sing-box");
        let err = extract_sing_box(&pkg, &staged).expect_err("truncated trailer must fail");
        assert_eq!(err.code, "package_invalid");
        assert!(!staged.exists(), "staging file must not be written");
    }

    #[test]
    fn path_predicate_rejects_parent_and_absolute() {
        assert!(!safe_relative_path(Path::new("../sing-box")));
        assert!(!safe_relative_path(Path::new("/sing-box")));
        assert!(!safe_relative_path(Path::new("pkg/../../sing-box")));
        assert!(!safe_relative_path(Path::new("")));
        assert!(safe_relative_path(Path::new("pkg/sing-box")));
        assert!(safe_relative_path(Path::new("./pkg/sing-box")));
    }

    #[test]
    fn symlink_entry_is_rejected() {
        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            let mut hdr = tar::Header::new_gnu();
            hdr.set_entry_type(tar::EntryType::Symlink);
            hdr.set_size(0);
            hdr.set_mode(0o777);
            hdr.set_cksum();
            builder
                .append_link(&mut hdr, "pkg/sing-box", "/bin/sh")
                .expect("append symlink");
            builder.finish().expect("finish tar");
        }
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(&tar_bytes).expect("write gz");
        let pkg = enc.finish().expect("finish gz");
        let tmp = tempfile::tempdir().expect("tempdir");
        let staged = tmp.path().join("out/sing-box");
        let err = extract_sing_box(&pkg, &staged).expect_err("symlink must fail");
        assert_eq!(err.code, "package_invalid");
        assert!(!staged.exists());
    }
}
