use serde::{Deserialize, Serialize};

use crate::error::ErrorDetail;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CoreStatus {
    Stopped,
    Starting { pid: Option<u32> },
    Running { pid: u32, uptime_secs: u64 },
    Restarting { failures: u32, next_retry_secs: u64 },
    Failed { error: String },
}

impl CoreStatus {
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            Self::Starting { .. } | Self::Running { .. } | Self::Restarting { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ControlRequest {
    Status,
    Start {
        timeout_secs: u64,
        ready_addr: String,
    },
    Restart {
        timeout_secs: u64,
        ready_addr: String,
    },
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<CoreStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorDetail>,
}

impl ControlResponse {
    pub fn from_status(status: CoreStatus) -> Self {
        Self {
            ok: true,
            status: Some(status),
            error: None,
        }
    }

    pub fn from_error(detail: ErrorDetail) -> Self {
        Self {
            ok: false,
            status: None,
            error: Some(detail),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_json_shapes_match_contract() -> Result<(), serde_json::Error> {
        assert_eq!(
            serde_json::to_string(&CoreStatus::Stopped)?,
            "{\"state\":\"stopped\"}"
        );
        assert_eq!(
            serde_json::to_string(&CoreStatus::Running {
                pid: 42,
                uptime_secs: 3
            })?,
            "{\"state\":\"running\",\"pid\":42,\"uptime_secs\":3}"
        );
        assert_eq!(
            serde_json::to_string(&CoreStatus::Starting { pid: None })?,
            "{\"state\":\"starting\",\"pid\":null}"
        );
        assert_eq!(
            serde_json::to_string(&CoreStatus::Restarting {
                failures: 2,
                next_retry_secs: 4
            })?,
            "{\"state\":\"restarting\",\"failures\":2,\"next_retry_secs\":4}"
        );
        assert_eq!(
            serde_json::to_string(&CoreStatus::Failed {
                error: "process_exited".to_string()
            })?,
            "{\"state\":\"failed\",\"error\":\"process_exited\"}"
        );
        Ok(())
    }
}
