//! Private, one-use dictation sessions for the bundled clinical workspace.
//! Audio and the native recognizer stay in process. Only a final result
//! crosses IPC, after checking the original staff session again.
use super::{Router, State, Value, dispatch};
use serde::Deserialize;
use tauri::WebviewWindow;

const UNAVAILABLE: &str = "On-device recognition is unavailable.";
const DENIED: &str = "Sign in with clinical editing access.";

#[derive(Copy, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Operation {
    Reserve,
    Start,
    Poll,
    Finish,
    Cancel,
}

impl Operation {
    fn name(self) -> &'static str {
        match self {
            Self::Reserve => "reserve",
            Self::Start => "start",
            Self::Poll => "poll",
            Self::Finish => "finish",
            Self::Cancel => "cancel",
        }
    }
}

pub(super) fn allowed_page(label: &str, url: &tauri::Url) -> bool {
    label == "main"
        && url.scheme() == "tauri"
        && url.host_str() == Some("localhost")
        && matches!(url.path(), "" | "/" | "/index.html")
}

pub(super) fn valid_nonce(nonce: &str) -> bool {
    nonce.len() == 32 && nonce.bytes().all(|c| c.is_ascii_hexdigit())
}

async fn owner(router: Router, token: &str) -> Result<String, String> {
    let response = dispatch(router, "GET", "/api/access/dictation", None, Some(token))
        .await
        .map_err(|_| DENIED)?;
    if response.status != 200 {
        return Err(DENIED.into());
    }
    let v: Value = serde_json::from_slice(&response.body).map_err(|_| DENIED)?;
    v["session_id"]
        .as_str()
        .filter(|s| {
            s.len() == 22
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        })
        .map(str::to_owned)
        .ok_or_else(|| DENIED.to_string())
}

#[tauri::command]
pub(super) async fn local_speech(
    window: WebviewWindow,
    router: State<'_, Router>,
    operation: Operation,
    nonce: String,
    command: bool,
    session_token: Option<String>,
) -> Result<Value, String> {
    if !valid_nonce(&nonce)
        || !allowed_page(window.label(), &window.url().map_err(|_| UNAVAILABLE)?)
    {
        return Err(UNAVAILABLE.into());
    }
    if operation == Operation::Cancel {
        return native(operation.name(), &nonce, "", false);
    }
    let Some(token) = session_token else {
        return Err(DENIED.into());
    };
    let identity = match owner(router.inner().clone(), &token).await {
        Ok(id) => id,
        Err(e) => {
            let _ = native("cancel", &nonce, "", false);
            return Err(e);
        }
    };
    native(operation.name(), &nonce, &identity, command)
}

#[cfg(target_os = "macos")]
mod apple {
    use super::{UNAVAILABLE, Value};
    use std::ffi::{CStr, CString, c_char, c_int};
    unsafe extern "C" {
        fn enamel_speech(
            op: *const c_char,
            key: *const c_char,
            identity: *const c_char,
            command: c_int,
        ) -> *mut c_char;
        fn enamel_speech_free(reply: *mut c_char);
        fn enamel_speech_interrupt();
    }
    pub(super) fn native(
        op: &str,
        key: &str,
        identity: &str,
        command: bool,
    ) -> Result<Value, String> {
        let op = CString::new(op).map_err(|_| UNAVAILABLE)?;
        let key = CString::new(key).map_err(|_| UNAVAILABLE)?;
        let identity = CString::new(identity).map_err(|_| UNAVAILABLE)?;
        // SAFETY: each null-terminated argument lives through the synchronous
        // call. The bridge copies values it retains into owned NSStrings.
        let response =
            unsafe { enamel_speech(op.as_ptr(), key.as_ptr(), identity.as_ptr(), command.into()) };
        if response.is_null() {
            return Err(UNAVAILABLE.into());
        }
        // SAFETY: native allocates one null-terminated JSON buffer per reply.
        // Parse it to owned values before freeing it, including on parse errors.
        let result = unsafe { serde_json::from_slice(CStr::from_ptr(response).to_bytes()) };
        unsafe { enamel_speech_free(response) };
        result.map_err(|_| UNAVAILABLE.to_owned())
    }
    pub(crate) fn interrupt() {
        // SAFETY: no pointers. The bridge serializes cancellation on the main queue.
        unsafe { enamel_speech_interrupt() };
    }
}

#[cfg(target_os = "macos")]
pub(super) use apple::interrupt;
#[cfg(target_os = "macos")]
use apple::native;

#[cfg(not(target_os = "macos"))]
fn native(_: &str, _: &str, _: &str, _: bool) -> Result<Value, String> {
    Err(UNAVAILABLE.into())
}
#[cfg(not(target_os = "macos"))]
pub(super) fn interrupt() {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speech_only_accepts_the_local_main_workspace_and_specific_capture() {
        for page in ["tauri://localhost/", "tauri://localhost/index.html"] {
            assert!(allowed_page("main", &page.parse().unwrap()));
            assert!(!allowed_page("guest", &page.parse().unwrap()));
        }
        for page in [
            "tauri://localhost/portal.html",
            "https://localhost/",
            "tauri://example.org/index.html",
            "tauri://localhost/welcome.html",
            "tauri://localhost/specialist.html",
        ] {
            assert!(!allowed_page("main", &page.parse().unwrap()));
        }
        assert!(valid_nonce("00112233445566778899aabbccddeeff"));
        assert!(!valid_nonce("xy"));
        assert!(!valid_nonce(&"z".repeat(32)));
    }
    #[test]
    fn speech_rejects_unrecognized_operations() {
        assert!(serde_json::from_str::<Operation>("\"write\"").is_err());
        for op in ["reserve", "start", "poll", "finish", "cancel"] {
            assert_eq!(
                serde_json::from_value::<Operation>(Value::from(op))
                    .unwrap()
                    .name(),
                op
            );
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn speech_lifecycle_harness_does_not_open_a_device() {
        use std::process::Command;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("speech-mocks");
        let status = Command::new("xcrun")
            .args([
                "--sdk",
                "macosx",
                "clang",
                "-fobjc-arc",
                "-fblocks",
                "-Wall",
                "-Werror",
                "-framework",
                "AppKit",
                "-framework",
                "Speech",
                "-framework",
                "AVFoundation",
                "-framework",
                "Foundation",
                "native/speech-tests.m",
                "-o",
            ])
            .arg(&exe)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(Command::new(exe).status().unwrap().success());
    }
}
