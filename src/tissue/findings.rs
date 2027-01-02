use super::*;
fn dimension(v: &Value, k: &str) -> ApiResult<Option<i64>> {
    let s = optional(v, k)?;
    if s.is_empty() {
        return Ok(None);
    }
    let invalid = || bad("Enter a positive size up to 999.9 mm, with at most one decimal place.");
    let (whole, fraction) = if let Some((l, r)) = s.split_once('.') {
        if r.len() != 1 || !r.as_bytes()[0].is_ascii_digit() {
            return Err(invalid());
        }
        (l, i64::from(r.as_bytes()[0] - b'0'))
    } else {
        (s, 0)
    };
    if whole.is_empty() || whole.len() > 3 || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    let n = whole.parse::<i64>().map_err(|_| invalid())? * 10 + fraction;
    if n == 0 {
        return Err(invalid());
    }
    Ok(Some(n))
}
fn measurements(row: &Value, lines: &mut Vec<String>) -> ApiResult<Value> {
    let mut sizes = json!({});
    let mut details = vec![];
    for (key, label) in [("length", "Length"), ("width", "Width"), ("depth", "Depth")] {
        if let Some(tenths) = dimension(row, key)? {
            let label_mm = format!("{}.{:01}", tenths / 10, tenths % 10);
            details.push(format!("{label} {label_mm} mm"));
            sizes[key] = json!(label_mm);
        }
    }
    if !row["angle"].is_null() {
        let a = integer(row, "angle")?;
        if !(0..360).contains(&a) || row["point"].is_null() {
            return Err(bad(
                "Record a spot orientation in whole degrees from 0 to 359.",
            ));
        }
        sizes["angle"] = json!(a);
        details.push(format!("Orientation {a}°"));
    }
    if !details.is_empty() {
        lines.push(details.join(" · "));
    }
    Ok(sizes)
}
fn location(row: &Value, area: &areas::Region) -> ApiResult<()> {
    let p = &row["point"];
    if p.is_null() {
        if row["scope"] != "region" {
            return Err(bad("Select a spot or explicitly choose the whole region."));
        }
    } else {
        object(p, &["x", "y"])?;
        if row["scope"] != "spot" || !area.contains(integer(p, "x")?, integer(p, "y")?) {
            return Err(bad("Choose a spot inside the marked region."));
        }
    }
    Ok(())
}
fn term(row: &Value, versions: &BTreeMap<i64, Value>, prior: Option<&Value>) -> ApiResult<Value> {
    let name = input(row, "name", 100, true)?;
    if row["term_id"].is_null() {
        return Ok(Value::Null);
    }
    let tid = integer(row, "term_id")?;
    let selected = versions.get(&tid).filter(|p| p["name"] == name);
    if let Some(p) = selected {
        return Ok(
            json!({"id":p["id"],"group":p["group"],"name":p["name"],"description":p["description"]}),
        );
    }
    // A correction can retain the identical historical term at its original
    // location, but an archived choice cannot silently be reused elsewhere.
    if let Some(old) = prior
        .and_then(|e| e["findings"].as_array())
        .and_then(|rows| {
            rows.iter().find(|r| {
                r["term"]["id"] == tid
                    && r["name"] == name
                    && r["region"] == row["region"]
                    && r["point"] == row["point"]
            })
        })
    {
        return Ok(old["term"].clone());
    }
    Err(conflict(
        "The selected finding term changed. Review the current list.",
    ))
}
pub(super) fn build(
    c: &Connection,
    v: &Value,
    clear: &BTreeSet<String>,
    images: &[Value],
    lines: &mut Vec<String>,
    prior: Option<&Value>,
) -> ApiResult<Vec<Value>> {
    let terms = terms::available(c)?;
    let mut out = vec![];
    let mut seen = BTreeSet::new();
    for row in v["findings"]
        .as_array()
        .filter(|rs| rs.len() <= 40)
        .ok_or_else(|| bad("Record up to 40 findings in an exam."))?
    {
        object(
            row,
            &[
                "name", "region", "scope", "point", "term_id", "length", "width", "depth", "angle",
                "detail", "photo_id", "location",
            ],
        )?;
        let area = areas::find(text(row, "region")?)?;
        if clear.contains(&area.id) {
            return Err(bad("An area with a finding cannot also be marked clear."));
        }
        location(row, area)?;
        let name = input(row, "name", 100, true)?;
        let selected = term(row, &terms, prior)?;
        let detail = input(row, "detail", 2000, true)?;
        let place = input(row, "location", 240, area.id == "other")?;
        if !seen.insert((
            area.id.clone(),
            row["point"].to_string(),
            name.to_lowercase(),
            place.to_lowercase(),
        )) {
            return Err(bad(
                "Record distinct locations, labels or descriptions for separate findings.",
            ));
        }
        if !row["photo_id"].is_null()
            && !images
                .iter()
                .any(|img| img["document_id"] == row["photo_id"])
        {
            return Err(bad("Link a current image included with this exam."));
        }
        let index = out.len() + 1;
        let shape = if row["scope"] == "spot" {
            "Spot"
        } else {
            "Entire region"
        };
        let mut summary = format!("{index}. {} · {shape} · {name}", area.name);
        if !place.is_empty() {
            summary.push_str(&format!(" · {place}"));
        }
        if let Some(id) = row["photo_id"].as_i64() {
            summary.push_str(&format!(" · Image #{id}"));
        }
        lines.push(summary);
        let dimensions = measurements(row, lines)?;
        lines.push(detail.to_owned());
        out.push(json!({"number":index,"region":area.id,"area":area.name,"scope":row["scope"],"point":row["point"],"name":name,"term":selected,"measurements":dimensions,"detail":detail,"location":place,"photo_id":row["photo_id"]}));
    }
    Ok(out)
}
