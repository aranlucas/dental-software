//! Link the device to its physical unit without issuing previously used stock again.
use super::*;

fn short_string<'a>(v: &'a Value, key: &str) -> ApiResult<&'a str> {
    let s = optional(v, key)?;
    if s.len() > 200 || s.chars().any(char::is_control) {
        return Err(bad(&format!("Keep {key} to one short line")));
    }
    Ok(s)
}
fn measurement(v: &Value, key: &str) -> ApiResult<String> {
    let s = short_string(v, key)?;
    if s.is_empty() {
        return Ok(String::new());
    }
    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty()
        || whole.len() > 4
        || fraction.len() > 3
        || s.ends_with('.')
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|x| x.is_ascii_digit())
        || !s.bytes().any(|x| matches!(x, b'1'..=b'9'))
    {
        return Err(bad(
            "Use a positive millimeter measurement with at most three decimal places",
        ));
    }
    Ok(s.to_string())
}
pub(super) fn attach(
    c: &Connection,
    v: &Value,
    prior: Option<&Value>,
    out: &mut Value,
) -> ApiResult<()> {
    let pid = integer(v, "patient_id")?;
    let d = &v["device"];
    object(
        d,
        &[
            "tooth",
            "component",
            "fixture_id",
            "source",
            "manufacturer",
            "system",
            "reference",
            "serial",
            "udi",
            "diameter",
            "length",
            "supplier",
            "batch",
            "expiry",
            "stock",
            "legacy_id",
        ],
    )?;
    let tooth = text(d, "tooth")?;
    if !teeth::universal(tooth) {
        return Err(bad("Choose a valid Universal tooth identifier"));
    }
    choice(
        d,
        "component",
        &[
            "fixture", "abutment", "crown", "screw", "membrane", "graft", "other",
        ],
    )?;
    choice(d, "source", &["practice", "outside"])?;
    text(d, "manufacturer")?;
    text(d, "system")?;
    for key in [
        "tooth",
        "manufacturer",
        "system",
        "reference",
        "serial",
        "udi",
        "batch",
        "supplier",
        "expiry",
        "source",
        "component",
    ] {
        out[key] = json!(short_string(d, key)?);
    }
    for key in ["diameter", "length"] {
        out[key] = json!(measurement(d, key)?);
    }
    if !d["fixture_id"].is_null() {
        if d["component"] == "fixture" {
            return Err(bad("A fixture cannot be its own component"));
        }
        on_patient(c, pid, DEVICE, integer(d, "fixture_id")?)?;
        out["fixture_id"] = d["fixture_id"].clone();
    }
    if !d["legacy_id"].is_null() {
        let original = on_patient(c, pid, "specialty_records", integer(d, "legacy_id")?)?;
        if original["record_type"] != "Implant" || original["tooth"] != tooth {
            return Err(bad("Choose an implant record for this site"));
        }
        out["legacy_id"] = original["id"].clone();
    }
    let stock = &d["stock"];
    let movement = if let Some(original) = prior {
        if !stock.is_null() {
            return Err(bad("Corrections retain the original inventory source"));
        }
        original["use_id"].as_i64()
    } else if !stock.is_null() {
        if d["source"] != "practice" {
            return Err(bad("An outside device cannot use local inventory"));
        }
        if !stock["use_id"].is_null() {
            object(stock, &["use_id"])?;
            Some(integer(stock, "use_id")?)
        } else {
            object(stock, &["lot_id", "revision"])?;
            if date(v, "service_date")? != Local::now().date_naive() {
                return Err(bad(
                    "Only issue stock for today. Link a prior material use for an earlier placement.",
                ));
            }
            let moved = supplies::issue_device(
                c,
                json!({"kind":"use","request_id":format!("implant-{}",sha256_hex(text(v,"request_id")?)),"lot_id":integer(stock,"lot_id")?,
         "revision":integer(stock,"revision")?,"quantity":1,"patient_id":pid,"appointment_id":v["appointment_id"],"procedure_id":v["procedure_id"],"note":"Implant register"}),
            )?;
            Some(integer(&moved, "id")?)
        }
    } else {
        None
    };
    if let Some(id) = movement {
        if d["source"] != "practice" {
            return Err(conflict("Keep the source linked to this practice"));
        }
        let m = on_patient(c, pid, "supply_moves", id)?;
        if m["kind"] != "use" || integer(&m, "change")? >= 0 {
            return Err(bad("Choose an issued patient material"));
        }
        for k in ["procedure_id", "appointment_id"] {
            if m[k].is_i64() && !v[k].is_null() && m[k] != v[k] {
                return Err(bad("The service or visit differs from the material use"));
            }
        }
        let lot = record(c, "supply_lots", integer(&m, "lot_id")?)?;
        let item = record(c, "supply_items", integer(&lot, "item_id")?)?;
        let supplier = record(c, "suppliers", integer(&item, "supplier_id")?)?;
        out["use_id"] = json!(id);
        out["units_issued"] = json!(-integer(&m, "change")?);
        for key in ["item_id", "lot_id", "batch", "location"] {
            out[key] = m[key].clone();
        }
        out["sku"] = lot["sku"].clone();
        out["expiry"] = lot["expiry"].clone();
        out["stock_name"] = m["name"].clone();
        out["supplier"] = prior.map_or_else(|| supplier["name"].clone(), |p| p["supplier"].clone());
    }
    if out["batch"] == "" && out["serial"] == "" && out["udi"] == "" && out["source"] == "practice"
    {
        return Err(bad(
            "Enter a lot, serial number or device identifier for this practice’s device",
        ));
    }
    let expiry = optional(out, "expiry")?;
    if !expiry.is_empty() && canonical_day(expiry)? < date(v, "service_date")? && movement.is_some()
    {
        return Err(bad("The linked material expired before this date"));
    }
    Ok(())
}

