use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const DEFAULT_TARGET: &str = "aarch64-linux-android";
const ANDROID_API_LEVEL: &str = "24";
const STATIC_MODULE_FILES: [&str; 6] = [
    "module.prop",
    "customize.sh",
    "emulated-soft-reboot.sh",
    "service.sh",
    "action.sh",
    "uninstall.sh",
];

struct PackageArgs {
    target: Option<String>,
    host: bool,
    skip_webui_build: bool,
    out_dir: PathBuf,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        print_usage();
        return Err("missing subcommand".to_string());
    };
    match cmd.as_str() {
        "package" => {
            let parsed = parse_package_args(&args[1..])?;
            run_package(parsed)
        }
        "-h" | "--help" | "help" => {
            print_usage();
            Ok(())
        }
        other => Err(format!("unknown subcommand: {other}")),
    }
}

fn print_usage() {
    eprintln!(
        "Usage: cargo xtask package [--target <TRIPLE>] [--host] [--skip-webui-build] [--out <DIR>]\n\
         \n\
         Options:\n\
           --target <TRIPLE>  Android Rust target triple (default: {DEFAULT_TARGET})\n\
           --host             Build and package the host binary instead of cross-compiling\n\
           --skip-webui-build Reuse existing target/webui-dist from `npm run build`\n\
           --out <DIR>        Output directory for the module zip (default: dist)"
    );
}

fn parse_package_args(args: &[String]) -> Result<PackageArgs, String> {
    let mut parsed = PackageArgs {
        target: None,
        host: false,
        skip_webui_build: false,
        out_dir: PathBuf::from("dist"),
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--target" => {
                let Some(v) = args.get(i + 1) else {
                    return Err("--target requires a value".to_string());
                };
                parsed.target = Some(v.clone());
                i += 2;
            }
            "--host" => {
                parsed.host = true;
                i += 1;
            }
            "--skip-webui-build" => {
                parsed.skip_webui_build = true;
                i += 1;
            }
            "--out" => {
                let Some(v) = args.get(i + 1) else {
                    return Err("--out requires a value".to_string());
                };
                parsed.out_dir = PathBuf::from(v);
                i += 2;
            }
            other => return Err(format!("unknown package flag: {other}")),
        }
    }
    Ok(parsed)
}

fn workspace_root() -> Result<PathBuf, String> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "cannot locate workspace root".to_string())
}

fn workspace_version(root: &Path) -> Result<String, String> {
    let text = fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("cannot read workspace Cargo.toml: {e}"))?;
    let mut in_workspace_package = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_workspace_package = trimmed == "[workspace.package]";
            continue;
        }
        if in_workspace_package
            && let Some(rest) = trimmed.strip_prefix("version")
            && let Some(value) = rest.trim().strip_prefix('=')
            && let Some(ver) = value.trim().strip_prefix('"')
            && let Some(ver) = ver.strip_suffix('"')
        {
            return Ok(ver.to_string());
        }
    }
    Err("version not found in [workspace.package]".to_string())
}

fn run_npm_build(root: &Path) -> Result<(), String> {
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let status = Command::new(npm)
        .args(["run", "build"])
        .current_dir(root)
        .status()
        .map_err(|e| format!("failed to run npm build: {e}"))?;
    if !status.success() {
        return Err(format!("npm run build failed with {status}"));
    }
    Ok(())
}

fn ndk_host_tag() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else if cfg!(windows) {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    }
}

fn find_ndk() -> Result<PathBuf, String> {
    for var in ["ANDROID_NDK_HOME", "ANDROID_NDK_LATEST_HOME", "NDK_HOME"] {
        if let Ok(dir) = env::var(var) {
            let path = PathBuf::from(dir);
            if path.is_dir() {
                return Ok(path);
            }
        }
    }
    let opt_ndk = PathBuf::from("/opt/android-ndk");
    if opt_ndk.is_dir() {
        return Ok(opt_ndk);
    }
    if let Ok(android_home) = env::var("ANDROID_HOME") {
        let ndk_dir = PathBuf::from(android_home).join("ndk");
        if let Ok(rd) = fs::read_dir(&ndk_dir) {
            let mut versions: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            versions.sort();
            if let Some(found) = versions
                .into_iter()
                .rev()
                .find(|p| p.join("toolchains").join("llvm").join("prebuilt").is_dir())
            {
                return Ok(found);
            }
        }
    }
    Err(
        "Android NDK not found; set ANDROID_NDK_HOME or install NDK under $ANDROID_HOME/ndk"
            .to_string(),
    )
}

fn clang_prefix_for_target(triple: &str) -> Result<&'static str, String> {
    match triple {
        "aarch64-linux-android" => Ok("aarch64-linux-android"),
        "armv7-linux-androideabi" => Ok("armv7a-linux-androideabi"),
        "x86_64-linux-android" => Ok("x86_64-linux-android"),
        "i686-linux-android" => Ok("i686-linux-android"),
        other => Err(format!("unsupported android target: {other}")),
    }
}

fn target_env_key(triple: &str) -> String {
    triple.to_uppercase().replace(['-', '.'], "_")
}

