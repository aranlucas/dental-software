use super::letters::{PREPARE, RELEASE, change, copies, done, proposal, query, template};
use super::ortho::call;
use super::*;
use std::io::{Cursor, Read};
use zip::ZipArchive;
const API: &str = "/api/letters/word";
async fn word(a: &Router, t: &str, ids: &Value) -> axum::response::Response {
    a.clone()
        .oneshot(
            Request::post(API)
                .header("content-type", "application/json")
                .header("authorization", format!("Bearer {t}"))
                .body(Body::from(json!({"letter_ids":ids}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}
#[tokio::test]
async fn mailing_word_copy_is_an_editable_fixed_three_part_package_with_literal_text_and_page_breaks()
 {
    let (a, t, _) = demo_with_admin().await;
    let reader = demo_staff(&a, &t, "read_only").await;
    change(&a, &t, 1, json!({"address":"12 Main & West"})).await;
    change(&a, &t, 4, json!({"address":"13 Branch Road"})).await;
    let mut q = query(&template(), json!([1, 4]));
    q["draft"]["body"] =
        json!("Dear {name},\nDemo\tletter <w:fldSimple> & 6 > 2\n\nThank you\nÉlodie 梁");
    let req = proposal(&a, &t, &q).await;
    call(&a, &t, PREPARE, req, 200).await;
    let ids = copies(&a, &t).await;
    let response = word(&a, &reader, &ids).await;
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let mut bundle = ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(bundle.len(), 3);
    let mut part = |name: &str| {
        let mut s = String::new();
        bundle
            .by_name(name)
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        s
    };
    assert!(part("[Content_Types].xml").contains("wordprocessingml.document.main+xml"));
    let rels = part("_rels/.rels");
    assert!(rels.contains("word/document.xml"));
    assert!(!rels.contains("External"));
    let content = part("word/document.xml");
    assert!(content.contains("Alex Rivera"));
    assert!(content.contains("Jamie Chen"));
    assert!(content.contains("12 Main &amp; West"));
    assert!(content.contains("Élodie 梁"));
    assert!(content.contains("<w:tab/>"));
    assert!(content.contains("<w:br/>"));
    assert_eq!(content.matches("<w:br w:type=\"page\"/>").count(), 1);
    assert!(content.contains("&lt;w:fldSimple&gt; &amp; 6 &gt; 2"));
    for hidden in [
        "<w:fld",
        "Robin Patel",
        "202-555",
        "penicillin",
        "Appointment History",
        "macroEnabled",
    ] {
        assert!(!content.contains(hidden));
    }
    assert!(archive::encode([("_rels/.rels".into(), vec![1])]).is_err());
    assert!(archive::encode([("[Content_Types].xml".into(), vec![2])]).is_err());
}
#[tokio::test]
async fn mailing_whole_file_is_refused_when_any_address_changes_or_copy_is_withdrawn() {
    let (a, t, _) = demo_with_admin().await;
    for id in [1, 4] {
        change(&a, &t, id, json!({"address":"1 Test Street"})).await;
    }
    let q = query(&template(), json!([1, 4]));
    call(&a, &t, PREPARE, proposal(&a, &t, &q).await, 200).await;
    let ids = copies(&a, &t).await;
    assert_eq!(word(&a, "", &ids).await.status(), 401);
    assert_eq!(word(&a, &t, &json!([ids[0], ids[0]])).await.status(), 422);
    change(&a, &t, 4, json!({"address":"9 Different Road"})).await;
    assert_eq!(word(&a, &t, &ids).await.status(), 409);
    let one = json!([ids[0]]);
    assert_eq!(word(&a, &t, &one).await.status(), 200);
    let mut withdraw = done(one.clone());
    withdraw["action"] = json!("void");
    call(&a, &t, RELEASE, withdraw, 200).await;
    assert_eq!(word(&a, &t, &one).await.status(), 409);
}
