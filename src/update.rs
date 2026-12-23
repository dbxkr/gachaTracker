//! 새 버전 확인. GitHub 릴리스 목록만 보고, 내려받기와 교체는 사용자가 직접 한다.
use serde_json::Value;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub const API: &str = "https://api.github.com/repos/dbxkr/gachaTracker/releases?per_page=20";
const PAGE: &str = "https://github.com/dbxkr/gachaTracker/releases/tag/v";

/// "1.2.3" 또는 "1.2.3-beta.4". 같은 번호면 정식판이 베타보다 높다.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version(u32, u32, u32, u32);

impl Version {
    pub fn parse(s: &str) -> Option<Self> {
        let (core, beta) = match s.split_once("-beta.") {
            Some((c, b)) => (c, b.parse().ok().filter(|n| *n < u32::MAX)?),
            None => (s, u32::MAX),
        };
        let n: Vec<u32> = core.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
        match n[..] {
            [a, b, c] => Some(Version(a, b, c, beta)),
            _ => None,
        }
    }
    fn is_beta(&self) -> bool {
        self.3 != u32::MAX
    }
    pub fn page(&self) -> String {
        format!("{PAGE}{self}")
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)?;
        if self.is_beta() {
            write!(f, "-beta.{}", self.3)?;
        }
        Ok(())
    }
}

/// 지금보다 새 버전. 베타를 쓰는 사람에게만 베타를 알린다.
pub fn newer(current: &str, releases: &str) -> Option<Version> {
    let now = Version::parse(current)?;
    let list: Value = serde_json::from_str(releases).ok()?;
    list.as_array()?
        .iter()
        .filter(|r| r["draft"] == false && r["assets"].as_array().is_some_and(|a| !a.is_empty()))
        .filter_map(|r| Version::parse(r["tag_name"].as_str()?.strip_prefix('v')?))
        .filter(|v| *v > now && (now.is_beta() || !v.is_beta()))
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picks_right_release() {
        let j = |tags: &[&str]| serde_json::json!(tags.iter().map(|t| serde_json::json!({"tag_name": t, "draft": false, "assets": [1]})).collect::<Vec<_>>()).to_string();
        let n = |cur: &str, tags: &[&str]| newer(cur, &j(tags)).map(|v| v.to_string());
        assert_eq!(n("0.3.0-beta.1", &["v0.3.0-beta.1"]), None);
        assert_eq!(n("0.3.0-beta.1", &["v0.3.0-beta.2", "v0.2.0"]).as_deref(), Some("0.3.0-beta.2"));
        assert_eq!(n("0.3.0-beta.2", &["v0.3.0-beta.10", "v0.3.0"]).as_deref(), Some("0.3.0"));
        assert_eq!(n("0.3.0", &["v0.4.0-beta.1", "v0.3.0"]), None);
        assert_eq!(n("0.9.0", &["v0.10.0", "이상한 태그", "v1"]).as_deref(), Some("0.10.0"));
        assert_eq!(newer("0.1.0", r#"{"message":"rate limit"}"#), None);
        assert_eq!(newer("0.1.0", r#"[{"tag_name":"v0.2.0","draft":false,"assets":[]}]"#), None);
        assert!(Version::parse(CURRENT).is_some());
        assert_eq!(Version::parse("0.3.0-beta.1").unwrap().page(), "https://github.com/dbxkr/gachaTracker/releases/tag/v0.3.0-beta.1");
    }
}
