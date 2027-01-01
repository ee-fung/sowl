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

/// Returns an HTTP proxy URL for a local sing-box inbound that speaks the HTTP
/// proxy protocol (`mixed` or `http`), or `None` when no such inbound exists.
///
/// Root processes on Android bypass the TUN interface, so update requests need
/// this local proxy to reach the internet through the running core.
pub fn local_proxy_url_from_config_bytes(bytes: &[u8]) -> Option<String> {
    let value = serde_json::from_slice::<serde_json::Value>(bytes).ok()?;
    let inbounds = value.get("inbounds")?.as_array()?;
    for inbound in inbounds {
        let Some(kind) = inbound.get("type").and_then(|t| t.as_str()) else {
            continue;
        };
        if !matches!(kind, "mixed" | "http") {
            continue;
        }
        let Some(port) = inbound.get("listen_port").and_then(|p| p.as_u64()) else {
            continue;
        };
        if !(1..=65535).contains(&port) {
            continue;
        }
        let listen = inbound
            .get("listen")
            .and_then(|l| l.as_str())
            .unwrap_or("127.0.0.1");
        let host = match listen {
            "" | "0.0.0.0" | "::" | "[::]" | "localhost" => "127.0.0.1",
            other => other,
        };
        let host = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]")
        } else {
            host.to_string()
        };
        return Some(format!("http://{host}:{port}"));
    }
    None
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

    #[test]
    fn finds_local_http_capable_proxy_inbound() {
        let cfg = br#"{"inbounds":[
            {"type":"tun","auto_route":true},
            {"type":"mixed","listen":"127.0.0.1","listen_port":7890}
        ]}"#;
        assert_eq!(
            local_proxy_url_from_config_bytes(cfg),
            Some("http://127.0.0.1:7890".to_string())
        );
    }

    #[test]
    fn maps_wildcard_listen_to_loopback_and_skips_non_http_inbounds() {
        let cfg = br#"{"inbounds":[
            {"type":"socks","listen":"0.0.0.0","listen_port":1080},
            {"type":"http","listen":"0.0.0.0","listen_port":8080}
        ]}"#;
        assert_eq!(
            local_proxy_url_from_config_bytes(cfg),
            Some("http://127.0.0.1:8080".to_string())
        );
        assert_eq!(
            local_proxy_url_from_config_bytes(
                br#"{"inbounds":[{"type":"socks","listen_port":1080}]}"#
            ),
            None
        );
        assert_eq!(local_proxy_url_from_config_bytes(b"not json"), None);
    }
}
