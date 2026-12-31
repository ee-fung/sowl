#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleInfo {
    pub is_inet4: bool,
    pub fwmark: Option<u32>,
    pub fwmask: Option<u32>,
    pub table: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteInfo {
    pub is_inet4: bool,
    pub prefix_len: u8,
    pub table: u32,
    pub oif: Option<u32>,
}

pub fn select_fwmark_default_table(rules: &[RuleInfo]) -> Option<u32> {
    rules
        .iter()
        .find(|r| r.is_inet4 && r.fwmark.is_some() && r.fwmask == Some(0xffff) && r.table != 0)
        .map(|r| r.table)
}

pub fn select_default_iface_in_table(routes: &[RouteInfo], table: u32) -> Option<u32> {
    routes
        .iter()
        .find(|r| r.is_inet4 && r.table == table && r.prefix_len == 0)
        .and_then(|r| r.oif)
}

/// Tracks the last confirmed default interface and only confirms a change
/// once the same new interface has been observed for at least `debounce_ms`.
#[derive(Debug, Default, Clone)]
pub struct IfaceDebouncer {
    confirmed: Option<String>,
    candidate: Option<(String, u64)>,
}

impl IfaceDebouncer {
    pub fn new(initial: Option<String>) -> Self {
        Self {
            confirmed: initial,
            candidate: None,
        }
    }

    pub fn current(&self) -> Option<&str> {
        self.confirmed.as_deref()
    }

    pub fn observe(&mut self, iface: Option<String>, now_ms: u64, debounce_ms: u64) -> bool {
        let Some(name) = iface else {
            self.candidate = None;
            return false;
        };
        if self.confirmed.as_deref() == Some(name.as_str()) {
            self.candidate = None;
            return false;
        }
        match &self.candidate {
            Some((prev, since))
                if prev == &name && now_ms.saturating_sub(*since) >= debounce_ms =>
            {
                self.confirmed = Some(name);
                self.candidate = None;
                true
            }
            Some((prev, _)) if prev == &name => false,
            _ => {
                self.candidate = Some((name, now_ms));
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_android_fwmark_table_and_default_route() {
        let rules = vec![
            RuleInfo {
                is_inet4: true,
                fwmark: Some(0x10063),
                fwmask: Some(0xffff),
                table: 0,
            },
            RuleInfo {
                is_inet4: true,
                fwmark: Some(0x10063),
                fwmask: Some(0xffff),
                table: 1018,
            },
        ];
        assert_eq!(select_fwmark_default_table(&rules), Some(1018));
        let routes = vec![
            RouteInfo {
                is_inet4: true,
                prefix_len: 24,
                table: 1018,
                oif: Some(2),
            },
            RouteInfo {
                is_inet4: true,
                prefix_len: 0,
                table: 1018,
                oif: Some(17),
            },
        ];
        assert_eq!(select_default_iface_in_table(&routes, 1018), Some(17));
    }

    #[test]
    fn debouncer_requires_stability_and_ignores_empty() {
        let mut d = IfaceDebouncer::new(Some("wlan0".to_string()));
        assert!(!d.observe(Some("rmnet0".to_string()), 0, 2000));
        assert!(!d.observe(None, 1000, 2000));
        assert!(!d.observe(Some("rmnet0".to_string()), 2000, 2000));
        assert!(d.observe(Some("rmnet0".to_string()), 4000, 2000));
        assert_eq!(d.current(), Some("rmnet0"));
    }
}
