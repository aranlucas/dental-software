//! Practice-wide audit history. Values and request bodies stay in their source workflows.
use super::*;
use rusqlite::types::Value as Sql;
use workflow::{object, optional};
pub(super) fn migrate(c: &Connection) -> ApiResult<()> {
    c.execute_batch("ALTER TABLE audit ADD COLUMN actor_role TEXT;
 ALTER TABLE audit ADD COLUMN station TEXT;
 ALTER TABLE audit ADD COLUMN patient_id INTEGER;
 UPDATE audit SET patient_id=CASE WHEN entity='patients' THEN entity_id ELSE (SELECT json_extract(data,'$.patient_id') FROM records WHERE id=audit.entity_id AND kind=audit.entity AND json_type(data,'$.patient_id')='integer') END;
 CREATE INDEX audit_staff ON audit(actor_id,id);
 CREATE INDEX audit_patient ON audit(patient_id,id);
 CREATE INDEX audit_item ON audit(entity,entity_id,id);
 CREATE TRIGGER audit_no_update BEFORE UPDATE ON audit BEGIN SELECT RAISE(ABORT,'Audit records are append only'); END;
 CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit BEGIN SELECT RAISE(ABORT,'Audit records are append only'); END;")?;
    Ok(())
}
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/activity.js",
            asset("text/javascript", include_str!("../static/activity.js")),
        )
        .route(
            "/activity.css",
            asset("text/css", include_str!("../static/activity.css")),
        )
        .route("/api/activity/search", post(search))
        .route("/api/activity/section", post(section))
}
fn options(c: &Connection) -> ApiResult<Value> {
    let mut opts = json!({});
    for key in ["action", "entity", "station", "actor_role"] {
        let sql = format!(
            "SELECT DISTINCT {key} FROM audit WHERE {key} IS NOT NULL AND {key}<>'' ORDER BY 1"
        );
        let mut stmt = c.prepare(&sql)?;
        let list = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        opts[key] = json!(list);
    }
    let mut stmt =
        c.prepare("SELECT id,display_name,active FROM staff ORDER BY display_name,id")?;
    opts["staff"]=json!(stmt.query_map([],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"active":r.get::<_,bool>(2)?})))?.collect::<Result<Vec<_>,_>>()?);
    Ok(opts)
}
fn query(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &["as_of", "offset", "limit", "filters", "export", "order"],
    )?;
    let max_id: i64 = c.query_row("SELECT coalesce(max(id),0) FROM audit", [], |r| r.get(0))?;
    let bound = if v["as_of"].is_null() {
        max_id
    } else {
        integer(v, "as_of")?
    };
    let export = v
        .get("export")
        .map(|s| s.as_bool().ok_or_else(|| bad("Invalid export choice")))
        .transpose()?
        .unwrap_or(false);
    let limit = if export { 10000 } else { integer(v, "limit")? };
    let offset = integer(v, "offset")?;
    if !(0..=max_id).contains(&bound)
        || offset < 0
        || export && offset != 0
        || !export && !(1..=200).contains(&limit)
    {
        return Err(bad("Choose a valid history page"));
    }
    choice(v, "order", &["oldest", "newest"])?;
    let f = &v["filters"];
    object(
        f,
        &[
            "start",
            "end",
            "patient_id",
            "actor_id",
            "actor_role",
            "entity",
            "entity_id",
            "action",
            "station",
            "group",
        ],
    )?;
    let mut where_sql = String::from("a.id<=?");
    let mut bindings: Vec<Sql> = vec![bound.into()];
    let start = optional(f, "start")?;
    let end = optional(f, "end")?;
    if !start.is_empty() && !end.is_empty() && start > end {
        return Err(bad("Choose a start on or before the end date"));
    }
    for (value, op) in [(start, ">="), (end, "<=")] {
        if !value.is_empty() {
            canonical_day(value)?;
            where_sql.push_str(&format!(" AND date(a.created_at,'localtime'){op}?"));
            bindings.push(value.to_owned().into());
        }
    }
    for k in ["entity", "action", "actor_role", "station"] {
        let value = optional(f, k)?;
        if !value.is_empty() {
            where_sql.push_str(&format!(" AND a.{k}=?"));
            bindings.push(value.to_owned().into())
        }
    }
    for k in ["patient_id", "actor_id", "entity_id"] {
        if !f[k].is_null() {
            let id = integer(f, k)?;
            if k == "actor_id" && id == -1 {
                where_sql.push_str(" AND a.actor_id IS NULL")
            } else if id < 0 || k == "patient_id" && id == 0 {
                return Err(bad("Invalid record reference"));
            } else {
                where_sql.push_str(&format!(" AND a.{k}=?"));
                bindings.push(id.into());
            }
        }
    }
    where_sql.push_str(match optional(f,"group")?{
 ""=>"",
 "staff"=>" AND a.entity IN ('staff','access_policy','role_policy','access_denied','permission_groups','permission_memberships')",
 "reads"=>" AND a.action IN ('open_document','export_form','prepare_history_print','read_visits','read_visit_changes','read_history','read_account','read_ortho_billing','read_ortho_claims','read_family','reviewed','view_chart','view_treatment','view_account','view_forms','view_images','view_overview')",
 "exports"=>" AND (a.entity IN ('backup','practice_transfer') OR a.action IN ('export_form','export_history','prepare_history_print','prepared','exported'))",
 "portal"=>" AND (a.actor_id=0 OR a.action LIKE 'portal_%')",
 "finance"=>" AND a.entity IN ('ledger','claims','claim_outcomes','allocations','payments','refunds','statements','payment_plans','payment_plan_payments')",
 "visits"=>" AND a.entity IN ('appointments','appointment_queue','attendance_events','confirmation_events','recalls')",
 _=>return Err(bad("Choose an audit category"))
 });
    let sql = format!(
        "SELECT count(*),count(distinct patient_id),count(distinct CASE WHEN actor_id>0 THEN actor_id END) FROM audit a WHERE {where_sql}"
    );
    let (total, patients, staff): (i64, i64, i64) =
        c.query_row(&sql, rusqlite::params_from_iter(bindings.iter()), |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    if export && total > limit {
        return Err(bad("Narrow the filters to 10,000 events before exporting"));
    }
    let order = if v["order"] == "oldest" {
        "ASC"
    } else {
        "DESC"
    };
    let sql = format!(
        "SELECT a.id,a.created_at,a.action,a.entity,a.entity_id,a.actor_id,a.actor_name,a.actor_role,a.station,a.patient_id,json_extract(p.data,'$.name') FROM audit a LEFT JOIN records p ON p.kind='patients' AND p.id=a.patient_id WHERE {where_sql} ORDER BY a.id {order} LIMIT ? OFFSET ?"
    );
    bindings.push(limit.into());
    bindings.push(offset.into());
    let mut stmt = c.prepare(&sql)?;
    let rows=stmt.query_map(rusqlite::params_from_iter(bindings.iter()),|r|Ok(json!({
  "id":r.get::<_,i64>(0)?,"created_at":r.get::<_,String>(1)?,"action":r.get::<_,String>(2)?,"entity":r.get::<_,String>(3)?,"entity_id":r.get::<_,i64>(4)?,
  "actor_id":r.get::<_,Option<i64>>(5)?,"actor_name":r.get::<_,Option<String>>(6)?,"actor_role":r.get::<_,Option<String>>(7)?,"station":r.get::<_,Option<String>>(8)?,"patient_id":r.get::<_,Option<i64>>(9)?,"patient_name":r.get::<_,Option<String>>(10)?
 })))?.collect::<Result<Vec<_>,_>>()?;
    Ok(
        json!({"as_of":bound,"offset":offset,"limit":limit,"rows":rows,"total":total,"patients":patients,"staff":staff,"options":if export{Value::Null}else{options(c)?}}),
    )
}
async fn search(
    State(db): State<Db>,
    h: HeaderMap,
    Json(input): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    if !auth::current_actor().is_some_and(|a| a.role == "admin") {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Administrator required".into(),
        ));
    }
    let c = lock(&db)?;
    let result = query(&c, &input)?;
    if input["export"] == true || input["as_of"].is_null() {
        audit(
            &c,
            if input["export"] == true {
                "export_history"
            } else {
                "reviewed"
            },
            "audit_history",
            integer(&result, "as_of")?,
        )?;
    }
    Ok(Json(result))
}
// Patient tabs also use the role-limited snapshot. Record which chart section
// the UI requested separately from the dedicated server reads.
async fn section(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["section", "patient_id"])?;
    if auth::current_actor().is_none() {
        return Err(ApiError(StatusCode::UNAUTHORIZED, "Sign in first".into()));
    }
    let action = match text(&v, "section")? {
        "Overview" => "view_overview",
        "Chart" => "view_chart",
        "Imaging" => "view_images",
        "Forms" => "view_forms",
        "Account" => "view_account",
        "Treatment" => "view_treatment",
        _ => return Err(bad("Unknown patient workspace")),
    };
    let c = lock(&db)?;
    let pid = integer(&v, "patient_id")?;
    record(&c, "patients", pid)?;
    audit(&c, action, "patients", pid)?;
    Ok(Json(json!({"recorded":true})))
}
