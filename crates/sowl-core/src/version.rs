use semver::Version;

use crate::error::SowlError;

pub fn parse_target_version(raw: &str) -> Result<String, SowlError> {
    let stripped = raw.strip_prefix('v').unwrap_or(raw);
    Version::parse(stripped)
        .map(|v| v.to_string())
        .map_err(|_| SowlError::invalid_version())
}

pub fn default_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "arm") {
        "arm"
    } else if cfg!(target_arch = "x86_64") {
        "amd64"
    } else {
        "386"
    }
}

pub fn resolve_arch(explicit: Option<&str>) -> Result<&'static str, SowlError> {
    match explicit {
        None => Ok(default_arch()),
        Some("arm64") => Ok("arm64"),
        Some("arm") => Ok("arm"),
        Some("amd64") => Ok("amd64"),
        Some("386") => Ok("386"),
        Some(_) => Err(SowlError::invalid_arch()),
    }
}

pub fn parse_release_tag(location: &str) -> Result<String, SowlError> {
    let no_query = location.split(['?', '#']).next().unwrap_or(location);
    let last = no_query
        .split('/')
        .rfind(|seg| !seg.is_empty())
        .ok_or_else(SowlError::invalid_latest_tag)?;
    let stripped = last.strip_prefix('v').unwrap_or(last);
    Version::parse(stripped)
        .map(|v| v.to_string())
        .map_err(|_| SowlError::invalid_latest_tag())
}

pub fn parse_binary_version(stdout: &str) -> Option<String> {
    let first = stdout.lines().next()?;
    let rest = first.strip_prefix("sing-box version ")?;
    let token = rest.split_whitespace().next()?;
    if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    }
}

pub fn is_newer(latest: &str, installed: Option<&str>) -> bool {
    let Ok(latest_v) = Version::parse(latest) else {
        return false;
    };
    match installed {
        None => true,
        Some(cur) => match Version::parse(cur) {
            Ok(cur_v) => latest_v.cmp_precedence(&cur_v).is_gt(),
            Err(_) => cur != latest,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_version_validation() {
        assert_eq!(parse_target_version("1.14.0"), Ok("1.14.0".to_string()));
        assert_eq!(
            parse_target_version("v1.14.0-rc.1"),
            Ok("1.14.0-rc.1".to_string())
        );
        assert!(parse_target_version("1.2.3.4").is_err());
        assert!(parse_target_version("").is_err());
        assert!(parse_target_version("v").is_err());
    }

    #[test]
    fn release_tag_from_location_header() {
        assert_eq!(
            parse_release_tag("https://github.com/SagerNet/sing-box/releases/tag/v1.14.12"),
            Ok("1.14.12".to_string())
        );
        assert_eq!(
            parse_release_tag("/SagerNet/sing-box/releases/tag/v1.14.12/"),
            Ok("1.14.12".to_string())
        );
        assert!(parse_release_tag("https://github.com/").is_err());
    }

    #[test]
    fn binary_version_first_line() {
        assert_eq!(
            parse_binary_version("sing-box version 1.14.12\nEnvironment: ...\n"),
            Some("1.14.12".to_string())
        );
        assert_eq!(parse_binary_version(""), None);
        assert_eq!(parse_binary_version("other version 1.0.0"), None);
    }

    #[test]
    fn semver_newer_handles_prerelease_and_unknown() {
        assert!(is_newer("1.14.1", Some("1.14.0")));
        assert!(!is_newer("1.14.0", Some("1.14.0")));
        assert!(is_newer("1.14.0", Some("1.14.0-rc.1")));
        assert!(is_newer("1.14.0", None));
        assert!(is_newer("1.14.0", Some("custom-build")));
        // Build metadata is ignored by SemVer precedence.
        assert!(!is_newer("1.0.0+2", Some("1.0.0+1")));
        assert!(is_newer("1.0.1+1", Some("1.0.0+9")));
    }

    #[test]
    fn arch_allowlist() {
        assert_eq!(resolve_arch(Some("arm64")), Ok("arm64"));
        assert_eq!(resolve_arch(Some("arm")), Ok("arm"));
        assert!(resolve_arch(Some("armv7")).is_err());
    }
}
