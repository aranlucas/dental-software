//! Build one contact index, never the cartesian product of a roster.
//! Bound pathological contact groups (for example, an imported default phone)
//! and tell staff when to narrow a search or inspect a particular patient.
use super::*;
const LIMIT: usize = 50_000;
const PAGE: usize = 40;
type Score = (u8, u8, i64, i64);

fn collect(
    people: &People,
    prior: &BTreeMap<Pair, Value>,
    focus: Option<i64>,
    term: &str,
) -> (BTreeSet<Pair>, bool) {
    let matches = |p: &Profile| focus.is_none_or(|id| id == p.id);
    let search = |p: &Profile| match term.strip_prefix('#') {
        Some(id) => p.id.to_string() == id,
        None => p.search.contains(term),
    };
    let either = |x: &Profile, y: &Profile| (matches(x) || matches(y)) && (search(x) || search(y));
    let mut keys: BTreeMap<_, Vec<i64>> = BTreeMap::new();
    for p in people.values() {
        for key in p.index() {
            keys.entry(key).or_default().push(p.id);
        }
    }
    // A changed contact may remove the original match. Prior reviews must
    // remain reachable, even when the record no longer matches any key.
    let mut pairs = prior
        .keys()
        .copied()
        .filter(|&(a, b)| {
            if let (Some(x), Some(y)) = (people.get(&a), people.get(&b)) {
                either(x, y)
            } else {
                false
            }
        })
        .collect::<BTreeSet<_>>();
    let mut limit = LIMIT;
    for p in people
        .values()
        .filter(|p| matches(p) && (focus.is_some() || search(p)))
    {
        for key in p.index() {
            for &id in &keys[&key] {
                if id == p.id || (focus.is_some() && !search(p) && !search(&people[&id])) {
                    continue;
                }
                let pair = (p.id.min(id), p.id.max(id));
                if pairs.insert(pair) {
                    if limit == 0 {
                        pairs.remove(&pair);
                        return (pairs, true);
                    }
                    limit -= 1;
                }
            }
        }
    }
    (pairs, false)
}
pub(super) async fn board(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "q", "filter", "evidence", "offset"])?;
    let focus = if v["patient_id"].is_null() {
        None
    } else {
        Some(integer(&v, "patient_id")?)
    };
    let q = optional(&v, "q")?;
    if q.len() > 300 {
        return Err(bad("Narrow the search."));
    }
    let term = phone_key(q).unwrap_or_else(|| name_key(q));
    let filter = optional(&v, "filter")?;
    let evidence = optional(&v, "evidence")?;
    if !matches!(
        filter,
        "" | "pending" | "changed" | "same" | "different" | "all" | "later" | "due" | "filed"
    ) || !matches!(
        evidence,
        "" | "all" | "name" | "contact" | "conflict" | "exact"
    ) {
        return Err(bad("Choose a review and evidence filter."));
    }
    let offset = if v.get("offset").is_some() {
        usize::try_from(integer(&v, "offset")?).map_err(|_| bad("Invalid paging offset."))?
    } else {
        0
    };
    let (people, prior, marks) = {
        let c = lock(&db)?;
        let people = patients(&c)?;
        if focus.is_some_and(|id| !people.contains_key(&id)) {
            return Err(bad("Choose a current chart."));
        }
        let mut prior = BTreeMap::new();
        for r in list(&c, REVIEW)? {
            prior.insert(pair(&r)?, r);
        }
        audit(&c, "match_queue", "patients", focus.unwrap_or_default())?;
        (people, prior, consolidation::marks(&c)?)
    };
    let today = Local::now().date_naive().to_string();
    let (pairs, truncated) = collect(&people, &prior, focus, &term);
    let mut ranked = Vec::<Score>::new();
    let mut counts = BTreeMap::new();
    for (x, y) in pairs {
        let (a, b) = (&people[&x], &people[&y]);
        let (rank, reasons) = a.facts(b);
        if !match evidence {
            "name" => rank <= 1,
            "contact" => matches!(rank, 2 | 3),
            "conflict" => reasons.contains(&"different_birthdate"),
            "exact" => rank == 0,
            _ => true,
        } {
            continue;
        }
        let last = prior.get(&(x, y));
        if marks.get(&x).and_then(|r| r.1).is_some_and(|id| id != y)
            || marks.get(&y).and_then(|r| r.1).is_some_and(|id| id != x)
        {
            continue;
        }
        let status = state(a, b, last, &marks);
        let due = status == "later"
            && last.is_some_and(|r| r["due"].as_str().is_some_and(|s| s <= today.as_str()));
        let pending = due || matches!(status, "open" | "changed");
        *counts.entry(status).or_insert(0usize) += 1;
        if pending {
            *counts.entry("pending").or_default() += 1;
        }
        if due {
            *counts.entry("due").or_default() += 1;
        }
        if match filter {
            "all" => true,
            "pending" | "" => pending,
            "due" => due,
            _ => status == filter,
        } {
            let priority = if due {
                0
            } else if status == "changed" {
                1
            } else if status == "open" {
                2
            } else {
                3
            };
            ranked.push((priority, rank, x, y));
        }
    }
    ranked.sort_unstable();
    let total = ranked.len();
    let items=ranked.into_iter().skip(offset).take(PAGE).map(|(order,rank,x,y)|{
   let (a,b)=(&people[&x],&people[&y]);
   let last=prior.get(&(x,y));
   json!({"left":a.summary,"right":b.summary,"status":state(a,b,last,&marks),"due":last.map(|r|&r["due"]),
     "overdue":order==0,"rank":rank,"reasons":a.facts(b).1,"keep_id":last.map(|r|&r["keep_id"])})
 }).collect::<Vec<_>>();
    Ok(Json(
        json!({"items":items,"total":total,"counts":counts,"offset":offset,"page_size":PAGE,"truncated":truncated}),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_index_limits_bad_imports_and_allows_focused_search_of_either_record() {
        let mut people = People::new();
        for id in 1..=330 {
            let p = json!({"id":id,"name":format!("Patient {id}"),"phone":"202-555-0100"});
            people.insert(id, Profile::from(&p).unwrap_or_else(|e| panic!("{}", e.1)));
        }
        let prior = BTreeMap::new();
        let (pairs, truncated) = collect(&people, &prior, None, "");
        assert!(truncated);
        assert_eq!(pairs.len(), LIMIT);
        let (pairs, truncated) = collect(&people, &prior, Some(330), "");
        assert!(!truncated);
        assert_eq!(pairs.len(), 329);
        let (pairs, _) = collect(&people, &prior, Some(330), "#1");
        assert_eq!(pairs, [(1, 330)].into_iter().collect());
        let (pairs, _) = collect(&people, &prior, Some(330), "patient 245");
        assert_eq!(pairs, [(245, 330)].into_iter().collect());
    }
}
