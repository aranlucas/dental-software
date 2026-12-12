//! Canonical Universal identifiers shared by tooth-bearing records.
//! Clinical rendering and periodontal scope are separate from identifier validity.
pub(super) fn permanent(value: &str) -> bool {
    value
        .parse::<u8>()
        .is_ok_and(|n| (1..=32).contains(&n) && n.to_string() == value)
}
pub(super) fn universal(value: &str) -> bool {
    if permanent(value) {
        return true;
    }
    if value
        .parse::<u8>()
        .is_ok_and(|n| (51..=82).contains(&n) && n.to_string() == value)
    {
        return true;
    }
    matches!(value.as_bytes(), [b'A'..=b'T'] | [b'A'..=b'T', b'S'])
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn tooth_bearing_records_share_supernumerary_and_canonical_validation() {
        let c = Connection::open_in_memory().unwrap();
        init(&c).unwrap_or_else(|e| panic!("{}", e.1));
        let patient = insert(&c, "patients", json!({"name":"Tooth fixture"}))
            .unwrap_or_else(|e| panic!("{}", e.1));
        for (tooth, valid) in [
            ("1", true),
            ("32", true),
            ("51", true),
            ("82", true),
            ("A", true),
            ("T", true),
            ("AS", true),
            ("TS", true),
            ("33", false),
            ("50", false),
            ("83", false),
            ("0", false),
            ("01", false),
            ("+1", false),
            ("051", false),
            ("a", false),
            ("ASS", false),
            ("US", false),
            ("１", false),
        ] {
            let procedure = insert(
                &c,
                "procedures",
                json!({"patient_id":patient["id"],"code":"TEST","description":"Fictional","fee_cents":0,"tooth":tooth}),
            );
            assert_eq!(procedure.is_ok(), valid, "procedure {tooth:?}");
            let finding = insert(
                &c,
                "tooth_findings",
                json!({"patient_id":patient["id"],"tooth":tooth,"finding":"present","observed_date":Local::now().date_naive().to_string()}),
            );
            assert_eq!(finding.is_ok(), valid, "finding {tooth:?}");
            let metadata = imaging::validate_metadata(
                &json!({"name":"fixture.png","category":"Test","note":"","tooth":tooth,"revision":1}),
            );
            assert_eq!(metadata.is_ok(), valid, "image {tooth:?}");
        }
        assert!(
            imaging::validate_metadata(
                &json!({"name":"fixture.png","category":"Test","note":"","tooth":"","revision":1})
            )
            .is_ok()
        );
        assert!(!super::universal(""));
        assert!(!super::universal("A\n"));
        // The shared record boundary trims strings before domain validation.
        let trimmed=insert(&c,"procedures",json!({"patient_id":patient["id"],"code":"TEST","description":"Fictional","fee_cents":0,"tooth":" A\n"})).unwrap_or_else(|e|panic!("{}",e.1));
        assert_eq!(trimmed["tooth"], "A");
    }

    #[test]
    fn periodontal_scope_remains_ordinary_permanent_teeth() {
        let c = Connection::open_in_memory().unwrap();
        init(&c).unwrap_or_else(|e| panic!("{}", e.1));
        let patient = insert(&c, "patients", json!({"name":"Perio fixture"}))
            .unwrap_or_else(|e| panic!("{}", e.1));
        for (tooth, valid) in [
            ("1", true),
            ("32", true),
            ("A", false),
            ("AS", false),
            ("51", false),
            ("82", false),
            ("01", false),
        ] {
            let exam = json!({"patient_id":patient["id"],"provider":"Fictional","exam_date":Local::now().date_naive().to_string(),"notes":"","status":"draft","revision":1,"teeth":[{"tooth":tooth,"missing":true,"sites":[],"mobility":null,"furcation":null}]});
            assert_eq!(
                clinical::validate(&c, "perio_exams", &exam, 0).is_ok(),
                valid,
                "perio {tooth}"
            );
        }
    }
}
