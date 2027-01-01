//! Campaign permissions are independent of appointment confirmations,
//! ordinary staff replies and recall choices. A blank preference grants nothing.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, optional, signed_attempt};
pub(crate) const PREF: &str = "campaign_consents";
mod delivery;
mod plans;
pub(crate) use delivery::EVENT;
pub(crate) use plans::{DRAFT, RUN};
pub(super) const RECORDS: &[&str] = &[
    PREF,
    plans::DRAFT,
    plans::RUN,
    delivery::EVENT,
    delivery::BATCH,
    delivery::DOWNLOAD,
];
pub(super) const GLOBAL: &[&str] = &[
    plans::DRAFT,
    plans::RUN,
    delivery::BATCH,
    delivery::DOWNLOAD,
];
const CHANNELS: &[&str] = &["portal", "email", "text"];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(plans::routes())
        .merge(delivery::routes())
        .route(
            "/campaigns.js",
            asset("text/javascript", include_str!("../static/campaigns.js")),
        )
        .route(
            "/campaigns.css",
            asset("text/css", include_str!("../static/campaigns.css")),
        )
        .route("/api/campaigns/settings", post(settings))
        .route("/api/campaigns/preference", post(preference))
}

fn active_patient(p: &Value) -> bool {
    matches!(p["status"].as_str(), Some("active" | "prospective"))
}
fn target(p: &Value, channel: &str) -> Option<String> {
    let get = |k: &str| p[k].as_str().unwrap_or_default().trim();
    match channel {
        "portal" => Some("Personal portal".into()),
        "email" => {
            let s = get("email");
            let (a, b) = s.split_once('@')?;
            if s.len() > 254
                || a.is_empty()
                || b.is_empty()
                || b.contains('@')
                || !b.contains('.')
                || s.contains("..")
                || s.chars()
                    .any(|c| c.is_whitespace() || c.is_control() || "<>;,\"".contains(c))
                || s.ends_with('.')
                || b.starts_with('.')
                || a.starts_with('.')
                || a.ends_with('.')
            {
                return None;
            }
            Some(s.into())
        }
        "text" => {
            let number = if get("mobile_phone").is_empty() {
                get("phone")
            } else {
                get("mobile_phone")
            };
            if number
                .chars()
                .any(|c| !c.is_ascii_digit() && !"+-. ()".contains(c))
            {
                return None;
            }
            let digits = number
                .chars()
                .filter(char::is_ascii_digit)
                .collect::<String>();
            if !(10..=15).contains(&digits.len()) {
                return None;
            }
            Some(number.into())
        }
        _ => None,
    }
}
fn address_id(channel: &str, target: &str) -> String {
    let value = if channel == "text" {
        let mut n = target
            .chars()
            .filter(char::is_ascii_digit)
            .collect::<String>();
        if n.len() == 11 && n.starts_with('1') {
            n.remove(0);
        }
        n
    } else {
        target.to_lowercase()
    };
    sha256_hex(&json!([channel, value]).to_string())
}
fn binding(p: &Value, channel: &str) -> Option<String> {
    if !active_patient(p) || channel == "text" && p["consent_text"] != "yes" {
        return None;
    }
    let dest = target(p, channel)?;
    Some(sha256_hex(
        &json!([
            p["id"],
            p["name"],
            p["dob"],
            channel,
            address_id(channel, &dest)
        ])
        .to_string(),
    ))
}
fn current(c: &Connection, pid: i64) -> ApiResult<Value> {
    let raw: Option<String> = c.query_row(
         "SELECT data FROM records WHERE kind=? AND json_extract(data,'$.patient_id')=? ORDER BY id DESC LIMIT 1",
         params![PREF,pid],|r|r.get(0)).optional()?;
    match raw {
        None => Ok(Value::Null),
        Some(v) => serde_json::from_str(&v).map_err(|_| bad("Invalid campaign preference")),
    }
}
fn channels(v: &Value) -> Vec<&'static str> {
    CHANNELS
        .iter()
        .copied()
        .filter(|k| v["grants"][k].is_string())
        .collect()
}
/// Removing a number or revoking ordinary text consent must not restore a
/// previous campaign authorization if an old value is typed back in later.
pub(super) fn on_change(c: &Connection, pid: i64, p: &Value) -> ApiResult<()> {
    let prev = current(c, pid)?;
    let mut grants = prev["grants"].clone();
    for k in channels(&prev) {
        if binding(p, k).as_deref() != grants[k].as_str()
            && let Some(map) = grants.as_object_mut()
        {
            map.remove(k);
        }
    }
    if grants != prev["grants"] {
        create(
            c,
            PREF,
            json!({"patient_id":pid,"prior_id":prev["id"],"grants":grants,"origin":"chart","pause_through":prev["pause_through"],
    "note":"Permission removed after a change to identity, status, destination or text consent."}),
        )?;
    }
    Ok(())
}

