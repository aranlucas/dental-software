fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=native/speech.m");
        println!("cargo:rerun-if-changed=native/camera.m");
        println!("cargo:rerun-if-changed=Info.plist");
        println!("cargo:rerun-if-changed=Entitlements.plist");
        cc::Build::new()
            .file("native/speech.m")
            .file("native/camera.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("enamel_media");
        for framework in [
            "AppKit",
            "AVFoundation",
            "Foundation",
            "CoreImage",
            "CoreVideo",
            "CoreMedia",
            "CoreGraphics",
            "ImageIO",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,Speech");
    }
    tauri_build::build()
}
