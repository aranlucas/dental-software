//! The browser and desktop share a source manifest. Combine adjacent HTTP
//! resources once, preserving JS boundaries without changing any API cache
//! policy. No practice or session data is part of the cached response.
use super::*;
use axum::body::Bytes;
use std::sync::OnceLock;
include!(concat!(env!("OUT_DIR"), "/web.rs"));

struct Bundle {
    path: &'static str,
    mime: &'static str,
    separator: &'static str,
    sources: &'static [(&'static str, &'static str)],
    cached: OnceLock<(Bytes, String)>,
}
impl Bundle {
    const fn new(
        path: &'static str,
        mime: &'static str,
        separator: &'static str,
        sources: &'static [(&'static str, &'static str)],
    ) -> Self {
        Self {
            path,
            mime,
            separator,
            sources,
            cached: OnceLock::new(),
        }
    }
    fn response(&self, h: &HeaderMap) -> Response {
        let (body, tag) = self.cached.get_or_init(|| {
            let data = self
                .sources
                .iter()
                .map(|(_, s)| *s)
                .collect::<Vec<_>>()
                .join(self.separator);
            let tag = format!("\"{}\"", sha256_hex(&data));
            (Bytes::from(data), tag)
        });
        let headers = [
            (header::CACHE_CONTROL, "no-cache"),
            (header::ETAG, tag.as_str()),
        ];
        let matches = h
            .get_all(header::IF_NONE_MATCH)
            .iter()
            .filter_map(|s| s.to_str().ok())
            .flat_map(|s| s.split(','))
            .map(str::trim)
            .any(|s| s == "*" || s.strip_prefix("W/").unwrap_or(s) == tag);
        if matches {
            return (StatusCode::NOT_MODIFIED, headers).into_response();
        }
        (headers, [(header::CONTENT_TYPE, self.mime)], body.clone()).into_response()
    }
}
pub(super) fn routes() -> Router<Db> {
    let mut router = Router::new().route(
        "/",
        get(|| async { ([(header::CACHE_CONTROL, "no-cache")], Html(INDEX)) }),
    );
    for resource in &BUNDLES {
        router = router.route(
            resource.path,
            get(move |h: HeaderMap| async move { resource.response(&h) }),
        );
    }
    router
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn assets_original_manifest_reconstructs_exactly_including_deferred_script_order() {
        let mut original = INDEX.to_owned();
        assert!(BUNDLES.len() >= 2);
        for group in &BUNDLES {
            let tag = |path: &str| {
                if group.mime == "text/css" {
                    format!("<link rel=\"stylesheet\" href=\"{path}\">")
                } else {
                    format!("<script src=\"{path}\"></script>")
                }
            };
            let code = group
                .sources
                .iter()
                .map(|(name, _)| tag(&format!("/{name}")))
                .collect::<String>();
            original = original.replacen(&tag(group.path), &code, 1);
        }
        assert_eq!(original, include_str!("../static/index.html"));
    }
}
