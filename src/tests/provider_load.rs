use super::home_offices::office;
use super::ortho::call;
use super::*;

const PATH: &str = "/api/insights/providers?from=2099-01-01&to=2099-01-02";
fn seed(c: &Connection, k: &str, v: Value) {
    c.execute(
        "INSERT INTO records(kind,data) VALUES(?,?)",
        params![k, v.to_string()],
    )
    .unwrap();
}
fn interval(p: &str, r: &str, a: &str, b: &str) -> Value {
    json!({"start":format!("2099-01-01T{a}"),"end":format!("2099-01-01T{b}"),"provider":p,"operatory":r,"reason":"Internal record"})
}
fn summary(v: &Value, name: &str) -> Value {
    v["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["provider"] == name)
        .unwrap()["seconds"]
        .clone()
}
#[tokio::test]
async fn provider_load_unions_working_time_across_chairs_and_reports_each_shared_provider_role() {
    let (a, t, db) = demo_with_admin().await;
    {
        let c = db.lock().unwrap();
        for room in ["A", "B"] {
            seed(&c, "schedules", interval("Dr Lane", room, "08:00", "12:00"));
        }
        seed(&c, "schedules", interval("Hygiene", "A", "08:00", "10:00"));
        let mut b = interval("Dr Lane", "B", "09:00", "09:30");
        b["kind"] = json!("block");
        seed(&c, "schedules", b);
        let mut other = interval("Unavailable", "A", "10:00", "11:00");
        other["kind"] = json!("block");
        seed(&c, "schedules", other);
        let mut shared = interval("Dr Lane", "A", "08:00", "09:00");
        shared["secondary_provider"] = json!("Hygiene");
        shared["is_hygiene"] = json!(true);
        shared["is_mirrored"] = json!(true);
        shared["pattern"] = json!("XX//XXXX//XX");
        shared["pattern_secondary"] = json!("//XX////XX//");
        shared["patient_id"] = json!(1);
        shared["status"] = json!("completed");
        seed(&c, "appointments", shared);
        let mut extra = interval("Dr Lane", "B", "08:10", "08:40");
        extra["status"] = json!("scheduled");
        seed(&c, "appointments", extra);
        let mut cancelled = interval("Dr Lane", "B", "09:30", "10:00");
        cancelled["status"] = json!("cancelled");
        seed(&c, "appointments", cancelled);
        let mut broken = interval("Dr Lane", "B", "10:00", "10:15");
        broken["status"] = json!("broken");
        seed(&c, "appointments", broken);
        let slot = interval("Dr Lane", "B", "11:00", "11:30");
        seed(
            &c,
            "opening_offers",
            json!({"status":"held","slot":slot,"expires":4102444800_i64}),
        );
    }
    let admin = call(&a, &t, PATH, Value::Null, 200).await;
    let h = summary(&admin, "Hygiene");
    let p = summary(&admin, "Dr Lane");
    assert_eq!(h["treating"], 2400);
    assert_eq!(h["completed"], 2400);
    assert_eq!(h["visiting"], 0);
    assert_eq!(p["published"], 4 * 3600);
    assert_eq!(p["open"], 210 * 60);
    assert_eq!(p["blocked"], 1800);
    assert_eq!(p["booked"], 40 * 60);
    assert_eq!(p["used"], 40 * 60);
    assert_eq!(p["overlap"], 600);
    assert_eq!(p["completed"], 1200);
    assert_eq!(p["treating"], 1800);
    assert_eq!(p["visiting"], 600);
    assert_eq!(p["broken"], 900);
    assert_eq!(p["held"], 1800);
    assert_eq!(p["free"], 140 * 60);
    for role in ["read_only", "clinician", "receptionist", "billing"] {
        let person = demo_staff(&a, &t, role).await;
        let data = call(&a, &person, PATH, Value::Null, 200).await;
        assert_eq!(data["rows"], admin["rows"]);
        for key in [
            "Internal record",
            "patient_id",
            "amount_cents",
            "procedure_ids",
            "ledger",
            "Alex Rivera",
        ] {
            assert!(!data.to_string().contains(key));
        }
    }
}
#[tokio::test]
async fn provider_load_follows_room_assignment_across_midnight_clips_gaps_and_shows_time_outside_work()
 {
    let (a, t, db) = demo_with_admin().await;
    let west = office(&a, &t, "WEST").await;
    let east = office(&a, &t, "EAST").await;
    {
        let c = db.lock().unwrap();
        for (s, day) in [(&west, "2099-01-01"), (&east, "2099-01-02")] {
            seed(
                &c,
                "room_placements",
                json!({"room":"Overnight","site_id":s["id"],"effective":day}),
            );
        }
        seed(
            &c,
            "schedules",
            json!({"start":"2099-01-01T23:00","end":"2099-01-02T01:00","provider":"Dr Oak","operatory":"Overnight"}),
        );
        seed(
            &c,
            "appointments",
            json!({"start":"2099-01-01T23:30","end":"2099-01-02T01:15","provider":"Dr Oak","operatory":"Overnight","status":"scheduled"}),
        );
    }
    let view = call(&a, &t, PATH, Value::Null, 200).await;
    assert_eq!(view["rows"].as_array().unwrap().len(), 2);
    let left = call(
        &a,
        &t,
        &format!("{PATH}&site_id={}", west["id"]),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(left["rows"].as_array().unwrap().len(), 1);
    assert_eq!(left["rows"][0]["gaps"][0]["seconds"], 1800);
    let right = call(
        &a,
        &t,
        &format!("{PATH}&site_id={}", east["id"]),
        Value::Null,
        200,
    )
    .await;
    let p = summary(&right, "Dr Oak");
    assert_eq!(p["booked"], 4500);
    assert_eq!(p["outside"], 900);
    assert_eq!(p["used"], 3600);
    assert_eq!(
        call(&a, &t, &format!("{PATH}&site_id=0"), Value::Null, 200).await["rows"],
        json!([])
    );
    call(
        &a,
        &t,
        "/api/insights/providers?from=2099-01-01&to=2101-01-01",
        Value::Null,
        422,
    )
    .await;
}
