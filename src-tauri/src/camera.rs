//! Desktop camera requests are scoped to the foreground, the current staff
//! session, an active patient and a per-run nonce. Preview calls stay passive.
use super::{Router, State, Value, dispatch, speech};
use serde::Deserialize;
use tauri::WebviewWindow;
const CLOSED: &str =
    "Camera unavailable. Check the staff login, camera permission and selected patient.";

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Operation {
    Reserve,
    Start,
    Poll,
    Freeze,
    Heartbeat,
    Cancel,
}
impl Operation {
    fn name(self) -> &'static str {
        match self {
            Self::Reserve => "reserve",
            Self::Start => "start",
            Self::Poll => "poll",
            Self::Freeze => "freeze",
            Self::Heartbeat => "heartbeat",
            Self::Cancel => "cancel",
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CameraInput {
    operation: Operation,
    nonce: String,
    patient_id: Option<i64>,
    #[serde(default)]
    portrait: bool,
    identity: Option<Value>,
    device: Option<String>,
    height: Option<i32>,
    serial: Option<i32>,
}
impl CameraInput {
    fn valid(&self) -> bool {
        speech::valid_nonce(&self.nonce)
            && (self.operation == Operation::Cancel
                || self.patient_id.is_some_and(|v| v > 0)
                    && self.identity.as_ref().is_some_and(Value::is_object)
                    && self.device.as_ref().is_none_or(|s| {
                        s.is_empty()
                            || s.len() == 36
                                && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
                    })
                    && matches!(self.height, None | Some(480 | 720 | 1080))
                    && if self.operation == Operation::Freeze {
                        self.serial.is_some_and(|s| s > 0)
                    } else {
                        self.serial.is_none()
                    })
    }
    fn cancel(&self) {
        let _ = native("cancel", &self.nonce, "", "", 0, 0);
    }
}
async fn owner(router: Router, input: &CameraInput, token: &str) -> Result<String, String> {
    let body = serde_json::json!({"patient_id":input.patient_id,"identity":input.identity});
    let response = dispatch(
        router,
        "POST",
        if input.portrait {
            "/api/photos/access"
        } else {
            "/api/capture/access"
        },
        Some(body),
        Some(token),
    )
    .await
    .map_err(|_| CLOSED)?;
    if response.status != 200 {
        return Err(CLOSED.into());
    }
    let v: Value = serde_json::from_slice(&response.body).map_err(|_| CLOSED)?;
    v["binding"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_owned)
        .ok_or_else(|| CLOSED.into())
}
#[tauri::command]
pub(super) async fn local_camera(
    window: WebviewWindow,
    router: State<'_, Router>,
    request: CameraInput,
    session_token: Option<String>,
) -> Result<Value, String> {
    let allowed = || {
        speech::allowed_page(window.label(), &window.url().map_err(|_| CLOSED)?)
            .then_some(())
            .ok_or(CLOSED)
    };
    if !request.valid() || allowed().is_err() {
        return Err(CLOSED.into());
    }
    if request.operation == Operation::Cancel {
        request.cancel();
        return Ok(serde_json::json!({"state":"closed"}));
    }
    let token = session_token.as_deref().unwrap_or_default();
    let check = || owner(router.inner().clone(), &request, token);
    let identity = match check().await {
        Ok(id) if window.is_focused().unwrap_or(false) => id,
        _ => {
            request.cancel();
            return Err(CLOSED.into());
        }
    };
    let operation = request.operation.name();
    let key = request.nonce.clone();
    let device = request.device.clone().unwrap_or_default();
    let height = request.height.unwrap_or(720);
    let serial = request.serial.unwrap_or(0);
    let binding = identity.clone();
    let reply = tauri::async_runtime::spawn_blocking(move || {
        native(operation, &key, &binding, &device, height, serial)
    })
    .await
    .map_err(|_| CLOSED)?;
    // A frame may have been prepared during sign-out, a chart change, focus
    // loss or permission revocation. Never return it to the changed window.
    if reply.is_err()
        || allowed().is_err()
        || !window.is_focused().unwrap_or(false)
        || !check().await.is_ok_and(|id| id == identity)
    {
        request.cancel();
        return Err(CLOSED.into());
    }
    reply
}
#[cfg(target_os = "macos")]
mod apple {
    use super::{CLOSED, Value};
    use std::ffi::{CStr, CString, c_char, c_int};
    unsafe extern "C" {
        fn enamel_camera(
            operation: *const c_char,
            key: *const c_char,
            identity: *const c_char,
            device: *const c_char,
            height: c_int,
            serial: c_int,
        ) -> *mut c_char;
        fn enamel_camera_free(p: *mut c_char);
        fn enamel_camera_interrupt();
    }
    pub(super) fn native(
        op: &str,
        nonce: &str,
        identity: &str,
        device: &str,
        height: i32,
        serial: i32,
    ) -> Result<Value, String> {
        let string = |s: &str| CString::new(s).map_err(|_| CLOSED.to_owned());
        let op = string(op)?;
        let key = string(nonce)?;
        let owner = string(identity)?;
        let device = string(device)?;
        // SAFETY: input strings live through the synchronous operation. Strings
        // needed by a native callback have their own Objective-C ownership.
        let bytes = unsafe {
            enamel_camera(
                op.as_ptr(),
                key.as_ptr(),
                owner.as_ptr(),
                device.as_ptr(),
                height,
                serial,
            )
        };
        if bytes.is_null() {
            return Err(CLOSED.into());
        }
        // SAFETY: the bridge allocates one NUL-terminated JSON buffer and the
        // parsed value owns its strings. Free that buffer on parse errors as well.
        let result = unsafe { serde_json::from_slice(CStr::from_ptr(bytes).to_bytes()) };
        unsafe { enamel_camera_free(bytes) };
        result.map_err(|_| CLOSED.to_owned())
    }
    pub(crate) fn interrupt() {
        // SAFETY: the camera serial queue owns cancellation and takes no pointers.
        unsafe { enamel_camera_interrupt() };
    }
}
#[cfg(target_os = "macos")]
pub(super) use apple::interrupt;
#[cfg(target_os = "macos")]
use apple::native;
#[cfg(not(target_os = "macos"))]
fn native(_: &str, _: &str, _: &str, _: &str, _: i32, _: i32) -> Result<Value, String> {
    Err(CLOSED.into())
}
#[cfg(not(target_os = "macos"))]
pub(super) fn interrupt() {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_commands_restrict_session_and_device_parameters() {
        let mut v = serde_json::json!({"nonce":"afea0123afea0123afea0123afea0123","operation":"poll","patientId":1,"identity":{"name":"Alex Rivera","dob":"1990-04-12"}});
        let valid =
            |d: &Value| serde_json::from_value::<CameraInput>(d.clone()).is_ok_and(|c| c.valid());
        assert!(valid(&v));
        for (key, x) in [
            ("serial", serde_json::json!(1)),
            ("device", serde_json::json!("file:///dev")),
            ("height", serde_json::json!(1)),
            ("patientId", serde_json::json!(0)),
            ("operation", serde_json::json!("freeze")),
            ("other", serde_json::json!(true)),
        ] {
            let mut changed = v.clone();
            changed[key] = x;
            assert!(!valid(&changed));
        }
        v["operation"] = serde_json::json!("freeze");
        v["serial"] = serde_json::json!(10);
        assert!(valid(&v));
        let cancel = serde_json::json!({"operation":"cancel","nonce":v["nonce"]});
        assert!(valid(&cancel));
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn camera_frame_harness_checks_timing_and_cancellation_without_opening_devices() {
        use std::process::Command;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("camera-mocks");
        let status = Command::new("xcrun")
            .args([
                "--sdk",
                "macosx",
                "clang",
                "-Wall",
                "-Werror",
                "-fobjc-arc",
                "-fblocks",
                "-framework",
                "AVFoundation",
                "-framework",
                "AppKit",
                "-framework",
                "CoreGraphics",
                "-framework",
                "CoreMedia",
                "-framework",
                "CoreImage",
                "-framework",
                "Foundation",
                "-framework",
                "CoreVideo",
                "-framework",
                "ImageIO",
                "native/camera-tests.m",
                "-o",
            ])
            .arg(&exe)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(Command::new(exe).status().unwrap().success());
    }
}
