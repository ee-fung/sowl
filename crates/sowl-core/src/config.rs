pub const DEFAULT_READY_ADDR: &str = "127.0.0.1:9090";

/// Extracts a local TCP readiness address from a sing-box config: an API service
/// `listen`/`listen_port` if present, else `experimental.clash_api.external_controller`,
/// else `127.0.0.1:9090`.
pub fn ready_addr_from_config_bytes(bytes: &[u8]) -> String {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return DEFAULT_READY_ADDR.to_string();
    };
    if let Some(services) = value.get("services").and_then(|s| s.as_array()) {
        for svc in services {
            if svc.get("type").and_then(|t| t.as_str()) != Some("api") {
                continue;
            }
            let listen = svc
                .get("listen")
                .and_then(|l| l.as_str())
                .unwrap_or("127.0.0.1");
            let Some(port) = svc.get("listen_port").and_then(|p| p.as_u64()) else {
                continue;
            };
            if (1..=65535).contains(&port) {
                let host = if listen.contains(':') && !listen.starts_with('[') {
                    format!("[{listen}]")
                } else {
                    listen.to_string()
                };
                return format!("{host}:{port}");
            }
        }
    }
    if let Some(ext) = value
        .get("experimental")
        .and_then(|e| e.get("clash_api"))
        .and_then(|c| c.get("external_controller"))
        .and_then(|c| c.as_str())
        && !ext.trim().is_empty()
    {
        return ext.trim().to_string();
    }
    DEFAULT_READY_ADDR.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_api_service_listen_port() {
        let cfg = br#"{"services":[{"type":"api","listen":"127.0.0.1","listen_port":19090}]}"#;
        assert_eq!(ready_addr_from_config_bytes(cfg), "127.0.0.1:19090");
    }

    #[test]
    fn falls_back_to_default_for_invalid_json() {
        assert_eq!(
            ready_addr_from_config_bytes(b"not json"),
            DEFAULT_READY_ADDR
        );
        assert_eq!(ready_addr_from_config_bytes(b"{}"), DEFAULT_READY_ADDR);
    }

    #[test]
    fn supports_ipv6_listen_brackets() {
        let cfg = br#"{"services":[{"type":"api","listen":"::1","listen_port":9090}]}"#;
        assert_eq!(ready_addr_from_config_bytes(cfg), "[::1]:9090");
    }
}