fn fit(fixture: &Value, child: &Value) -> ApiResult<()> {
    if fixture["component"] != "fixture"
        || fixture["status"] == "void"
        || child["tooth"] != fixture["tooth"]
        || child["patient_id"] != fixture["patient_id"]
    {
        return Err(conflict(
            "Check the parent fixture, patient and site before changing this link",
        ));
    }
    let placed = date(child, "placed_on")?;
    if placed < date(fixture, "placed_on")?
        || fixture["removed_on"].is_string() && placed > date(fixture, "removed_on")?
    {
        return Err(conflict(
            "The component date falls outside this fixture’s recorded history",
        ));
    }
    Ok(())
}
pub(super) fn validate(c: &Connection, device: &Value) -> ApiResult<()> {
    let all = list(c, DEVICE)?;
    let mut units = 0;
    for other in all
        .iter()
        .filter(|x| x["id"] != device["id"] && x["status"] != "void")
    {
        if other["fixture_id"] == device["id"] {
            fit(device, other)?;
        }
        if device["status"] == "void" {
            continue;
        }
        if device["fixture_id"] == other["id"] {
            fit(other, device)?;
        }
        if device["legacy_id"].is_i64() && device["legacy_id"] == other["legacy_id"] {
            return Err(conflict("That specialty record already has a device entry"));
        }
        if device["use_id"].is_i64() && device["use_id"] == other["use_id"] {
            units += 1;
        }
        if device["serial"].as_str().is_some_and(|s| !s.is_empty())
            && ["manufacturer", "serial"].iter().all(|k| {
                device[k]
                    .as_str()
                    .unwrap_or("")
                    .eq_ignore_ascii_case(other[k].as_str().unwrap_or(""))
            })
        {
            return Err(conflict(
                "This manufacturer and serial number are already registered",
            ));
        }
    }
    if device["status"] != "void" {
        if device["use_id"].is_i64() && units >= integer(device, "units_issued")? {
            return Err(conflict("Every unit from this issue is already registered"));
        }
        if let Some(id) = device["fixture_id"].as_i64() {
            if device["id"] == id {
                return Err(conflict("Choose a different parent fixture"));
            }
            fit(&record(c, DEVICE, id)?, device)?;
        }
    }
    Ok(())
}
