use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rustc-check-cfg=cfg(axio_appkit)");
    println!("cargo:rustc-check-cfg=cfg(axio_apple_voice)");
    let target = env::var("CARGO_CFG_TARGET_OS");
    if target.as_deref() == Ok("windows") {
        println!("cargo:rerun-if-env-changed=GPUI_SHADERS_DIR");
        if env::var("HOST").is_ok_and(|host| !host.contains("-windows-"))
            && env::var_os("GPUI_SHADERS_DIR").is_none()
        {
            // GPUI permits cross-target checks with empty shader objects.
            println!(
                "cargo:warning=This Windows build can run tests but cannot open a desktop window. Set GPUI_SHADERS_DIR to the matching compiled shaders or build on Windows."
            );
        }
    }
    if target.as_deref() == Ok("macos") && env::var_os("CARGO_FEATURE_WINDOW_TRIAL").is_some() {
        compile_view("Accessibility", "tests/window/Accessibility.m");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
    if target.as_deref() != Ok("macos") || env::var_os("CARGO_FEATURE_PORTABLE_UI").is_some() {
        return;
    }
    if env::var_os("CARGO_FEATURE_NAVIGATION_TRIAL").is_some() {
        println!("cargo:rerun-if-changed=tests/window/FileDrag.h");
        compile_view("TextInput", "tests/window/TextInput.m");
    }
    println!("cargo:rustc-cfg=axio_appkit");
    println!("cargo:rustc-cfg=axio_apple_voice");
    println!("cargo:rerun-if-changed=src/Gutter.h");
    println!("cargo:rerun-if-changed=src/Match.h");
    println!("cargo:rerun-if-changed=src/Pasteboard.h");
    println!("cargo:rerun-if-changed=src/ShortField.h");
    println!("cargo:rerun-if-changed=src/TextScale.h");
    for name in [
        "TextView",
        "Transcript",
        "Find",
        "Trash",
        "Notify",
        "Motion",
    ] {
        compile_view(name, &format!("src/{name}.m"));
    }
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=UserNotifications");
    compile_speech();
}

// Conversations on this device belong to the trial build only.
fn conversations() -> bool {
    env::var_os("CARGO_FEATURE_VOICE_LOCAL").is_some()
}

fn compile_speech() {
    let mut sources = vec!["src/LocalSpeech.swift"];
    let mut system = "macosx14.2";
    if conversations() {
        sources.push("src/Conversation.swift");
        system = "macosx26.0";
    }
    for source in &sources {
        println!("cargo:rerun-if-changed={source}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("LocalSpeech.o");
    let target = env::var("TARGET")
        .unwrap()
        .replace("aarch64", "arm64")
        .replace("darwin", system);
    assert!(
        Command::new("xcrun")
            .args([
                "swiftc",
                "-target",
                &target,
                "-warnings-as-errors",
                "-parse-as-library",
                "-whole-module-optimization",
                "-module-name",
                "AxioSpeech",
                "-emit-object",
            ])
            .args(&sources)
            .arg("-o")
            .arg(&out)
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-arg={}", out.display());
    let sdk = Command::new("xcrun")
        .arg("--show-sdk-path")
        .output()
        .unwrap();
    println!(
        "cargo:rustc-link-search=native={}/usr/lib/swift",
        String::from_utf8(sdk.stdout).unwrap().trim()
    );
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
}

fn compile_view(name: &str, source: &str) {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join(format!("{name}.o"));
    println!("cargo:rerun-if-changed={source}");
    assert!(
        Command::new("xcrun")
            .args([
                "clang",
                &format!("-DAXIO_VOICE_LOCAL={}", u8::from(conversations())),
                "-fobjc-arc",
                "-Wall",
                "-Werror",
                "-c",
                source,
                "-o"
            ])
            .arg(&out)
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-arg={}", out.display());
}
