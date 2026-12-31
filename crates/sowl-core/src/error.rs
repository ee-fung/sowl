use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorDetail {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorEnvelope {
    pub error: ErrorDetail,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct SowlError {
    pub code: String,
    pub message: String,
}

impl SowlError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn detail(&self) -> ErrorDetail {
        ErrorDetail {
            code: self.code.clone(),
            message: self.message.clone(),
        }
    }

    pub fn envelope(&self) -> ErrorEnvelope {
        ErrorEnvelope {
            error: self.detail(),
        }
    }

    pub fn core_missing() -> Self {
        Self::new(
            "core_missing",
            "sing-box binary is missing or not executable",
        )
    }

    pub fn config_missing() -> Self {
        Self::new("config_missing", "sing-box config.json is missing")
    }

    pub fn config_invalid() -> Self {
        Self::new("config_invalid", "sing-box configuration check failed")
    }

    pub fn log_missing() -> Self {
        Self::new("log_missing", "startup log does not exist")
    }

    pub fn template_missing() -> Self {
        Self::new("template_missing", "default config template is missing")
    }

    pub fn invalid_version() -> Self {
        Self::new("invalid_version", "target version is not valid semver")
    }

    pub fn update_busy() -> Self {
        Self::new("update_busy", "another update operation is running")
    }

    pub fn backup_missing() -> Self {
        Self::new("backup_missing", "backup binary does not exist")
    }

    pub fn invalid_arch() -> Self {
        Self::new("invalid_arch", "unsupported target architecture")
    }

    pub fn invalid_latest_tag() -> Self {
        Self::new(
            "invalid_latest_tag",
            "latest release tag is not a valid version",
        )
    }

    pub fn check_request_failed() -> Self {
        Self::new(
            "check_request_failed",
            "failed to fetch latest release metadata",
        )
    }

    pub fn download_failed() -> Self {
        Self::new("download_failed", "failed to download release archive")
    }

    pub fn package_invalid() -> Self {
        Self::new(
            "package_invalid",
            "archive does not contain sing-box binary",
        )
    }

    pub fn package_version_mismatch() -> Self {
        Self::new(
            "package_version_mismatch",
            "package binary version does not match target",
        )
    }

    pub fn to_json_line(&self) -> String {
        serde_json::to_string(&self.envelope()).unwrap_or_else(|_| {
            "{\"error\":{\"code\":\"internal\",\"message\":\"serialization failed\"}}".to_string()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_json_matches_contract_order() -> Result<(), serde_json::Error> {
        let s = SowlError::core_missing().to_json_line();
        assert_eq!(
            s,
            "{\"error\":{\"code\":\"core_missing\",\"message\":\"sing-box binary is missing or not executable\"}}"
        );
        Ok(())
    }
}
