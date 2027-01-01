use super::*;
fn width(q: &Value) -> ApiResult<usize> {
    Ok(match q["kind"].as_str() {
        Some("recommend") => 11,
        Some("rating") => 5,
        Some("yes_no") => 2,
        Some("choice" | "multiple") => q["options"]
            .as_array()
            .ok_or_else(|| bad("Check the survey choices."))?
            .len(),
        _ => return Err(bad("This question cannot be counted.")),
    })
}
fn indexes(q: &Value, answer: &Value) -> ApiResult<Vec<usize>> {
    let n = width(q)?;
    let offset = u64::from(q["kind"] == "rating");
    let array = if q["kind"] == "multiple" {
        answer
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= n)
            .map(Vec::as_slice)
            .ok_or_else(|| bad("Choose one or more available answers."))?
    } else {
        std::slice::from_ref(answer)
    };
    let mut unique = BTreeSet::new();
    for x in array {
        let index = x
            .as_u64()
            .and_then(|i| i.checked_sub(offset))
            .filter(|i| *i < n as u64)
            .ok_or_else(|| bad("Use an available answer."))?;
        if !unique.insert(index as usize) {
            return Err(bad("Select an option only once."));
        }
    }
    Ok(unique.into_iter().collect())
}
fn evaluate(form: &Value, v: &Value) -> ApiResult<Vec<Value>> {
    let questions = form["questions"]
        .as_array()
        .ok_or_else(|| bad("Check this survey version."))?;
    let answers = v["answers"]
        .as_array()
        .filter(|a| a.len() == questions.len())
        .ok_or_else(|| bad("Check the survey questions."))?;
    let mut results = vec![];
    let mut any = false;
    for (q, a) in questions.iter().zip(answers) {
        if a.is_null() {
            if q["required"] == true {
                return Err(bad("Answer each required question."));
            }
            results.push(Value::Null);
            continue;
        }
        any = true;
        if q["kind"] == "comment" {
            let s = a
                .as_str()
                .map(str::trim)
                .filter(|s| {
                    !s.is_empty()
                        && s.chars().count() <= 1500
                        && !s
                            .chars()
                            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                })
                .ok_or_else(|| bad("Use 1–1,500 characters in a comment."))?;
            results.push(json!(s));
        } else {
            indexes(q, a)?;
            results.push(a.clone());
        }
    }
    if !any {
        return Err(bad("Answer at least one question to submit."));
    }
    Ok(results)
}
fn increment(field: &mut Value) -> ApiResult<()> {
    *field = json!(
        field
            .as_u64()
            .and_then(|v| v.checked_add(1))
            .ok_or_else(|| conflict("Check the survey totals."))?
    );
    Ok(())
}
/// This branch never stores a per-person answer vector, a visit identifier
/// or a pass reference. Only per-option counts survive submission.
fn aggregate(c: &Connection, form: &Value, answers: &[Value]) -> ApiResult<()> {
    let prior = list(c, SUMMARY)?
        .into_iter()
        .find(|r| r["edition_id"] == form["id"]);
    let questions = form["questions"]
        .as_array()
        .ok_or_else(|| bad("Check this survey version."))?;
    let mut total = if let Some(x) = prior {
        x
    } else {
        let rows = questions
            .iter()
            .map(|q| Ok(json!({"answered":0,"counts":vec![0;width(q)?]})))
            .collect::<ApiResult<Vec<_>>>()?;
        json!({"edition_id":form["id"],"questions":rows,"total":0})
    };
    increment(&mut total["total"])?;
    for (i, (q, a)) in questions.iter().zip(answers).enumerate() {
        if a.is_null() {
            continue;
        }
        let result = &mut total["questions"][i];
        increment(&mut result["answered"])?;
        for n in indexes(q, a)? {
            increment(&mut result["counts"][n])?;
        }
    }
    if let Some(id) = total["id"].as_i64() {
        increment(&mut total["revision"])?;
        save(c, SUMMARY, id, &total)?;
    } else {
        create(c, SUMMARY, total)?;
    }
    Ok(())
}
pub(super) fn save_response(
    c: &Connection,
    form: &Value,
    link: &Value,
    v: &Value,
) -> ApiResult<()> {
    if v["confirm"] != true {
        return Err(bad("Check the answers and confirm before submitting."));
    }
    if form["mode"] == "unlinked" {
        object(v, &["action", "answers", "confirm"])?;
        return aggregate(c, form, &evaluate(form, v)?);
    }
    object(v, &["action", "answers", "followup", "confirm"])?;
    let follow = v["followup"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to request a follow-up."))?;
    let answers = evaluate(form, v)?;
    create(
        c,
        RESPONSE,
        json!({"survey_id":root(form),"edition_id":form["id"],"patient_id":link["patient_id"],"appointment_id":link["appointment_id"],"visit_date":link["date"],"provider":link["provider"],"operatory":link["operatory"],"answers":answers,"followup":follow}),
    )?;
    Ok(())
}
