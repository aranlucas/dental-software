//! Temporary WebRTC handshakes. The first participant requests a call. The
//! offer is only accepted after both participants request connection.
use super::*;

fn side(staff: bool) -> &'static str {
    if staff { "host_media" } else { "guest_media" }
}
fn ready(room: &Value) -> bool {
    room[side(true)] == true && room[side(false)] == true
}
fn devices(staff: bool) -> &'static str {
    if staff {
        "host_devices"
    } else {
        "guest_devices"
    }
}
fn key(staff: bool) -> &'static str {
    if staff { "offer" } else { "answer" }
}
fn generation(room: &Value) -> i64 {
    room["generation"].as_i64().unwrap_or_default()
}
pub(super) fn project(room: &Value, staff: bool) -> Value {
    let remote = if ready(room) {
        room[key(!staff)].clone()
    } else {
        Value::Null
    };
    json!({"local":room[side(staff)]==true,"peer":room[side(!staff)]==true,
      "devices":room[devices(!staff)],"generation":generation(room),"remote":remote,"published":room[key(staff)].is_string()})
}
fn validate_sdp(s: &str) -> ApiResult<()> {
    if s.len() > 65536
        || !s.starts_with("v=0\r\n")
        || s.chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\t' | '\r' | '\n'))
    {
        return Err(bad("Invalid call description."));
    }
    let mut audio = 0;
    let mut video = 0;
    for line in s.lines() {
        if line.starts_with("m=audio ") {
            audio += 1;
        } else if line.starts_with("m=video ") {
            video += 1;
        } else if line.starts_with("m=")
            || (line.starts_with("a=candidate:")
                && !line.contains(" typ host ")
                && !line.ends_with(" typ host"))
        {
            return Err(bad("Use only local audio and video for this visit."));
        }
    }
    if audio != 1
        || video != 1
        || !s
            .lines()
            .any(|line| line.starts_with("a=fingerprint:sha-256 "))
    {
        return Err(bad(
            "Check the browser's audio and video connection settings.",
        ));
    }
    Ok(())
}
pub(super) fn change(room: &mut Value, v: &Value, staff: bool) -> ApiResult<()> {
    let next = integer(v, "generation")?;
    if generation(room) != next {
        return Err(bad(
            "The other person changed the call. Reconnect from the visit.",
        ));
    }
    let op = text(v, "operation")?;
    if op != "devices" && (v.get("camera").is_some() || v.get("microphone").is_some()) {
        return Err(bad("Unexpected device settings."));
    }
    match op {
        "devices" if ready(room) && room["answer"].is_string() && v.get("sdp").is_none() => {
            if !v["camera"].is_boolean() || !v["microphone"].is_boolean() {
                return Err(bad("Check the microphone and camera indicators."));
            }
            room[devices(staff)] = json!({"camera":v["camera"],"microphone":v["microphone"]});
        }
        "connect" if v.get("sdp").is_none() => {
            room[side(staff)] = json!(true);
        }
        "disconnect" if v.get("sdp").is_none() => {
            room[side(true)] = json!(false);
            room[side(false)] = json!(false);
            room["generation"] = json!(
                next.checked_add(1)
                    .ok_or_else(|| bad("Close this visit and try again."))?
            );
            room[devices(true)] = Value::Null;
            room[devices(false)] = Value::Null;
            room["offer"] = Value::Null;
            room["answer"] = Value::Null;
        }
        "publish" if ready(room) && (staff || room["offer"].is_string()) => {
            let s = v["sdp"]
                .as_str()
                .ok_or_else(|| bad("Missing call description."))?;
            validate_sdp(s)?;
            let prior = &room[key(staff)];
            if !prior.is_null() && prior != s {
                return Err(bad("Reconnect to change the call description."));
            }
            room[key(staff)] = json!(s);
        }
        _ => {
            return Err(bad(
                "Both participants must connect before starting the call.",
            ));
        }
    }
    Ok(())
}
