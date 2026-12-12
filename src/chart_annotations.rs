//! Immutable annotations on a captured chart context. Client SVG/HTML is never stored.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Frame {
    patient_id: i64,
    view: String,
    dentition: String,
    layers: Vec<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Point {
    x: f64,
    y: f64,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stroke {
    color: String,
    width: f64,
    points: Vec<Point>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Label {
    x: f64,
    y: f64,
    color: String,
    text: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Capture {
    frame: Frame,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    frame: Frame,
    fingerprint: String,
    strokes: Vec<Stroke>,
    labels: Vec<Label>,
    note: String,
}
fn color(s: &str) -> bool {
    ["red", "blue", "green", "black"].contains(&s)
}
fn point(x: f64, y: f64) -> bool {
    x.is_finite() && y.is_finite() && (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)
}
fn context(c: &Connection, mut frame: Frame) -> ApiResult<Value> {
    if !["mouth", "rows"].contains(&frame.view.as_str())
        || !["permanent", "mixed", "primary"].contains(&frame.dentition.as_str())
    {
        return Err(bad("Unknown chart coordinate frame"));
    }
    let mut seen = HashSet::new();
    if frame.layers.iter().any(|x| {
        !["planned", "completed", "existing", "referred"].contains(&x.as_str())
            || !seen.insert(x.clone())
    }) {
        return Err(bad("Invalid procedure layers"));
    }
    frame.layers.sort();
    let p = record(c, "patients", frame.patient_id)?;
    let mut result = json!({"renderer":"schematic-v1","frame":frame,"patient":{"id":p["id"],"name":p["name"],"dob":p["dob"]}});
    for kind in [
        "tooth_findings",
        "procedures",
        "tooth_positions",
        "tooth_visibility",
    ] {
        let mut records: Vec<Value> = list(c, kind)?
            .into_iter()
            .filter(|v| v["patient_id"] == p["id"])
            .collect();
        records.sort_by_key(|v| v["id"].as_i64().unwrap_or(0));
        result[kind] = json!(records);
    }
    if result.to_string().len() > 1_000_000 {
        return Err(bad("Chart context exceeds capture limit"));
    }
    Ok(result)
}
fn fingerprint(v: &Value) -> String {
    format!("{:x}", Sha256::digest(v.to_string().as_bytes()))
}
pub(super) async fn capture(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Capture>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let snapshot = context(&c, q.frame)?;
    Ok(Json(
        json!({"fingerprint":fingerprint(&snapshot),"snapshot":snapshot}),
    ))
}
pub(super) fn validate(v: &Value) -> ApiResult<()> {
    if !v["snapshot"].is_object()
        || v["fingerprint"].as_str() != Some(fingerprint(&v["snapshot"]).as_str())
    {
        return Err(bad("Invalid annotation snapshot"));
    }
    Ok(())
}
fn validate_marks(strokes: &[Stroke], labels: &[Label], note: &str) -> ApiResult<()> {
    if strokes.len() > 100
        || labels.len() > 50
        || strokes.is_empty() && labels.is_empty()
        || note.trim().is_empty()
        || note.len() > 2000
    {
        return Err(bad("Provide drawing/text and a note within capture limits"));
    }
    let mut total = 0;
    for stroke in strokes {
        total += stroke.points.len();
        if !(2..=2048).contains(&stroke.points.len())
            || total > 10000
            || !color(&stroke.color)
            || !stroke.width.is_finite()
            || !(1.0..=8.0).contains(&stroke.width)
            || stroke.points.iter().any(|p| !point(p.x, p.y))
        {
            return Err(bad("Invalid or oversized drawing stroke"));
        }
    }
    for label in labels {
        if !point(label.x, label.y)
            || !color(&label.color)
            || label.text.trim().is_empty()
            || label.text.len() > 500
        {
            return Err(bad("Invalid chart text label"));
        }
    }
    Ok(())
}
pub(super) async fn save_annotation(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Save>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    validate_marks(&q.strokes, &q.labels, &q.note)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let patient_id = q.frame.patient_id;
    let snapshot = context(&tx, q.frame)?;
    let hash = fingerprint(&snapshot);
    if hash != q.fingerprint {
        return Err(conflict(
            "Chart changed since capture; start a new annotation on the updated chart",
        ));
    }
    let actor = auth::current_actor().map(|a| json!({"id":a.id,"name":a.name,"role":a.role}));
    let item = insert(
        &tx,
        "chart_annotations",
        json!({"patient_id":patient_id,"snapshot":snapshot,"fingerprint":hash,"strokes":q.strokes,"labels":q.labels,"note":q.note.trim(),"actor":actor}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Revision {
    patient_id: i64,
    fingerprint: String,
    operation: String,
    reason: String,
    #[serde(default)]
    strokes: Vec<Stroke>,
    #[serde(default)]
    labels: Vec<Label>,
    #[serde(default)]
    note: String,
}
// A correction annotates the same historical chart. A new clinical context requires capture.
pub(super) async fn revise(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(q): Json<Revision>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    if !["correct", "void"].contains(&q.operation.as_str())
        || q.reason.trim().is_empty()
        || q.reason.len() > 2000
    {
        return Err(bad("Correction or void requires a reason up to 2000 bytes"));
    }
    if q.operation == "correct" {
        validate_marks(&q.strokes, &q.labels, &q.note)?;
    } else if !q.strokes.is_empty() || !q.labels.is_empty() || !q.note.is_empty() {
        return Err(bad("Void cannot replace annotation content"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let prior = record(&tx, "chart_annotations", id)?;
    validate(&prior)?;
    if prior["patient_id"] != q.patient_id || prior["fingerprint"] != q.fingerprint {
        return Err(conflict(
            "Annotation patient or captured context does not match",
        ));
    }
    if prior["operation"] == "void"
        || list(&tx, "chart_annotations")?
            .iter()
            .any(|a| a["supersedes_id"] == id)
    {
        return Err(conflict(
            "Annotation has already been corrected or voided; reload its history",
        ));
    }
    let actor = auth::current_actor().map(|a| json!({"id":a.id,"name":a.name,"role":a.role}));
    let mut next = json!({"patient_id":q.patient_id,"snapshot":prior["snapshot"],"fingerprint":prior["fingerprint"],"strokes":prior["strokes"],"labels":prior["labels"],"note":prior["note"],"supersedes_id":id,"root_id":prior["root_id"].as_i64().unwrap_or(id),"operation":q.operation,"reason":q.reason.trim(),"actor":actor});
    if q.operation == "correct" {
        next["strokes"] = json!(q.strokes);
        next["labels"] = json!(q.labels);
        next["note"] = json!(q.note.trim());
    }
    let item = insert(&tx, "chart_annotations", next)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
/// Recheck correction status at export time while retaining the original snapshot.
pub(super) async fn export_context(
    State(db): State<Db>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let saved = record(&c, "chart_annotations", id)?;
    let successor = list(&c, "chart_annotations")?
        .into_iter()
        .find(|v| v["supersedes_id"] == id);
    let status = if saved["operation"] == "void" {
        "void"
    } else if successor.is_some() {
        "superseded"
    } else {
        "current"
    };
    Ok(Json(
        json!({"annotation":saved,"status":status,"successor_id":successor.map(|v| v["id"].clone()),"checked_at":Utc::now().to_rfc3339()}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn frame(id: i64) -> Frame {
        Frame {
            patient_id: id,
            view: "mouth".into(),
            dentition: "mixed".into(),
            layers: vec!["planned".into()],
        }
    }
    fn payload(frame: Frame, hash: String) -> Save {
        Save {
            frame,
            fingerprint: hash,
            strokes: vec![Stroke {
                color: "red".into(),
                width: 2.0,
                points: vec![Point { x: 0.1, y: 0.2 }, Point { x: 0.2, y: 0.3 }],
            }],
            labels: vec![],
            note: "Fictional annotation".into(),
        }
    }
    #[tokio::test]
    async fn saved_context_is_immutable_and_changed_charts_reject_stale_drawings() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Capture patient"})));
        let id = p["id"].as_i64().unwrap();
        let db = Arc::new(Mutex::new(c));
        let Json(captured) = ok(capture(
            State(db.clone()),
            HeaderMap::new(),
            Json(Capture { frame: frame(id) }),
        )
        .await);
        let hash = captured["fingerprint"].as_str().unwrap().to_string();
        let (_, Json(saved)) = ok(save_annotation(
            State(db.clone()),
            HeaderMap::new(),
            Json(payload(frame(id), hash.clone())),
        )
        .await);
        {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "tooth_findings",
                json!({"patient_id":id,"tooth":"4","finding":"missing","surfaces":"","observed_date":"2020-01-01"}),
            ));
        }
        assert!(
            save_annotation(
                State(db.clone()),
                HeaderMap::new(),
                Json(payload(frame(id), hash))
            )
            .await
            .is_err()
        );
        let Json(exported) =
            ok(export_context(State(db.clone()), Path(saved["id"].as_i64().unwrap())).await);
        assert_eq!(exported["status"], "current");
        assert_eq!(exported["annotation"]["snapshot"], captured["snapshot"]);
        assert!(
            export_context(State(db.clone()), Path(99999))
                .await
                .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "chart_annotations")), vec![saved.clone()]);
        assert_eq!(saved["snapshot"], captured["snapshot"]);
        assert_eq!(saved["snapshot"]["tooth_findings"], json!([]));
    }
    #[tokio::test]
    async fn corrections_and_voids_preserve_original_and_reject_forks() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Correction patient"})));
        let id = p["id"].as_i64().unwrap();
        let hash = fingerprint(&ok(context(&c, frame(id))));
        let db = Arc::new(Mutex::new(c));
        let (_, Json(original)) = ok(save_annotation(
            State(db.clone()),
            HeaderMap::new(),
            Json(payload(frame(id), hash.clone())),
        )
        .await);
        let original_id = original["id"].as_i64().unwrap();
        let request = |operation: &str| Revision {
            patient_id: id,
            fingerprint: hash.clone(),
            operation: operation.into(),
            reason: "Recorded in error".into(),
            strokes: vec![],
            labels: if operation == "correct" {
                vec![Label {
                    x: 0.2,
                    y: 0.3,
                    color: "blue".into(),
                    text: "Corrected label".into(),
                }]
            } else {
                vec![]
            },
            note: if operation == "correct" {
                "Corrected note".into()
            } else {
                String::new()
            },
        };
        let mut wrong = request("correct");
        wrong.patient_id += 1;
        assert!(
            revise(
                State(db.clone()),
                Path(original_id),
                HeaderMap::new(),
                Json(wrong)
            )
            .await
            .is_err()
        );
        let (_, Json(corrected)) = ok(revise(
            State(db.clone()),
            Path(original_id),
            HeaderMap::new(),
            Json(request("correct")),
        )
        .await);
        assert_eq!(corrected["snapshot"], original["snapshot"]);
        assert_eq!(corrected["supersedes_id"], original_id);
        assert_eq!(corrected["root_id"], original_id);
        assert_eq!(corrected["note"], "Corrected note");
        assert!(
            revise(
                State(db.clone()),
                Path(original_id),
                HeaderMap::new(),
                Json(request("void"))
            )
            .await
            .is_err()
        );
        let correction_id = corrected["id"].as_i64().unwrap();
        let (_, Json(voided)) = ok(revise(
            State(db.clone()),
            Path(correction_id),
            HeaderMap::new(),
            Json(request("void")),
        )
        .await);
        assert_eq!(voided["labels"], corrected["labels"]);
        assert_eq!(voided["root_id"], original_id);
        assert_eq!(voided["operation"], "void");
        assert!(
            revise(
                State(db.clone()),
                Path(voided["id"].as_i64().unwrap()),
                HeaderMap::new(),
                Json(request("correct"))
            )
            .await
            .is_err()
        );
        for (record_id, expected_status, successor) in [
            (original_id, "superseded", corrected["id"].clone()),
            (correction_id, "superseded", voided["id"].clone()),
            (voided["id"].as_i64().unwrap(), "void", Value::Null),
        ] {
            let Json(exported) = ok(export_context(State(db.clone()), Path(record_id)).await);
            assert_eq!(exported["status"], expected_status);
            assert_eq!(exported["successor_id"], successor);
            assert_eq!(exported["annotation"]["snapshot"], original["snapshot"]);
        }
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "chart_annotations", original_id)), original);
        assert_eq!(
            ok(record(&c, "chart_annotations", correction_id)),
            corrected
        );
        assert_eq!(ok(list(&c, "chart_annotations")).len(), 3);
    }
    #[test]
    fn coordinates_colors_and_unknown_payload_fields_are_bounded() {
        assert!(!point(f64::NAN, 0.0));
        assert!(!point(0.0, 1.1));
        assert!(point(0.0, 1.0));
        assert!(!color("url(http://example.test)"));
        assert!(serde_json::from_value::<Capture>(json!({"frame":{"patient_id":1,"view":"mouth","dentition":"mixed","layers":[],"svg":"forged"}})).is_err());
    }
    #[tokio::test]
    async fn invalid_drawings_do_not_create_records() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Limits"})));
        let id = p["id"].as_i64().unwrap();
        let db = Arc::new(Mutex::new(c));
        let Json(captured) = ok(capture(
            State(db.clone()),
            HeaderMap::new(),
            Json(Capture { frame: frame(id) }),
        )
        .await);
        let hash = captured["fingerprint"].as_str().unwrap();
        for case in 0..7 {
            let mut q = payload(frame(id), hash.into());
            match case {
                0 => q.strokes[0].points[0].x = 1.1,
                1 => q.strokes[0].color = "purple".into(),
                2 => q.strokes[0].width = 9.0,
                3 => q.strokes[0].points.truncate(1),
                4 => q.strokes.clear(),
                5 => q.note = " ".into(),
                _ => q.labels.push(Label {
                    x: 0.0,
                    y: 0.0,
                    color: "red".into(),
                    text: "X".repeat(501),
                }),
            }
            assert!(
                save_annotation(State(db.clone()), HeaderMap::new(), Json(q))
                    .await
                    .is_err()
            );
        }
        let c = ok(lock(&db));
        assert!(ok(list(&c, "chart_annotations")).is_empty());
    }
}
