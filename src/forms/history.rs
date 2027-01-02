//! A correction revises one intake encounter. Order encounters by their
//! original signatures, even if an older encounter was amended yesterday.
use super::*;
pub(super) struct Series {
    roots: Vec<Value>,
    next: BTreeMap<i64, Value>,
    parent: BTreeMap<i64, i64>,
}
impl Series {
    pub(super) fn read(c: &Connection, target: &Value) -> ApiResult<Self> {
        let pid = integer(target, "patient_id")?;
        let mut roots = BTreeMap::new();
        let mut next = BTreeMap::new();
        let mut parent = BTreeMap::new();
        for f in patient_records(c, "patient_forms", pid)? {
            if f["template_id"] != target["template_id"] {
                continue;
            }
            if let Some(id) = f["correction"]["source_id"].as_i64() {
                let child = integer(&f, "id")?;
                parent.insert(child, id);
                if id >= child || next.insert(id, f).is_some() {
                    return Err(conflict("Review conflicting intake corrections."));
                }
            } else if f["status"] == "final" {
                let at = chrono::DateTime::parse_from_rfc3339(text(&f, "finalized_at")?)
                    .map_err(|_| bad("Invalid intake date."))?;
                roots.insert((at, integer(&f, "id")?), f);
            }
        }
        Ok(Self {
            roots: roots.into_values().collect(),
            next,
            parent,
        })
    }
    fn corrected<'a>(&'a self, mut source: &'a Value) -> ApiResult<Option<&'a Value>> {
        loop {
            verify(source)?;
            let Some(replacement) = self.next.get(&integer(source, "id")?) else {
                answers(&source["template_snapshot"], &source["answers"], true)?;
                return Ok(Some(source));
            };
            if replacement["status"] != "final" {
                return Ok(None);
            }
            if replacement["correction"]["source_sha256"] != source["sha256"]
                || replacement.get("translation") != source.get("translation")
                || replacement["template_snapshot"] != source["template_snapshot"]
                || replacement["patient_snapshot"] != source["patient_snapshot"]
            {
                return Err(conflict("Check the integrity of the intake correction."));
            }
            source = replacement;
        }
    }
    pub(super) fn latest(&self) -> ApiResult<Option<&Value>> {
        let Some(last) = self.roots.last() else {
            return Ok(None);
        };
        self.corrected(last)
    }
    pub(super) fn encounter(&self, selected: &Value) -> ApiResult<usize> {
        let id = integer(selected, "id")?;
        if self.next.contains_key(&id) {
            return Err(conflict(
                "A correction has been started. Use the latest signed correction.",
            ));
        }
        let mut root = id;
        while let Some(&previous) = self.parent.get(&root) {
            root = previous;
        }
        let i = self
            .roots
            .iter()
            .position(|x| x["id"] == root)
            .ok_or_else(|| conflict("Missing original intake."))?;
        if self
            .corrected(&self.roots[i])?
            .is_none_or(|f| f["id"] != id)
        {
            return Err(conflict("Review the latest signed correction."));
        }
        Ok(i)
    }
    pub(super) fn previous(&self, i: usize) -> ApiResult<Option<&Value>> {
        if i == 0 {
            return Ok(None);
        }
        self.corrected(&self.roots[i - 1])
    }
    pub(super) fn newer(&self, i: usize) -> usize {
        self.roots.len() - i - 1
    }
}
