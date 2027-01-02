//! Reviewed wording belongs to one rule revision. Use the recorded preference
//! on each rebuild, never a caller-selected language on a prepared item.
use super::*;
use chrono::Datelike;

pub(super) fn copy(v: &Value, event: &str, channel: &str) -> ApiResult<(String, String)> {
    let subject = clean(v, "subject", 160)?;
    let body = clean(v, "body", if channel == "text" { 480 } else { 2400 })?;
    if subject.contains(['\r', '\n']) {
        return Err(bad("Use one line for the reminder subject."));
    }
    render(&subject, &Value::Null, event)?;
    render(&body, &Value::Null, event)?;
    Ok((subject, body))
}

pub(super) fn profile(v: &Value, event: &str, channel: &str) -> ApiResult<()> {
    if v.is_null() {
        return Ok(());
    }
    object(v, &["primary", "alternatives", "unmatched", "confirm"])?;
    if !matches!(v["unmatched"].as_str(), Some("default" | "hold")) {
        return Err(bad("Choose how to handle an unmatched language."));
    }
    if v["confirm"] != true {
        return Err(bad("Review and confirm each language on this rule."));
    }
    object(&v["primary"], &["language", "name", "alias"])?;
    languages::validate(&v["primary"])?;
    let mut seen = languages::labels(&v["primary"]).collect::<BTreeSet<_>>();
    for item in v["alternatives"]
        .as_array()
        .filter(|a| a.len() <= 16)
        .ok_or_else(|| bad("Use up to sixteen additional languages per rule."))?
    {
        object(item, &["language", "name", "alias", "subject", "body"])?;
        languages::validate(item)?;
        if languages::labels(item).any(|label| seen.contains(&label)) {
            return Err(bad(
                "Language names and codes must identify only one message.",
            ));
        }
        seen.extend(languages::labels(item));
        copy(item, event, channel)?;
    }
    Ok(())
}

pub(super) struct Selection<'a> {
    pub(super) wording: &'a Value,
    pub(super) language: Option<Value>,
}

pub(super) fn select<'a>(r: &'a Value, p: &Value) -> ApiResult<Selection<'a>> {
    let profile = &r["language_profile"];
    if profile.is_null() {
        return Ok(Selection {
            wording: r,
            language: None,
        });
    }
    let preferred = p["language"].as_str().unwrap_or("").trim();
    let requested = preferred.to_lowercase();
    let matches = |q: &Value| languages::labels(q).any(|n| n == requested);
    let default = &profile["primary"];
    let (wording, language, mode) = if preferred.is_empty() {
        (r, default, "unspecified")
    } else if matches(default) {
        (r, default, "primary")
    } else if let Some(found) = profile["alternatives"]
        .as_array()
        .and_then(|a| a.iter().find(|m| matches(m)))
    {
        (found, found, "translation")
    } else if profile["unmatched"] != "default" {
        return Err(conflict(
            "No wording for this patient's language. Review the patient preference and rule.",
        ));
    } else {
        (r, default, "fallback")
    };
    Ok(Selection {
        wording,
        language: Some(
            json!({"requested":preferred,"code":language["language"],"name":language["name"],"mode":mode}),
        ),
    })
}

impl Selection<'_> {
    pub(super) fn date_time(&self, slot: NaiveDateTime) -> (String, String) {
        let base = self
            .language
            .as_ref()
            .and_then(|q| q["code"].as_str())
            .unwrap_or("en")
            .split('-')
            .next()
            .unwrap_or("en");
        match base {
            "en" => (
                slot.format("%a, %b %-d, %Y").to_string(),
                slot.format("%-I:%M %p").to_string(),
            ),
            "es" => {
                let month = [
                    "enero",
                    "febrero",
                    "marzo",
                    "abril",
                    "mayo",
                    "junio",
                    "julio",
                    "agosto",
                    "septiembre",
                    "octubre",
                    "noviembre",
                    "diciembre",
                ][slot.month0() as usize];
                let weekday = [
                    "lunes",
                    "martes",
                    "miércoles",
                    "jueves",
                    "viernes",
                    "sábado",
                    "domingo",
                ][slot.weekday().num_days_from_monday() as usize];
                (
                    format!("{weekday}, {} de {month} de {}", slot.day(), slot.year()),
                    slot.format("%H:%M").to_string(),
                )
            }
            _ => (
                slot.format("%Y-%m-%d").to_string(),
                slot.format("%H:%M").to_string(),
            ),
        }
    }
}
