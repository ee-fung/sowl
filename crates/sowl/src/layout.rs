use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Layout {
    pub data_dir: PathBuf,
}

impl Layout {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.data_dir.join("bin")
    }

    pub fn core_bin(&self) -> PathBuf {
        self.bin_dir().join("sing-box")
    }

    pub fn config_file(&self) -> PathBuf {
        self.data_dir.join("config.json")
    }

    pub fn backup_bin(&self) -> PathBuf {
        self.bin_dir().join("sing-box.bak")
    }

    pub fn run_dir(&self) -> PathBuf {
        self.data_dir.join("run")
    }

    pub fn supervisor_lock_file(&self) -> PathBuf {
        self.run_dir().join("supervise.lock")
    }

    pub fn control_socket(&self) -> PathBuf {
        self.run_dir().join("control.sock")
    }

    pub fn update_lock_file(&self) -> PathBuf {
        self.run_dir().join("update.lock")
    }

    pub fn startup_log(&self) -> PathBuf {
        self.run_dir().join("startup.log")
    }

    pub fn previous_startup_log(&self) -> PathBuf {
        self.run_dir().join("startup.log.1")
    }

    pub fn supervisor_log(&self) -> PathBuf {
        self.run_dir().join("supervisor.log")
    }
}
