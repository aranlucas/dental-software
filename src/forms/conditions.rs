//! Question visibility belongs to the saved template version. No free-form
//! expressions, dates or implicit truthiness are interpreted from a form.
use super::*;
pub(super) fn has_rules(v: &Value) -> bool {
    v["fields"]
        .as_array()
        .is_some_and(|all| all.iter().any(|q| q.get("show_if").is_some()))
}

pub(super) fn check(v: &Value) -> ApiResult<()> {
    let fields = v["fields"]
        .as_array()
        .ok_or_else(|| bad("Missing form questions"))?;
    for (i, q) in fields.iter().enumerate() {
        let Some(condition) = q.get("show_if") else {
            continue;
        };
        workflow::object(condition, &["field", "values"])?;
        let parent = fields[..i]
            .iter()
            .find(|f| f["key"] == condition["field"])
            .ok_or_else(|| bad("Choose an earlier question as the condition."))?;
        let values = condition["values"]
            .as_array()
            .filter(|x| !x.is_empty() && x.len() <= 30)
            .ok_or_else(|| bad("Choose one or more answers to show the question."))?;
        let mut seen = HashSet::new();
        for value in values {
            let valid = match parent["type"].as_str() {
                Some("checkbox") => {
                    values.len() == 1
                        && value.is_boolean()
                        && (*value == true || parent["required"] != true)
                }
                Some("select") => parent["options"]
                    .as_array()
                    .is_some_and(|opts| opts.contains(value)),
                _ => false,
            };
            if !valid || !seen.insert(value) {
                return Err(bad(
                    "Use a valid answer from a previous checkbox or select question just once.",
                ));
            }
        }
    }
    Ok(())
}

/// A hidden parent never activates its descendants, including an unchecked
/// condition. Missing answers do not count as an explicit false.
pub(crate) fn visible(snapshot: &Value, answers: &Value) -> ApiResult<HashSet<String>> {
    let mut shown = HashSet::new();
    let fields = snapshot["fields"]
        .as_array()
        .ok_or_else(|| bad("Missing form questions"))?;
    for q in fields {
        if snapshot["conditions_version"] == 1
            && let Some(condition) = q.get("show_if")
        {
            let key = text(condition, "field")?;
            if !shown.contains(key)
                || !answers.get(key).is_some_and(|value| {
                    condition["values"]
                        .as_array()
                        .is_some_and(|allowed| allowed.contains(value))
                })
            {
                continue;
            }
        }
        shown.insert(text(q, "key")?.to_owned());
    }
    Ok(shown)
}
/// Whitelist the inputs the patient sees. Older custom field metadata
/// stays inert even if its name now happens to match a new rule.
pub(crate) fn public_fields(snapshot: &Value) -> ApiResult<Vec<Value>> {
    let fields = snapshot["fields"]
        .as_array()
        .ok_or_else(|| bad("Missing form questions"))?;
    let mut output = Vec::with_capacity(fields.len());
    for q in fields {
        let mut item =
            json!({"label":q["label"],"type":q["type"],"key":q["key"],"required":q["required"]});
        if q["type"] == "select" {
            item["options"] = q["options"].clone();
        }
        if snapshot["conditions_version"] == 1
            && let Some(rule) = q.get("show_if")
        {
            item["show_if"] = rule.clone();
        }
        output.push(item);
    }
    Ok(output)
}
