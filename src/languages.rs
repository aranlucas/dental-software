//! Staff name a language once for written content. The code, public name
//! and internal label are equally valid exact patient language preferences.
use super::*;

pub(crate) fn labels(v: &Value) -> impl Iterator<Item = String> + '_ {
    ["language", "name", "alias"]
        .into_iter()
        .filter_map(|k| v[k].as_str().map(str::to_lowercase))
}
pub(crate) fn validate(v: &Value) -> ApiResult<()> {
    let tag = v["language"].as_str().unwrap_or("");
    let (base, region) = tag
        .split_once('-')
        .map_or((tag, None), |(base, region)| (base, Some(region)));
    if !(2..=3).contains(&base.len())
        || !base.bytes().all(|c| c.is_ascii_lowercase())
        || region.is_some_and(|r| r.len() != 2 || !r.bytes().all(|c| c.is_ascii_uppercase()))
    {
        return Err(bad(
            "Use two or three lowercase language letters and an optional region, such as es or pt-BR.",
        ));
    }
    for field in ["name", "alias"] {
        if !v[field].as_str().is_some_and(|s| {
            !s.is_empty() && s.trim() == s && s.len() <= 60 && !s.chars().any(char::is_control)
        }) {
            return Err(bad(
                "Enter the patient and staff names for this language in 1–60 bytes without line breaks.",
            ));
        }
    }
    Ok(())
}
