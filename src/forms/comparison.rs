//! Read-only side-by-side intake review. The view is locked to the
//! signed version and can be rechecked before printing or routing.
use super::*;
use axum::extract::Query;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Review {
    patient_id: i64,
}
pub(crate) async fn get_comparison(
    State(db): State<Db>,
    Path(id): Path<i64>,
    Query(review): Query<Review>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let form = workflow::on_patient(&c, review.patient_id, "patient_forms", id)?;
    let out = compare(&c, &form)?;
    audit(&c, "compare_intakes", "patient_forms", id)?;
    Ok(Json(out))
}
fn meta(f: &Value) -> Value {
    let mut out = json!({"id":f["id"],"title":f["template_snapshot"]["title"],"version":f["template_snapshot"]["version"],
         "signed_at":f["finalized_at"],"corrects":f["correction"]["source_id"]});
    if let Some(t) = f.get("translation") {
        out["translation"] = translations::summary(t);
    }
    out
}
fn answer(f: &Value, key: &str, shown: &HashSet<String>) -> Value {
    if !shown.contains(key) {
        return json!({"state":"hidden"});
    }
    let value = &f["answers"][key];
    if value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty()) {
        return json!({"state":"blank"});
    }
    json!({"state":"answered","value":value})
}
fn rows(old: &Value, current: &Value) -> ApiResult<Vec<Value>> {
    let tpl = &current["template_snapshot"];
    let previous = conditions::visible(tpl, &old["answers"])?;
    let visible = conditions::visible(tpl, &current["answers"])?;
    let mut rows = vec![];
    for f in conditions::public_fields(tpl)? {
        let k = text(&f, "key")?;
        if !previous.contains(k) && !visible.contains(k) {
            continue;
        }
        let mut before = answer(old, k, &previous);
        let mut now = answer(current, k, &visible);
        let change = if before == now {
            "same"
        } else if before["state"] == "hidden" {
            "shown"
        } else if now["state"] == "hidden" {
            "hidden"
        } else if before["state"] == "blank" {
            "added"
        } else if now["state"] == "blank" {
            "cleared"
        } else {
            "changed"
        };
        // A language change alone is not a change in the answer.
        for (side, signed) in [(&mut before, old), (&mut now, current)] {
            if side["state"] != "hidden"
                && let Some(printed) = translations::wording(signed, &f)
            {
                side["wording"] = printed;
            }
        }
        let copied = current["prefill"]["source_id"] == old["id"]
            && current["prefill"]["fields"]
                .as_array()
                .is_some_and(|keys| keys.contains(&f["key"]));
        rows.push(json!({"key":k,"label":f["label"],"previous":before,"current":now,"change":change,"copied":copied}));
    }
    Ok(rows)
}
pub(crate) fn compare(c: &Connection, form: &Value) -> ApiResult<Value> {
    if form["status"] != "final" || form["template_snapshot"]["kind"] != "intake" {
        return Err(bad("Open a signed intake."));
    }
    verify(form)?;
    let series = history::Series::read(c, form)?;
    let i = series.encounter(form)?;
    let previous = series.previous(i)?;
    let mut doc = json!({"patient_id":form["patient_id"],"patient":form["patient_snapshot"]["name"],"current":meta(form),"newer":series.newer(i),"rows":[]});
    let status = match previous {
        None if i == 0 => "first",
        None => "correction_pending",
        Some(old) => {
            doc["previous"] = meta(old);
            if old["patient_snapshot"] != form["patient_snapshot"] {
                "identity_changed"
            } else if old["template_snapshot"] != form["template_snapshot"] {
                "template_changed"
            } else {
                doc["rows"] = json!(rows(old, form)?);
                "comparable"
            }
        }
    };
    doc["status"] = json!(status);
    doc["digest"] = json!(sha256_hex(
        &json!([doc, form["sha256"], previous.map(|old| &old["sha256"])]).to_string()
    ));
    Ok(doc)
}
