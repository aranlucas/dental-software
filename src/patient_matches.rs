//! Candidate review only: contact sharing and matching names never prove identity.
use super::*;
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Search {
    name: String,
    first_name: String,
    last_name: String,
    preferred_name: String,
    dob: String,
    email: String,
    phone: String,
    home_phone: String,
    work_phone: String,
    mobile_phone: String,
    exclude_id: Option<i64>,
    offset: usize,
}
pub(super) fn name_key(s: &str) -> String {
    s.replace(['’', '‘'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
pub(super) fn phone_key(s: &str) -> Option<String> {
    // Do not silently discard extensions or compare arbitrary suffixes.
    if s.chars()
        .any(|c| !c.is_ascii_digit() && !" +().-".contains(c))
    {
        return None;
    }
    let mut digits: String = s.chars().filter(char::is_ascii_digit).collect();
    if digits.len() == 11 && digits.starts_with('1') {
        digits.remove(0);
    }
    (digits.len() >= 10 && digits.len() <= 15).then_some(digits)
}
pub(super) fn names(name: &str, first: &str, last: &str, preferred: &str) -> Vec<String> {
    let mut keys = vec![name_key(name)];
    if !last.trim().is_empty() {
        for given in [first, preferred] {
            if !given.trim().is_empty() {
                keys.push(name_key(&format!("{given} {last}")));
            }
        }
    }
    keys.retain(|s| !s.is_empty());
    keys
}
fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

pub(super) async fn search(State(db): State<Db>, Json(q): Json<Search>) -> ApiResult<Json<Value>> {
    for value in [
        &q.name,
        &q.first_name,
        &q.last_name,
        &q.preferred_name,
        &q.email,
        &q.phone,
        &q.home_phone,
        &q.work_phone,
        &q.mobile_phone,
    ] {
        if value.len() > 500 {
            return Err(bad("Search fields must be at most 500 bytes"));
        }
    }
    if q.offset > 1_000_000 || q.exclude_id.is_some_and(|id| id <= 0) {
        return Err(bad("Invalid search offset or patient ID"));
    }
    if !q.dob.is_empty()
        && (NaiveDate::parse_from_str(&q.dob, "%Y-%m-%d").is_err() || q.dob.len() != 10)
    {
        return Err(bad("Invalid birthdate"));
    }
    let c = lock(&db)?;
    let candidates = ranked(&c, &q)?;
    let total = candidates.len();
    let items: Vec<Value> = candidates
        .into_iter()
        .skip(q.offset)
        .take(20)
        .map(|(_, p)| p)
        .collect();
    let next = q.offset.saturating_add(items.len());
    Ok(Json(
        json!({"items":items,"total":total,"next_offset":if next<total {Some(next)} else {None}}),
    ))
}

fn ranked(c: &Connection, q: &Search) -> ApiResult<Vec<(usize, Value)>> {
    Ok(ranked_from(&list(c, "patients")?, q))
}
pub(crate) fn for_registration(people: &[Value], p: &Value) -> Vec<Value> {
    let s = |k: &str| p[k].as_str().unwrap_or("").to_owned();
    let q = Search {
        name: s("name"),
        first_name: s("first_name"),
        last_name: s("last_name"),
        preferred_name: s("preferred_name"),
        dob: s("dob"),
        email: s("email"),
        phone: s("phone"),
        ..Default::default()
    };
    ranked_from(people, &q)
        .into_iter()
        .map(|(_, r)| r)
        .collect()
}
fn ranked_from(people: &[Value], q: &Search) -> Vec<(usize, Value)> {
    let keys = names(&q.name, &q.first_name, &q.last_name, &q.preferred_name);
    let email = q.email.trim().to_lowercase();
    let phones: Vec<String> = [&q.phone, &q.home_phone, &q.work_phone, &q.mobile_phone]
        .into_iter()
        .filter_map(|v| phone_key(v))
        .collect();
    let mut candidates = Vec::new();
    for p in people {
        if p["id"].as_i64() == q.exclude_id {
            continue;
        }
        let pn = names(
            s(p, "name"),
            s(p, "first_name"),
            s(p, "last_name"),
            s(p, "preferred_name"),
        );
        let same_name = keys.iter().any(|n| pn.contains(n));
        let same_email = !email.is_empty() && email == s(p, "email").trim().to_lowercase();
        let same_phone = ["phone", "home_phone", "work_phone", "mobile_phone"]
            .iter()
            .filter_map(|k| phone_key(s(p, k)))
            .any(|n| phones.contains(&n));
        if !same_name && !same_email && !same_phone {
            continue;
        }
        let same_dob = !q.dob.is_empty() && q.dob == s(p, "dob");
        let conflict_dob = !q.dob.is_empty() && !s(p, "dob").is_empty() && !same_dob;
        let mut reasons = Vec::new();
        if same_name {
            reasons.push("name");
        }
        if same_dob {
            reasons.push("birthdate");
        }
        if same_email {
            reasons.push("shared_email");
        }
        if same_phone {
            reasons.push("shared_phone");
        }
        if conflict_dob {
            reasons.push("different_birthdate");
        }
        let rank = if same_name && same_dob {
            0
        } else if same_name {
            1
        } else {
            2
        };
        candidates.push((rank,json!({"id":p["id"],"name":p["name"],"dob":p["dob"],"status":p["status"],"reasons":reasons,"contact_only":!same_name})));
    }
    candidates.sort_by_key(|(rank, p)| (*rank, p["id"].as_i64().unwrap_or(0)));
    candidates
}
pub(super) fn for_inquiry(c: &Connection, contact: &Value) -> ApiResult<Vec<Value>> {
    let search = Search {
        name: s(contact, "name").to_owned(),
        dob: s(contact, "dob").to_owned(),
        phone: s(contact, "phone").to_owned(),
        email: s(contact, "email").to_owned(),
        ..Default::default()
    };
    Ok(ranked(c, &search)?.into_iter().map(|(_, r)| r).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalization_preserves_identity_distinctions() {
        assert_eq!(name_key(" ÉLISE  O’Neil "), name_key("élise o'neil"));
        assert_ne!(name_key("Jose"), name_key("José"));
        assert_eq!(phone_key("+1 (206) 555-0100"), phone_key("2065550100"));
        for value in ["", "---", "5550100", "2065550100 ext 2", "2065550100x2"] {
            assert_eq!(phone_key(value), None);
        }
        assert_ne!(phone_key("442065550100"), phone_key("2065550100"));
    }
    #[tokio::test]
    async fn review_distinguishes_family_contacts_and_conflicting_birthdates_without_writes() {
        let c = Connection::open_in_memory().unwrap();
        init(&c).unwrap_or_else(|e| panic!("{}", e.1));
        for (name, dob, preferred) in [
            ("Alice Smith", "2000-01-01", "Ali"),
            ("Bob Smith", "2000-01-01", ""),
            ("Alice Smith", "1990-01-01", ""),
        ] {
            insert(&c,"patients",json!({"name":name,"last_name":"Smith","preferred_name":preferred,"dob":dob,"phone":"2065550100","medical_alerts":"private"})).unwrap_or_else(|e|panic!("{}",e.1));
        }
        let before = list(&c, "patients").unwrap_or_default();
        let db = Arc::new(Mutex::new(c));
        let q: Search = serde_json::from_value(
            json!({"name":"Ali Smith","dob":"2000-01-01","phone":"+1 206 555 0100"}),
        )
        .unwrap();
        let Json(result) = search(State(db.clone()), Json(q))
            .await
            .unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!(result["total"], 3);
        assert_eq!(result["items"][0]["contact_only"], false);
        assert_eq!(result["items"][1]["contact_only"], true);
        assert!(
            result["items"][2]["reasons"]
                .as_array()
                .unwrap()
                .contains(&json!("different_birthdate"))
        );
        assert!(!result.to_string().contains("private"));
        let id = before[0]["id"].as_i64().unwrap();
        let q: Search =
            serde_json::from_value(json!({"name":"Alice Smith","exclude_id":id})).unwrap();
        let Json(result) = search(State(db.clone()), Json(q))
            .await
            .unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!(result["total"], 1);
        assert_eq!(
            list(&lock(&db).unwrap_or_else(|e| panic!("{}", e.1)), "patients").unwrap_or_default(),
            before
        );
    }
}