struct Book {
    patients: BTreeMap<i64, Value>,
    permissions: BTreeMap<i64, Value>,
    reminders: BTreeMap<i64, Value>,
    shared: BTreeSet<String>,
    held: BTreeSet<i64>,
    today: NaiveDate,
}
impl Book {
    fn load(c: &Connection) -> ApiResult<Self> {
        let today = Local::now().date_naive();
        let mut patients = BTreeMap::new();
        let mut all = BTreeSet::new();
        let mut shared = BTreeSet::new();
        for p in list(c, "patients")? {
            if active_patient(&p) {
                for k in ["email", "text"] {
                    if let Some(d) = target(&p, k) {
                        let id = address_id(k, &d);
                        if !all.insert(id.clone()) {
                            shared.insert(id);
                        }
                    }
                }
            }
            patients.insert(integer(&p, "id")?, p);
        }
        let indexed = |kind: &str| -> ApiResult<BTreeMap<i64, Value>> {
            list(c, kind)?
                .into_iter()
                .map(|p| Ok((integer(&p, "patient_id")?, p)))
                .collect()
        };
        let holds = retention::holds(c, today)?;
        let mut held = BTreeSet::new();
        for a in list(c, "recalls")? {
            if holds.contains(&integer(&a, "id")?) {
                held.insert(integer(&a, "patient_id")?);
            }
        }
        for row in unbooked::outreach::queue(c, today, None)? {
            if row["status"] == "stopped" {
                held.insert(integer(&row, "patient_id")?);
            }
        }
        Ok(Self {
            patients,
            permissions: indexed(PREF)?,
            reminders: indexed("reminder_settings")?,
            held,
            shared,
            today,
        })
    }
    fn pref(&self, pid: i64) -> &Value {
        self.permissions.get(&pid).unwrap_or(&Value::Null)
    }
    fn allowed(&self, p: &Value, k: &str) -> ApiResult<String> {
        let id = integer(p, "id")?;
        if !active_patient(p) {
            return Err(conflict("Inactive chart"));
        }
        if k == "text" && p["consent_text"] != "yes" {
            return Err(conflict("Text consent is not on file"));
        }
        let dest = target(p, k).ok_or_else(|| conflict("Check the contact address or number"))?;
        if k != "portal" && self.shared.contains(&address_id(k, &dest)) {
            return Err(conflict("Destination shared by active charts"));
        }
        if self.held.contains(&id) {
            return Err(conflict("Outreach is on hold"));
        }
        let prefs = self.reminders.get(&id).unwrap_or(&Value::Null);
        reminders::permitted(
            p,
            prefs,
            &json!({"channel":k,"event":"followup"}),
            self.today,
        )?;
        Ok(dest)
    }
    fn eligible(&self, p: &Value, k: &str) -> ApiResult<String> {
        let dest = self.allowed(p, k)?;
        let current = self.pref(integer(p, "id")?);
        if current["pause_through"]
            .as_str()
            .is_some_and(|d| !d.is_empty() && d >= self.today.to_string().as_str())
        {
            return Err(conflict("Campaigns paused"));
        }
        let Some(proof) = binding(p, k) else {
            return Err(conflict("Review the destination"));
        };
        if current["grants"][k] != proof {
            return Err(conflict("No campaign permission"));
        }
        Ok(dest)
    }
    fn view(&self, pid: i64) -> ApiResult<Value> {
        let p = self
            .patients
            .get(&pid)
            .ok_or_else(|| bad("Choose a patient chart."))?;
        let old = self.pref(pid);
        let routes=CHANNELS.iter().map(|k|{
     let permitted=self.allowed(p,k);
     let opted=old["grants"][k].is_string();
     let hold=self.eligible(p,k).err().map(|e|e.1);
     json!({"channel":k,"destination":target(p,k),"opted":opted,"enabled":permitted.is_ok(),"blocked":hold})
   }).collect::<Vec<_>>();
        let digest = sha256_hex(
            &json!([p["name"], p["dob"], pid, old["id"], routes, self.today]).to_string(),
        );
        Ok(
            json!({"patient_id":pid,"name":p["name"],"prior_id":old["id"],"pause_through":old["pause_through"],"routes":routes,"digest":digest}),
        )
    }
}