fn build_rust(root: &Path, target: Option<&str>) -> Result<PathBuf, String> {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    if let Some(triple) = target {
        let ndk = find_ndk()?;
        let prebuilt = ndk
            .join("toolchains")
            .join("llvm")
            .join("prebuilt")
            .join(ndk_host_tag())
            .join("bin");
        let prefix = clang_prefix_for_target(triple)?;
        let linker = prebuilt.join(format!("{prefix}{ANDROID_API_LEVEL}-clang"));
        if !linker.is_file() {
            return Err(format!("NDK clang linker not found: {}", linker.display()));
        }
        let ar = prebuilt.join("llvm-ar");
        let mut cmd = Command::new(&cargo);
        cmd.args(["build", "-p", "sowl", "--release", "--target", triple])
            .current_dir(root);
        cmd.env(
            format!("CARGO_TARGET_{}_LINKER", target_env_key(triple)),
            &linker,
        );
        let cc_key = triple.replace('-', "_");
        let cc_clang = linker.to_string_lossy().to_string();
        let ar_str = ar.to_string_lossy().to_string();
        cmd.env(format!("CC_{cc_key}"), &cc_clang);
        cmd.env(format!("AR_{cc_key}"), &ar_str);
        cmd.env(format!("CC_{triple}"), &cc_clang);
        cmd.env(format!("AR_{triple}"), &ar_str);
        let status = cmd
            .status()
            .map_err(|e| format!("failed to run cargo build: {e}"))?;
        if !status.success() {
            return Err(format!("cargo build failed with {status}"));
        }
        return Ok(root
            .join("target")
            .join(triple)
            .join("release")
            .join("sowl"));
    }
    let status = Command::new(&cargo)
        .args(["build", "-p", "sowl", "--release"])
        .current_dir(root)
        .status()
        .map_err(|e| format!("failed to run cargo build: {e}"))?;
    if !status.success() {
        return Err(format!("cargo build failed with {status}"));
    }
    let exe = if cfg!(windows) { "sowl.exe" } else { "sowl" };
    Ok(root.join("target").join("release").join(exe))
}

fn collect_webui_files(
    dir: &Path,
    rel_prefix: &str,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let rd = fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("invalid utf8 path in {}", path.display()))?;
        let rel = if rel_prefix.is_empty() {
            name.to_string()
        } else {
            format!("{rel_prefix}/{name}")
        };
        if path.is_dir() {
            collect_webui_files(&path, &rel, files)?;
        } else {
            let bytes =
                fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            files.insert(format!("webroot/{rel}"), bytes);
        }
    }
    Ok(())
}

fn run_package(args: PackageArgs) -> Result<(), String> {
    let root = workspace_root()?;
    let version = workspace_version(&root)?;
    if !args.skip_webui_build {
        run_npm_build(&root)?;
    }
    let webui_dist = root.join("target").join("webui-dist");
    if !webui_dist.join("index.html").is_file() {
        return Err(format!(
            "webui build output missing: {} (run `npm run build` first)",
            webui_dist.display()
        ));
    }
    let target = if args.host {
        None
    } else {
        Some(
            args.target
                .clone()
                .unwrap_or_else(|| DEFAULT_TARGET.to_string()),
        )
    };
    let binary = build_rust(&root, target.as_deref())?;
    if !binary.is_file() {
        return Err(format!("built binary not found: {}", binary.display()));
    }

    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for name in STATIC_MODULE_FILES {
        let path = root.join("module").join(name);
        let mut text =
            fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if name == "module.prop" {
            let mut content =
                String::from_utf8(text).map_err(|_| "module.prop is not valid utf8".to_string())?;
            let updated: Vec<String> = content
                .lines()
                .map(|line| {
                    if line.starts_with("version=") {
                        format!("version={version}")
                    } else {
                        line.to_string()
                    }
                })
                .collect();
            content = updated.join("\n") + "\n";
            text = content.into_bytes();
        }
        files.insert(name.to_string(), text);
    }
    let config_bytes =
        fs::read(root.join("config.json")).map_err(|e| format!("cannot read config.json: {e}"))?;
    files.insert("config.json".to_string(), config_bytes);
    let bin_bytes = fs::read(&binary).map_err(|e| format!("cannot read built binary: {e}"))?;
    files.insert("bin/sowl".to_string(), bin_bytes);
    collect_webui_files(&webui_dist, "", &mut files)?;

    let mut dirs: BTreeSet<String> = BTreeSet::new();
    for path in files.keys() {
        let mut parts: Vec<&str> = path.split('/').collect();
        parts.pop();
        for i in 1..=parts.len() {
            dirs.insert(parts[..i].join("/"));
        }
    }

    let out_dir = if args.out_dir.is_absolute() {
        args.out_dir.clone()
    } else {
        root.join(&args.out_dir)
    };
    fs::create_dir_all(&out_dir)
        .map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;
    let zip_path = out_dir.join(format!("sowl-{version}.zip"));
    let file = fs::File::create(&zip_path)
        .map_err(|e| format!("cannot create {}: {e}", zip_path.display()))?;
    let mut writer = ZipWriter::new(file);

    for dir in &dirs {
        let opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .unix_permissions(0o755);
        writer
            .add_directory(format!("{dir}/"), opts)
            .map_err(|e| format!("zip directory error: {e}"))?;
    }
    for (path, bytes) in &files {
        let mode = if path == "bin/sowl" || path.ends_with(".sh") {
            0o755
        } else {
            0o644
        };
        let opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(mode);
        writer
            .start_file(path.as_str(), opts)
            .map_err(|e| format!("zip entry error: {e}"))?;
        writer
            .write_all(bytes)
            .map_err(|e| format!("zip write error: {e}"))?;
        println!("  {mode:o}  {path}");
    }
    writer
        .finish()
        .map_err(|e| format!("zip finish error: {e}"))?;

    let size = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or_default();
    println!();
    println!("zip: {} ({} bytes)", zip_path.display(), size);
    Ok(())
}
