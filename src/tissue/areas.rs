//! One schematic is used by the server and browser. Coordinates identify
//! a spot on the diagram, and never supply anatomical size measurements.
use super::*;
use serde::Deserialize;
use std::sync::LazyLock;
#[derive(Deserialize)]
pub(super) struct Region {
    pub id: String,
    pub name: String,
    points: Vec<(i64, i64)>,
}
const DATA: &str = include_str!("../../static/oral-regions.json");
static MAP: LazyLock<Vec<Region>> =
    LazyLock::new(|| serde_json::from_str(DATA).expect("bundled oral diagram"));
static VIEW: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(DATA).expect("bundled oral regions"));
pub(crate) fn catalog() -> &'static Value {
    &VIEW
}
pub(super) fn find(id: &str) -> ApiResult<&'static Region> {
    MAP.iter()
        .find(|r| r.id == id)
        .ok_or_else(|| bad("Select an area on the diagram."))
}
impl Region {
    pub(super) fn contains(&self, x: i64, y: i64) -> bool {
        if !(0..=820).contains(&x) || !(0..=610).contains(&y) {
            return false;
        }
        let mut inside = false;
        for (&(ax, ay), &(bx, by)) in self.points.iter().zip(self.points.iter().cycle().skip(1)) {
            let cross = (x - ax) * (by - ay) - (y - ay) * (bx - ax);
            if cross == 0
                && (ax.min(bx)..=ax.max(bx)).contains(&x)
                && (ay.min(by)..=ay.max(by)).contains(&y)
            {
                return true;
            }
            if (ay > y) != (by > y) && (cross < 0) == (by > ay) {
                inside = !inside;
            }
        }
        inside
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tissue_map_centres_are_unique_and_selectable() {
        let mut ids = BTreeSet::new();
        for item in catalog().as_array().unwrap() {
            let id = item["id"].as_str().unwrap();
            assert!(ids.insert(id));
            let x = item["x"].as_i64().unwrap();
            let y = item["y"].as_i64().unwrap();
            let matched = MAP
                .iter()
                .filter(|r| r.contains(x, y))
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>();
            assert_eq!(matched, vec![id]);
        }
        assert_eq!(ids.len(), 21);
    }
}
