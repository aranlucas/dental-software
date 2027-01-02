//! Pairwise identity decisions. A shared address, phone, name or birth date
//! never combines records. Compare operational details without chart notes,
//! account information or enrollment identifiers.
use super::*;
use patient_matches::{name_key, names, phone_key};
use std::collections::{BTreeMap, BTreeSet};
use workflow::{object, optional};

mod candidates;
pub(crate) mod consolidation;
pub(crate) const REVIEW: &str = "patient_match_reviews";
pub(crate) const PRIVATE: &[&str] = &[REVIEW, consolidation::FILE];
pub(crate) fn routes() -> Router<Db> {
    Router::new()
        .merge(consolidation::routes())
        .route(
            "/duplicates.js",
            asset("text/javascript", include_str!("../static/duplicates.js")),
        )
        .route(
            "/duplicates.css",
            asset("text/css", include_str!("../static/duplicates.css")),
        )
        .route("/api/duplicates/board", post(candidates::board))
        .route("/api/duplicates/compare", post(compare))
        .route("/api/duplicates/review", post(review))
}

type Pair = (i64, i64);
type People = BTreeMap<i64, Profile>;
struct Profile {
    id: i64,
    display: Value,
    summary: Value,
    names: Vec<String>,
    phones: BTreeSet<String>,
    email: String,
    key: String,
    search: String,
}
impl Profile {
    fn from(p: &Value) -> ApiResult<Self> {
        let id = integer(p, "id")?;
        let val = |key: &str| p[key].as_str().unwrap_or("").trim();
        let names = names(
            val("name"),
            val("first_name"),
            val("last_name"),
            val("preferred_name"),
        );
        let email = val("email").to_lowercase();
        let phones = ["phone", "home_phone", "work_phone", "mobile_phone"]
            .into_iter()
            .filter_map(|k| phone_key(val(k)))
            .collect::<BTreeSet<_>>();
        let mut display = json!({"id":id,"guarantor_id":p["guarantor_id"]});
        for k in [
            "name",
            "first_name",
            "last_name",
            "preferred_name",
            "dob",
            "email",
            "phone",
            "home_phone",
            "work_phone",
            "mobile_phone",
            "address",
            "address2",
            "city",
            "region",
            "postal_code",
            "primary_provider",
            "status",
        ] {
            display[k] = json!(val(k));
        }
        let summary =
            json!({"id":id,"name":display["name"],"dob":display["dob"],"status":display["status"]});
        let search = format!(
            "{} {} {} {} {}",
            names.join(" "),
            id,
            email,
            val("dob"),
            phones.iter().cloned().collect::<Vec<_>>().join(" ")
        );
        Ok(Self {
            id,
            summary,
            names,
            phones,
            email,
            key: sha256_hex(&display.to_string()),
            display,
            search,
        })
    }
    fn index(&self) -> impl Iterator<Item = (u8, &str)> {
        self.names
            .iter()
            .map(|s| (0, s.as_str()))
            .chain(self.phones.iter().map(|s| (1, s.as_str())))
            .chain((!self.email.is_empty()).then_some((2, self.email.as_str())))
    }
    fn facts(&self, b: &Self) -> (u8, Vec<&'static str>) {
        let mut out = vec![];
        let same = self.names.iter().any(|n| b.names.contains(n));
        if same {
            out.push("name");
        }
        let dates = self.display["dob"] != "" && b.display["dob"] != "";
        let dob = dates && self.display["dob"] == b.display["dob"];
        if dates {
            out.push(if dob {
                "birthdate"
            } else {
                "different_birthdate"
            });
        }
        let email = !self.email.is_empty() && self.email == b.email;
        let phone = !self.phones.is_disjoint(&b.phones);
        if phone {
            out.push("shared_phone");
        }
        if email {
            out.push("shared_email");
        }
        if self.display["guarantor_id"].as_i64().unwrap_or(self.id)
            == b.display["guarantor_id"].as_i64().unwrap_or(b.id)
        {
            out.push("family");
        }
        let rank = if same && dob {
            0
        } else if same {
            1
        } else if dob && (email || phone) {
            2
        } else if phone || email {
            3
        } else {
            4
        };
        (rank, out)
    }
}
fn patients(c: &Connection) -> ApiResult<People> {
    let mut people = BTreeMap::new();
    for p in list(c, "patients")? {
        let profile = Profile::from(&p)?;
        people.insert(profile.id, profile);
    }
    Ok(people)
}
fn pair(v: &Value) -> ApiResult<Pair> {
    let x = integer(v, "left")?;
    let y = integer(v, "right")?;
    if x >= y || x <= 0 {
        return Err(bad("Choose two different charts in chart number order."));
    }
    Ok((x, y))
}
fn identity(a: &Profile, b: &Profile) -> String {
    sha256_hex(&format!("{}:{}", a.key, b.key))
}
fn state(
    a: &Profile,
    b: &Profile,
    last: Option<&Value>,
    marks: &BTreeMap<i64, (i64, Option<i64>)>,
) -> &'static str {
    for id in [a.id, b.id] {
        if let Some((seq, main)) = marks.get(&id) {
            if main.is_some() {
                return "filed";
            }
            if last.is_some_and(|e| e["id"].as_i64().unwrap_or_default() < *seq) {
                return "changed";
            }
        }
    }
    match last {
        None => "open",
        Some(r) if r["identity"] != identity(a, b) => "changed",
        Some(r) => match r["action"].as_str() {
            Some("different") => "different",
            Some("same") => "same",
            Some("later") => "later",
            _ => "open",
        },
    }
}
fn comparison(c: &Connection, ids: Pair) -> ApiResult<Value> {
    let profile = |id| Profile::from(&record(c, "patients", id)?);
    let a = profile(ids.0)?;
    let b = profile(ids.1)?;
    let mut history = Vec::new();
    let marks = consolidation::marks(c)?;
    let mut status = state(&a, &b, None, &marks);
    for item in list(c, REVIEW)? {
        if pair(&item)? == ids {
            status = state(&a, &b, Some(&item), &marks);
            history.push(json!({"id":item["id"],"action":item["action"],"keep_id":item["keep_id"],"reason":item["reason"],"due":item["due"],
          "created_at":item["created_at"],"author":item["recorded_by"]["name"]}));
        }
    }
    let latest = history
        .last()
        .map(|r| r["id"].clone())
        .unwrap_or(Value::Null);
    let key = identity(&a, &b);
    let digest =
        sha256_hex(&json!([key, latest, marks.get(&ids.0), marks.get(&ids.1)]).to_string());
    let (rank, reasons) = a.facts(&b);
    Ok(
        json!({"links":[marks.get(&ids.0).and_then(|r|r.1),marks.get(&ids.1).and_then(|r|r.1)],"status":status,"left":a.display,"right":b.display,"rank":rank,"reasons":reasons,"history":history,"digest":digest,"identity":key}),
    )
}
async fn compare(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["left", "right"])?;
    let ids = pair(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let view = comparison(&tx, ids)?;
    for id in [ids.0, ids.1] {
        audit(&tx, "compare_identity", "patients", id)?;
    }
    tx.commit()?;
    Ok(Json(view))
}
async fn review(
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
            "digest",
            "reason",
            "due",
            "keep_id",
            "request_id",
            "confirm",
        ],
    )?;
    let ids = pair(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, previous) = workflow::signed_attempt(&tx, REVIEW, &v)?;
    if let Some(old) = previous {
        return Ok((StatusCode::OK, Json(old)));
    }
    consolidation::working(&tx, ids.0)?;
    consolidation::working(&tx, ids.1)?;
    let current = comparison(&tx, ids)?;
    if current["digest"] != v["digest"] {
        return Err(conflict(
            "The profiles or the latest decision changed. Compare the charts again.",
        ));
    }
    let reason = text(&v, "reason")?;
    if reason.chars().count() > 500 {
        return Err(bad("Keep the verification note within 500 characters."));
    }
    let action = text(&v, "action")?;
    if !matches!(action, "same" | "different" | "later" | "reopen") {
        return Err(bad("Choose a review outcome."));
    }
    let last = current["history"].as_array().and_then(|items| items.last());
    if action == "reopen" && last.is_none_or(|r| r["action"] == "reopen") {
        return Err(bad("Choose a reviewed pair to reopen."));
    }
    let due = optional(&v, "due")?;
    if action == "later" {
        let day = canonical_day(due)?;
        if day < Local::now().date_naive() {
            return Err(bad("Choose today or a later review date."));
        }
    } else if !due.is_empty() {
        return Err(bad("A date is only for a follow-up."));
    }
    let keep = if action == "same" {
        let id = integer(&v, "keep_id")?;
        if id != ids.0 && id != ids.1 {
            return Err(bad("Keep one of the reviewed charts."));
        }
        if current["left"]["dob"] == "" || current["left"]["dob"] != current["right"]["dob"] {
            return Err(conflict(
                "Verify and correct both birthdates before marking the same patient.",
            ));
        }
        Some(id)
    } else {
        if !v["keep_id"].is_null() {
            return Err(bad("A preferred chart requires a same-patient decision."));
        }
        None
    };
    let r = workflow::create(
        &tx,
        REVIEW,
        json!({"left":ids.0,"right":ids.1,"reason":reason,"keep_id":keep,"due":due,"action":action,"identity":current["identity"],
  "previous_id":last.map(|r|&r["id"]),"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    for id in [ids.0, ids.1] {
        audit(&tx, "review_identity", "patients", id)?;
    }
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(r)))
}
