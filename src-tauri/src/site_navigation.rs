//! Политика встроенной вкладки. Полный URL не включаем в события даже при ошибке.
use serde::Serialize;
use url::{Origin, Url};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Reason {
    Navigation,
    Credentials,
    Scheme,
    Popup,
}

#[derive(Clone, Serialize)]
pub(crate) struct Blocked<'a> {
    id: &'a str,
    reason: Reason,
    address: Option<String>,
}

pub(crate) fn navigation_error(allowed: &Origin, url: &Url) -> Option<Reason> {
    if url.as_str() == "about:blank" {
        return None;
    }
    if !matches!(url.scheme(), "http" | "https") {
        return Some(Reason::Scheme);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Some(Reason::Credentials);
    }
    (url.origin() != *allowed).then_some(Reason::Navigation)
}

impl<'a> Blocked<'a> {
    pub(crate) fn new(id: &'a str, reason: Reason, url: &Url) -> Self {
        // Секреты могут находиться в пути, userinfo, параметрах или фрагменте.
        // Слишком длинный origin пропускаем целиком, чтобы не показать усечённый хост.
        let address = match url.scheme() {
            "http" | "https" => {
                let origin = url.origin().ascii_serialization();
                (origin.len() <= 300).then_some(origin)
            }
            _ if url.as_str() == "about:blank" => Some("about:blank".into()),
            _ => None,
        };
        Self { id, reason, address }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn url(value: &str) -> Url { Url::parse(value).unwrap() }

    #[test]
    fn exact_origin_or_plain_blank_only() {
        let allowed = url("https://docs.example.org/1c/").origin();
        let check = |value| navigation_error(&allowed, &url(value));
        assert_eq!(check("https://DOCS.example.org:443/other?x=1#test"), None);
        assert_eq!(check("about:blank"), None);
        for value in ["https://docs.example.org:8443/", "http://docs.example.org/", "https://sso.example.org/"] {
            assert_eq!(check(value), Some(Reason::Navigation));
        }
        let http = url("http://docs.example.org/").origin();
        assert_eq!(navigation_error(&http, &url("https://docs.example.org/")), Some(Reason::Navigation));
        assert_eq!(check("https://name:password@docs.example.org/"), Some(Reason::Credentials));
        for value in ["about:blank?x", "about:blank#x", "about:srcdoc", "blob:https://docs.example.org/123", "data:text/plain,x", "file:///x"] {
            assert_eq!(check(value), Some(Reason::Scheme));
        }
    }

    #[test]
    fn report_never_contains_url_secrets() {
        let target = url("https://name:password@sso.example.org:8443/path-secret?code=query-secret#fragment-secret");
        let event = Blocked::new("tab1", Reason::Navigation, &target);
        assert_eq!(serde_json::to_value(event).unwrap(), json!({
            "id": "tab1", "reason": "navigation", "address": "https://sso.example.org:8443"
        }));
        let ipv6 = url("https://[2001:db8::1]:9443/private");
        assert_eq!(Blocked::new("x", Reason::Popup, &ipv6).address.as_deref(), Some("https://[2001:db8::1]:9443"));
        for value in ["javascript:void(0)", "data:text/plain,secret", "file:///private", "mailto:test@example.org", "about:blank?code=secret"] {
            assert!(Blocked::new("x", Reason::Popup, &url(value)).address.is_none());
        }
    }

    #[test]
    fn blank_popup_is_reported_as_popup() {
        let event = Blocked::new("tab2", Reason::Popup, &url("about:blank"));
        assert_eq!(serde_json::to_value(event).unwrap(), json!({
            "id":"tab2", "reason":"popup", "address":"about:blank"
        }));
    }
}
