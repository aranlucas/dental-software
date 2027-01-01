use super::*;
use std::collections::BTreeSet;

pub(super) fn active(c: &Connection, id: i64) -> ApiResult<Value> {
    let t = record(c, "progress_templates", id)?;
    if t["active"] != true
        || list(c, "progress_templates")?
            .iter()
            .any(|s| s["previous_id"] == id)
    {
        return Err(conflict(
            "This template changed. Start a new note with the current version.",
        ));
    }
    Ok(t)
}

fn fields(v: &Value) -> ApiResult<Vec<Value>> {
    let items = v["prompts"]
        .as_array()
        .filter(|a| a.len() <= 24)
        .ok_or_else(|| bad("Use up to 24 note prompts"))?;
    let mut unique = BTreeSet::new();
    let mut validated = vec![];
    for item in items {
        object(item, &["label", "style", "required", "options"])?;
        let label = text(item, "label")?;
        if label.len() > 160
            || label.chars().any(char::is_control)
            || !unique.insert(label.to_lowercase())
        {
            return Err(bad("Use unique one-line prompt labels up to 160 bytes"));
        }
        choice(item, "style", &["short", "paragraph", "choice", "yes_no"])?;
        let style = text(item, "style")?;
        let required = item["required"]
            .as_bool()
            .ok_or_else(|| bad("Mark each prompt as required or optional"))?;
        let options = item["options"]
            .as_array()
            .ok_or_else(|| bad("Use an array of choices"))?;
        if (style == "choice" && !(2..=20).contains(&options.len()))
            || (style != "choice" && !options.is_empty())
        {
            return Err(bad("Include 2–20 choices for a list prompt only"));
        }
        let mut names = BTreeSet::new();
        let mut choices = vec![];
        for option in options {
            let value = option.as_str().unwrap_or("").trim();
            if value.is_empty()
                || value.len() > 160
                || value.chars().any(char::is_control)
                || !names.insert(value.to_lowercase())
            {
                return Err(bad("Provide distinct short choices"));
            }
            choices.push(value);
        }
        validated.push(json!({"label":label,"style":style,"required":required,"options":choices}));
    }
    Ok(validated)
}
pub(super) async fn publish(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "name",
            "prompts",
            "category",
            "instructions",
            "previous_id",
            "active",
            "reason",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let before = if !v["previous_id"].is_null() {
        Some(active(&tx, integer(&v, "previous_id")?)?)
    } else {
        None
    };
    let enabled = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Choose an active state"))?;
    if before.is_none() && !enabled {
        return Err(bad("New templates must be active"));
    }
    let reason = if before.is_some() {
        text(&v, "reason")?
    } else {
        optional(&v, "reason")?
    };
    let name = text(&v, "name")?;
    let category = optional(&v, "category")?;
    let instructions = optional(&v, "instructions")?;
    if name.len() > 140 || category.len() > 80 || instructions.len() > 2000 {
        return Err(bad("Keep the title, category and instructions short"));
    }
    let prompts = fields(&v)?;
    let all = list(&tx, "progress_templates")?;
    let replaced = all
        .iter()
        .filter_map(|x| x["previous_id"].as_i64())
        .collect::<BTreeSet<_>>();
    if enabled
        && all.iter().any(|row| {
            row["active"] == true
                && row["id"] != v["previous_id"]
                && row["name"]
                    .as_str()
                    .is_some_and(|title| title.eq_ignore_ascii_case(name))
                && row["id"].as_i64().is_some_and(|id| !replaced.contains(&id))
        })
    {
        return Err(conflict(
            "There is already a current template with this title",
        ));
    }
    let version = before
        .as_ref()
        .and_then(|t| t["version"].as_i64())
        .unwrap_or(0)
        + 1;
    let item = create(
        &tx,
        "progress_templates",
        json!({"name":name,"category":category,"version":version,
        "previous_id":v["previous_id"],"instructions":instructions,"prompts":prompts,"active":enabled,"reason":reason}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
pub(super) fn render(c: &Connection, v: &Value, new: bool) -> ApiResult<(String, Vec<String>)> {
    let answers = v["answers"]
        .as_array()
        .ok_or_else(|| bad("Expected an answer for each note prompt"))?;
    let prompts = if v["template_id"].is_null() {
        vec![]
    } else {
        let id = integer(v, "template_id")?;
        let t = if new {
            active(c, id)?
        } else {
            record(c, "progress_templates", id)?
        };
        fields(&t)?
    };
    if answers.len() != prompts.len() {
        return Err(bad("Check every note prompt"));
    }
    let mut lines = vec![];
    let mut missing = vec![];
    for (p, input) in prompts.iter().zip(answers) {
        let answer = input
            .as_str()
            .ok_or_else(|| bad("Expected a text response"))?
            .trim();
        if answer.is_empty() {
            if p["required"] == true {
                missing.push(text(p, "label")?.to_owned())
            }
            continue;
        }
        match text(p, "style")? {
            "choice" if !p["options"].as_array().unwrap().iter().any(|o| o == answer) => {
                return Err(bad("Choose an offered response"));
            }
            "yes_no" if !["Yes", "No"].contains(&answer) => return Err(bad("Choose Yes or No")),
            "short" if answer.len() > 500 || answer.contains(['\n', '\r']) => {
                return Err(bad("Use one line for short responses"));
            }
            _ => (),
        }
        lines.push(format!("{} — {answer}", text(p, "label")?));
    }
    let free = optional(v, "body")?;
    if !free.is_empty() {
        lines.push(free.into())
    }
    let rendered = lines.join("\n");
    if rendered.len() > 20000 {
        return Err(bad("Keep the complete note within 20,000 bytes"));
    }
    Ok((rendered, missing))
}
