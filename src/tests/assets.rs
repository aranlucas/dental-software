//! The browser loads these before sign-in, including when the server runs
//! inside the desktop bridge. Catch missing handlers and misrouted styles.
use super::*;

#[tokio::test]
async fn assets_for_staff_and_portal_are_served_exactly_as_linked() {
    let (a, _, _) = demo_with_admin().await;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("static");
    for path in [
        "/",
        "/portal.html",
        "/welcome.html",
        "/specialist.html",
        "/survey.html",
    ] {
        let response = a
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), 200, "{path}");
        let data = response.into_body().collect().await.unwrap().to_bytes();
        // The desktop still references the individual modules. Exercise them
        // all, then compare the actual browser payload in the next test.
        let source = if path == "/" {
            include_str!("../../static/index.html")
        } else {
            std::str::from_utf8(&data).unwrap()
        };
        for (tag, attr, mime) in [
            ("<script ", "src=\"", "text/javascript"),
            ("<link rel=\"stylesheet\"", "href=\"", "text/css"),
        ] {
            let mut count = 0;
            for link in source.split(tag).skip(1) {
                let tag = link.split_once('>').unwrap().0;
                let route = tag.split_once(attr).unwrap().1.split_once('"').unwrap().0;
                let file = route.strip_prefix('/').unwrap();
                assert!(
                    !file.contains("..") && !file.contains('/'),
                    "Invalid asset {route}"
                );
                let result = a
                    .clone()
                    .oneshot(Request::get(route).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                assert_eq!(result.status(), 200, "{path} needs {route}");
                let content = result.headers()[header::CONTENT_TYPE].to_str().unwrap();
                assert!(content.starts_with(mime), "{route} served as {content}");
                let served = result.into_body().collect().await.unwrap().to_bytes();
                let written = std::fs::read(root.join(file)).unwrap();
                assert!(
                    !served.is_empty() && *served == written,
                    "{path} served the wrong content for {route}"
                );
                count += 1;
            }
            assert!(count > 0, "No {mime} resources on {path}");
        }
    }
}
#[tokio::test]
async fn assets_public_groups_revalidate_without_caching_private_state() {
    let (a, t, _) = demo_with_admin().await;
    let response = a
        .clone()
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let data = response.into_body().collect().await.unwrap().to_bytes();
    let page = std::str::from_utf8(&data).unwrap();
    let mut groups = 0;
    let mut scripts = 0;
    let mut styles = 0;
    for (tag, attr, separator, mime) in [
        ("<script ", "src=\"", "\n;\n", "text/javascript"),
        ("<link rel=\"stylesheet\"", "href=\"", "\n", "text/css"),
    ] {
        let mut unpacked = Vec::new();
        for entry in page.split(tag).skip(1) {
            let path = entry.split_once(attr).unwrap().1.split_once('"').unwrap().0;
            let response = a
                .clone()
                .oneshot(Request::get(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), 200, "{path}");
            let headers = response.headers().clone();
            assert_eq!(headers[header::CONTENT_TYPE], mime);
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            unpacked.push(std::str::from_utf8(&bytes).unwrap().to_owned());
            if mime == "text/css" {
                styles += 1
            } else {
                scripts += 1
            }
            if !path.starts_with("/staff-") {
                continue;
            }
            groups += 1;
            assert_eq!(headers[header::CACHE_CONTROL], "no-cache");
            let valid = headers[header::ETAG].to_str().unwrap();
            assert_eq!(
                valid,
                format!("\"{}\"", sha256_hex(unpacked.last().unwrap()))
            );
            let mut req = Request::get(path);
            for value in ["\"old\"".to_owned(), format!("W/{valid}")] {
                req = req.header(header::IF_NONE_MATCH, value);
            }
            let cached = a
                .clone()
                .oneshot(req.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(cached.status(), 304);
            assert_eq!(cached.headers()[header::ETAG], valid);
            assert!(
                cached
                    .into_body()
                    .collect()
                    .await
                    .unwrap()
                    .to_bytes()
                    .is_empty()
            );
            let changed = a
                .clone()
                .oneshot(
                    Request::get(path)
                        .header(header::IF_NONE_MATCH, "\"different\"")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(changed.status(), 200);
            assert_eq!(
                changed.into_body().collect().await.unwrap().to_bytes(),
                bytes
            );
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("static");
        let expected = include_str!("../../static/index.html")
            .split(tag)
            .skip(1)
            .map(|entry| {
                let path = entry.split_once(attr).unwrap().1.split_once('"').unwrap().0;
                std::fs::read_to_string(src.join(path.trim_start_matches('/'))).unwrap()
            })
            .collect::<Vec<_>>()
            .join(separator);
        assert!(
            unpacked.join(separator) == expected,
            "{mime} source changed in transit"
        );
    }
    assert!(
        groups >= 2 && scripts + styles <= 10,
        "{groups} bundles, {scripts} scripts and {styles} styles"
    );
    let private = a
        .oneshot(
            Request::get("/api/state")
                .header(header::AUTHORIZATION, format!("Bearer {t}"))
                .header(header::IF_NONE_MATCH, "*")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(private.status(), 200);
    assert_eq!(private.headers()[header::CACHE_CONTROL], "no-store");
    assert!(!private.headers().contains_key(header::ETAG));
}