async fn settings(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id"])?;
    let pid = integer(&v, "patient_id")?;
    let c = lock(&db)?;
    let mut out = Book::load(&c)?.view(pid)?;
    let history=list(&c,PREF)?.into_iter().rev().filter(|r|r["patient_id"]==pid).map(|r|json!({"channels":channels(&r),"pause_through":r["pause_through"],"origin":r["origin"],"source":r["source"],"note":r["note"],"by":r["recorded_by"],"at":r["created_at"]})).collect::<Vec<_>>();
    out["history"] = json!(history);
    audit(&c, "read_campaign_preference", "patients", pid)?;
    Ok(Json(out))
}
async fn preference(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "digest",
            "channels",
            "pause_through",
            "confirm",
            "request_id",
            "note",
            "source",
        ],
    )?;
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, PREF, &v)?;
    if let Some(saved) = prior {
        return Ok(Json(json!({"id":saved["id"]})));
    }
    let dir = Book::load(&tx)?;
    let info = dir.view(pid)?;
    if info["digest"] != v["digest"] {
        return Err(conflict(
            "Patient details or campaign choices changed. Review again.",
        ));
    }
    let p = &dir.patients[&pid];
    let old = dir.pref(pid);
    let requested = v["channels"]
        .as_array()
        .ok_or_else(|| bad("Choose campaign channels or stop them all."))?;
    let mut grants = json!({});
    for item in requested {
        let k = item
            .as_str()
            .filter(|k| CHANNELS.contains(k))
            .ok_or_else(|| bad("Unknown campaign channel."))?;
        if !grants[k].is_null() {
            return Err(bad("Choose each channel once."));
        }
        if old["grants"][k].is_null() {
            dir.allowed(p, k)?;
        }
        let proof =
            binding(p, k).ok_or_else(|| conflict("Confirm the current contact information."))?;
        grants[k] = json!(proof);
    }
    let pause = optional(&v, "pause_through")?;
    if !pause.is_empty() && (requested.is_empty() || canonical_day(pause)? < dir.today) {
        return Err(bad("Pause enabled channels through today or later."));
    }
    choice(&v, "source", &["written", "in_person", "phone", "opt_out"])?;
    if (v["source"] == "opt_out") != requested.is_empty() {
        return Err(bad(
            "Specify the source of permission or stop all channels.",
        ));
    }
    let saved = create(
        &tx,
        PREF,
        json!({"patient_id":pid,"prior_id":old["id"],"origin":"staff","source":v["source"],"grants":grants,"pause_through":pause,
 "note":text(&v,"note")?,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(json!({"id":saved["id"]})))
}
fn public_key(v: &Value) -> String {
    sha256_hex(&json!([v["id"], v["patient_id"], v["created_at"], v["grants"]]).to_string())
}
pub(crate) fn portal_view(c: &Connection, pid: i64) -> ApiResult<Value> {
    let x = current(c, pid)?;
    if x.is_null() {
        return Ok(Value::Null);
    }
    Ok(json!({"key":public_key(&x),"channels":channels(&x),"pause_through":x["pause_through"]}))
}
pub(crate) fn portal_stop(c: &Connection, pid: i64, v: &Value) -> ApiResult<()> {
    object(v, &["action", "key", "channel", "confirm"])?;
    let current = current(c, pid)?;
    let k = text(v, "channel")?;
    if v["confirm"] != true
        || public_key(&current) != v["key"]
        || channels(&current).is_empty()
        || k != "all" && !channels(&current).contains(&k)
    {
        return Err(conflict(
            "Refresh and review your current campaign choices.",
        ));
    }
    let mut grants = current["grants"].clone();
    if k == "all" {
        grants = json!({});
    } else if let Some(obj) = grants.as_object_mut() {
        obj.remove(k);
    }
    let pause = if grants == json!({}) {
        json!("")
    } else {
        current["pause_through"].clone()
    };
    create(
        c,
        PREF,
        json!({"patient_id":pid,"prior_id":current["id"],"origin":"portal","source":"opt_out","grants":grants,"pause_through":pause,
   "note":"Patient reduced campaign permissions using the personal portal."}),
    )?;
    Ok(())
}
