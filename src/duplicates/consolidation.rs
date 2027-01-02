//! Link the duplicate to the working chart without rewriting any former
//! identity, service, signed document or posted allocation. Only a signed
//! release of the link restores an archived chart to ordinary use.
use super::*;
mod inventory;
mod timeline;
pub(crate) const FILE: &str = "patient_consolidations";
const SIGN: &str = "file";
const RESTORE: &str = "restore";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/consolidation.js",
            asset(
                "text/javascript",
                include_str!("../../static/consolidation.js"),
            ),
        )
        .route("/api/duplicates/preview", post(preview))
        .route("/api/duplicates/file", post(apply))
        .route("/api/duplicates/timeline", post(timeline::read))
}
fn last(c: &Connection, pid: i64) -> ApiResult<Option<Value>> {
    let raw:Option<String>=c.query_row("SELECT data FROM records WHERE kind=? AND json_extract(data,'$.patient_id')=? ORDER BY id DESC LIMIT 1",params![FILE,pid],|r|r.get(0)).optional()?;
    raw.map(|s| serde_json::from_str(&s).map_err(|_| bad("Invalid patient link.")))
        .transpose()
}
pub(crate) fn filed(c: &Connection, pid: i64) -> ApiResult<Option<i64>> {
    last(c, pid)?
        .filter(|e| e["action"] == SIGN)
        .map(|e| integer(&e, "keep_id"))
        .transpose()
}
type Mark = (i64, Option<i64>);
pub(super) fn marks(c: &Connection) -> ApiResult<BTreeMap<i64, Mark>> {
    let mut links = BTreeMap::new();
    for r in list(c, FILE)? {
        let target = if r["action"] == SIGN {
            Some(integer(&r, "keep_id")?)
        } else {
            None
        };
        links.insert(integer(&r, "patient_id")?, (integer(&r, "id")?, target));
    }
    Ok(links)
}
pub(crate) fn links(c: &Connection) -> ApiResult<BTreeMap<i64, i64>> {
    Ok(marks(c)?
        .into_iter()
        .filter_map(|(id, (_, target))| target.map(|main| (id, main)))
        .collect())
}
pub(crate) fn working(c: &Connection, pid: i64) -> ApiResult<()> {
    if let Some(main) = filed(c, pid)? {
        return Err(conflict(&format!(
            "Archived duplicate chart. Open chart #{main} for new work or ask an administrator to restore the duplicate."
        )));
    }
    Ok(())
}
pub(crate) fn guard(c: &Connection, k: &str, id: Option<i64>, v: &Value) -> ApiResult<()> {
    if k == FILE {
        return Ok(());
    }
    if k == "patients" {
        if let Some(id) = id {
            working(c, id)?;
        }
        if let Some(head) = v["guarantor_id"].as_i64() {
            working(c, head)?;
        }
    } else if let Some(pid) = v["patient_id"].as_i64() {
        working(c, pid)?;
    }
    Ok(())
}
fn build(c: &Connection, v: &Value) -> ApiResult<Value> {
    let ids = pair(v)?;
    let keep = integer(v, "keep_id")?;
    let source = if keep == ids.0 {
        ids.1
    } else if keep == ids.1 {
        ids.0
    } else {
        return Err(bad("Keep one of the reviewed charts."));
    };
    let current = comparison(c, ids)?;
    let archive = record(c, "patients", source)?;
    let primary = record(c, "patients", keep)?;
    let entries = list(c, FILE)?
        .into_iter()
        .filter(|r| r["patient_id"] == source)
        .collect::<Vec<_>>();
    let newest = entries.last();
    let restore = newest.is_some_and(|r| r["action"] == SIGN);
    let last = current["history"]
        .as_array()
        .and_then(|s| s.last())
        .ok_or_else(|| conflict("Review the identities before continuing."))?;
    if restore {
        if newest.is_none_or(|r| r["keep_id"] != keep) || archive["status"] != "archived" {
            return Err(conflict("Check the current chart link."));
        }
    } else {
        if current["status"] != "same" || last["keep_id"] != keep {
            return Err(conflict(
                "Recheck the same-person decision and preferred chart.",
            ));
        }
        working(c, keep)?;
    }
    let step = if restore { RESTORE } else { SIGN };
    let info = inventory::read(c, &archive, &primary, restore)?;
    let before = newest.map(|r| &r["id"]);
    let destination = if restore {
        newest
            .and_then(|r| r["previous_status"].as_str())
            .ok_or_else(|| bad("The prior status could not be restored."))?
    } else {
        "archived"
    };
    let history=entries.iter().map(|r|json!({"id":r["id"],"keep_id":r["keep_id"],"action":r["action"],"reason":r["reason"],"name":r["recorded_by"]["name"],"created_at":r["created_at"]})).collect::<Vec<_>>();
    let digest = sha256_hex(
        &json!([
            current["digest"],
            source,
            keep,
            step,
            info,
            history,
            destination,
            before,
            &archive,
            &primary
        ])
        .to_string(),
    );
    Ok(
        json!({"action":step,"source":Profile::from(&archive)?.summary,"primary":Profile::from(&primary)?.summary,"review_id":last["id"],
   "digest":digest,"previous_id":before,"previous_status":archive["status"],"next_status":destination,"history":history,"inventory":info}),
    )
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["left", "right", "keep_id"])?;
    let c = lock(&db)?;
    let plan = build(&c, &v)?;
    for p in ["source", "primary"] {
        audit(
            &c,
            "preview_consolidation",
            "patients",
            integer(&plan[p], "id")?,
        )?;
    }
    Ok(Json(plan))
}
async fn apply(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&h)?;
    object(
        &v,
        &[
            "left",
            "right",
            "action",
            "keep_id",
            "digest",
            "reason",
            "chart_number",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (key, previous) = workflow::signed_attempt(&tx, FILE, &v)?;
    if let Some(r) = previous {
        return Ok((StatusCode::OK, Json(r)));
    }
    let plan = build(&tx, &v)?;
    let source = integer(&plan["source"], "id")?;
    let keep = integer(&plan["primary"], "id")?;
    if plan["action"] != v["action"] || plan["digest"] != v["digest"] {
        return Err(conflict(
            "The accounts or the decision changed. Review both charts again.",
        ));
    }
    if !plan["inventory"]["blockers"]
        .as_array()
        .is_some_and(Vec::is_empty)
    {
        return Err(conflict(
            "Resolve open work on the duplicate before archiving.",
        ));
    }
    if v["chart_number"].as_str() != Some(source.to_string().as_str()) {
        return Err(bad("Type the duplicate chart number exactly."));
    }
    let reason = text(&v, "reason")?;
    if reason.chars().count() > 500 {
        return Err(bad("Keep the explanation within 500 characters."));
    }
    let mut p = record(&tx, "patients", source)?;
    p["status"] = plan["next_status"].clone();
    let filing = plan["action"] == SIGN;
    let event = json!({"patient_id":source,"keep_id":keep,"action":plan["action"],"previous_id":plan["previous_id"],"previous_status":plan["previous_status"],"next_status":plan["next_status"],
     "review_id":plan["review_id"],"reason":reason,"digest":plan["digest"],"counts":plan["inventory"]["counts"],
     "request_id":v["request_id"],"fingerprint":key});
    // Restore closes the link before updating the source. Filing closes the
    // chart before inserting the link. Both changes share this transaction.
    if filing {
        save(&tx, "patients", source, &p)?;
    }
    let r = workflow::create(&tx, FILE, event)?;
    if !filing {
        save(&tx, "patients", source, &p)?;
    }
    portal::expire_patient(&tx, source)?;
    feedback::access::stop_patient(&tx, source)?;
    consults::specialist::expire_patient(&tx, source)?;
    for id in [keep, source] {
        audit(
            &tx,
            if filing {
                "archive_duplicate"
            } else {
                "restore_duplicate"
            },
            "patients",
            id,
        )?;
    }
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(r)))
}
