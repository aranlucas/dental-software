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
        let source = std::str::from_utf8(&data).unwrap();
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
