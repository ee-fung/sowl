use serde::{Deserialize, Serialize};

use crate::{
    error::{ErrorDetail, SowlError},
    version::{is_newer, parse_release_tag},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStage {
    Check,
    Download,
    Install,
    Rollback,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum UpdateEvent {
    Checking,
    UpdateAvailable {
        installed: Option<String>,
        latest: String,
    },
    UpToDate {
        installed: String,
        latest: String,
    },
    Downloading {
        target: String,
    },
    Installing {
        target: String,
    },
    Updated {
        version: String,
    },
    RollingBack,
    RolledBack {
        version: Option<String>,
    },
    Failed {
        stage: UpdateStage,
        error: ErrorDetail,
    },
}

impl UpdateEvent {
    pub fn failed(stage: UpdateStage, err: &SowlError) -> Self {
        Self::Failed {
            stage,
            error: err.detail(),
        }
    }

    pub fn is_terminal_success(&self) -> bool {
        matches!(
            self,
            Self::UpdateAvailable { .. }
                | Self::UpToDate { .. }
                | Self::Updated { .. }
                | Self::RolledBack { .. }
        )
    }
}

pub fn release_asset_url(download_base: &str, target: &str, arch: &str) -> String {
    format!(
        "{}/v{target}/sing-box-{target}-android-{arch}.tar.gz",
        download_base.trim_end_matches('/')
    )
}

pub fn decide_check(latest: &str, installed: Option<&str>) -> UpdateEvent {
    if is_newer(latest, installed) {
        UpdateEvent::UpdateAvailable {
            installed: installed.map(str::to_string),
            latest: latest.to_string(),
        }
    } else {
        let cur = installed.unwrap_or(latest).to_string();
        UpdateEvent::UpToDate {
            installed: cur,
            latest: latest.to_string(),
        }
    }
}

pub fn latest_from_location(location: &str) -> Result<String, SowlError> {
    parse_release_tag(location)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_json_field_order() -> Result<(), serde_json::Error> {
        assert_eq!(
            serde_json::to_string(&UpdateEvent::Checking)?,
            "{\"phase\":\"checking\"}"
        );
        assert_eq!(
            serde_json::to_string(&UpdateEvent::Downloading {
                target: "1.14.0".to_string()
            })?,
            "{\"phase\":\"downloading\",\"target\":\"1.14.0\"}"
        );
        let failed = UpdateEvent::failed(UpdateStage::Check, &SowlError::check_request_failed());
        assert_eq!(
            serde_json::to_string(&failed)?,
            "{\"phase\":\"failed\",\"stage\":\"check\",\"error\":{\"code\":\"check_request_failed\",\"message\":\"failed to fetch latest release metadata\"}}"
        );
        Ok(())
    }

    #[test]
    fn asset_url_uses_official_naming() {
        assert_eq!(
            release_asset_url(
                "https://github.com/SagerNet/sing-box/releases/download/",
                "1.14.12",
                "arm"
            ),
            "https://github.com/SagerNet/sing-box/releases/download/v1.14.12/sing-box-1.14.12-android-arm.tar.gz"
        );
    }

    #[test]
    fn decide_check_branches() {
        assert_eq!(
            decide_check("1.14.1", Some("1.14.0")),
            UpdateEvent::UpdateAvailable {
                installed: Some("1.14.0".to_string()),
                latest: "1.14.1".to_string()
            }
        );
        assert_eq!(
            decide_check("1.14.0", Some("1.14.0")),
            UpdateEvent::UpToDate {
                installed: "1.14.0".to_string(),
                latest: "1.14.0".to_string()
            }
        );
    }
}
