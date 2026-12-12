use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn apple_tool(name: &str) -> PathBuf {
    let system = Path::new("/usr/bin").join(name);
    if system.is_file() {
        system
    } else {
        PathBuf::from(name)
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    let sources = [
        ("src/youtube/login_macos.m", "youtube_login_macos.o"),
        ("src/desktop/macos.m", "desktop_macos.o"),
    ];
    for (source, _) in sources {
        println!("cargo:rerun-if-changed={source}");
    }
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    println!("cargo:rerun-if-env-changed=SDKROOT");

    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        other => panic!("Unsupported macOS target arch: {other:?}"),
    };
    let deployment_target =
        env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "14.0".to_owned());

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set by Cargo"));
    let archive = out_dir.join("libyoutube_login_macos.a");
    let _ = fs::remove_file(&archive);

    let mut objects = Vec::with_capacity(sources.len());
    for (source, obj_name) in sources {
        let object = out_dir.join(obj_name);
        let status = Command::new(apple_tool("clang"))
            .args([
                "-fobjc-arc",
                "-O2",
                "-Wall",
                "-Wextra",
                "-Wno-unused-parameter",
                "-Werror=implicit-function-declaration",
                "-arch",
                arch,
            ])
            .arg(format!("-mmacosx-version-min={deployment_target}"))
            .args(["-c", source, "-o"])
            .arg(&object)
            .status()
            .expect("failed to launch clang for macOS helper");
        assert!(
            status.success(),
            "clang failed while compiling {source} (status: {status})"
        );
        objects.push(object);
    }

    let status = Command::new(apple_tool("ar"))
        .args(["rcs"])
        .arg(&archive)
        .args(&objects)
        .status()
        .expect("failed to launch ar for macOS helper");
    assert!(
        status.success(),
        "ar failed while archiving {} (status: {status})",
        archive.display()
    );

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=youtube_login_macos");
    println!("cargo:rustc-link-lib=framework=Cocoa");
    println!("cargo:rustc-link-lib=framework=MediaPlayer");
    println!("cargo:rustc-link-lib=framework=WebKit");
}
