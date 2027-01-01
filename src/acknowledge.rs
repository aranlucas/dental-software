//! Track a transaction-level response separately from a payer's claim response.
use super::*;
use interchange::{Packet, day, field, money, number, required};
use std::collections::BTreeSet;
use workflow::{create, object};
mod file;
mod payer;
const KIND: &str = "claim_acknowledgments";
pub(super) const RECORDS: &[&str] = &[KIND];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/acknowledge.js",
            asset("text/javascript", include_str!("../static/acknowledge.js")),
        )
        .route(
            "/acknowledge.css",
            asset("text/css", include_str!("../static/acknowledge.css")),
        )
        .route("/api/acknowledge/{id}/preview", post(preview))
        .route("/api/acknowledge/{id}/record", post(commit))
}
struct Reply {
    claim_id: i64,
    result: &'static str,
    reference: String,
    details: Vec<String>,
    date: String,
}
fn rows(file: &Value) -> ApiResult<&Vec<Value>> {
    file["items"]
        .as_array()
        .ok_or_else(|| bad("Missing original file items"))
}
fn packet(row: &Value) -> &Value {
    &row["source"]["packet"]
}
fn reviewed(c: &Connection, id: i64, v: &Value) -> ApiResult<Value> {
    let f = record(c, exchange::FILE, id)?;
    if f["status"] != "recorded" {
        return Err(conflict("Choose a recorded test submission"));
    }
    let raw = v["content"]
        .as_str()
        .ok_or_else(|| bad("Select an acknowledgment file"))?;
    let input = interchange::read(raw, &["999", "277"])?;
    let p = &f["profile"]["values"];
    if !input.sender.is_empty() && (input.sender != p["receiver"] || input.receiver != p["sender"])
    {
        return Err(bad(
            "Interchange sender or receiver does not match this profile",
        ));
    }
    let digest = sha256_hex(raw.trim());
    let history = list(c, KIND)?;
    if history.iter().any(|old| {
        old["digest"] == digest
            || (old["file_id"] == id
                && old["kind"] == input.kind
                && (input.kind == "999" || old["control"] == input.control))
    }) {
        return Err(conflict(
            "This response or transaction control is already recorded. Review the history.",
        ));
    }
    let entries = if input.kind == "999" {
        file::parse(&f, &input)?
    } else {
        payer::parse(&f, &input)?
    };
    if entries.is_empty() {
        return Err(bad("No claim-level responses were present"));
    }
    let activities = list(c, "claim_activities")?;
    let mut results = vec![];
    for r in entries {
        let claim = record(c, "claims", r.claim_id)?;
        let latest = activities.iter().rfind(|a| a["claim_id"] == r.claim_id);
        let historical = claim["status"] != "submitted" || claim["exchange_file_id"] != id;
        if !historical
            && input.kind == "277"
            && history.iter().any(|a| {
                a["file_id"] == id
                    && a["kind"] == "999"
                    && a["results"].as_array().is_some_and(|rows| {
                        rows.iter()
                            .any(|x| x["claim_id"] == r.claim_id && x["result"] == "rejected")
                    })
            })
        {
            return Err(conflict(
                "A file rejection is already on record. Review the conflicting payer response manually.",
            ));
        }
        let prior = history
            .iter()
            .rev()
            .filter(|item| item["file_id"] == id && item["kind"] == "277")
            .find_map(|item| {
                item["results"]
                    .as_array()?
                    .iter()
                    .find(|x| x["claim_id"] == r.claim_id)
            });
        if !historical && let Some(prev) = prior {
            if input.kind == "999" && r.result == "rejected" {
                return Err(conflict(
                    "A payer response is already on file. Review the conflicting file rejection manually.",
                ));
            }
            if input.kind == "277"
                && (prev["date"].as_str().unwrap_or("") > r.date.as_str()
                    || prev["result"] != "received")
            {
                return Err(conflict(
                    "A final or more recent claim acknowledgment is already recorded. Review the history.",
                ));
            }
        }
        let patient = record(c, "patients", integer(&claim, "patient_id")?)?;
        results.push(json!({"claim_id":r.claim_id,"patient_id":claim["patient_id"],"name":patient["name"],"fee_cents":claim["total_cents"],
     "result":r.result,"details":r.details,"reference":r.reference,"date":r.date,
     "prior_id":latest.map(|a|&a["id"]),"claim_status":claim["status"],"historical":historical}));
    }
    Ok(
        json!({"file_id":id,"file_control":f["control"],"control":input.control,"kind":input.kind,"carrier":f["profile"]["carrier"],
   "results":results,"digest":digest}),
    )
}
async fn preview(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["content"])?;
    let c = lock(&db)?;
    Ok(Json(reviewed(&c, id, &v)?))
}
async fn commit(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["content", "preview", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm the reviewed responses"));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let current = reviewed(&tx, id, &v)?;
    if current != v["preview"] {
        return Err(conflict(
            "Claim history or file changed. Review these responses again.",
        ));
    }
    let item = create(&tx, KIND, current)?;
    let format = if item["kind"] == "277" {
        "277CA"
    } else {
        "999"
    };
    for response in item["results"].as_array().unwrap() {
        if response["historical"] == true {
            continue;
        }
        let result = text(response, "result")?;
        let prior = response["prior_id"]
            .as_i64()
            .map(|n| record(&tx, "claim_activities", n))
            .transpose()?
            .unwrap_or(Value::Null);
        let mut issue = prior["open_issue"].clone();
        let mut date = prior["follow_up"].clone();
        let kind = if result == "rejected" {
            issue = json!("rejected");
            date = json!(Local::now().date_naive());
            "rejected"
        } else if result == "accepted" && format == "277CA" && issue == "resubmitted" {
            issue = Value::Null;
            date = Value::Null;
            "resolved"
        } else {
            "note"
        };
        let codes = response["details"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" · ");
        let note = format!("{format} {result} · {codes}");
        create(
            &tx,
            "claim_activities",
            json!({"claim_id":response["claim_id"],"patient_id":response["patient_id"],"prior_id":response["prior_id"],
   "claim_status":response["claim_status"],"open_issue":issue,"follow_up":date,"kind":kind,"attachments":[],"acknowledgment_id":item["id"],
   "reference":response["reference"],"note":note,"exchange_file_id":id}),
        )?;
    }
    tx.commit()?;
    Ok(Json(item))
}
