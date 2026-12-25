use std::{env, fs, path::PathBuf, process::Command};

/// Compiler or archiver for `target`. Android uses the NDK clang/llvm-ar wrappers.
pub fn target_tool(target: &str, kind: &str) -> String {
    let key = format!("{}_{}", kind.to_uppercase(), target.replace('-', "_"));
    if let Some(value) = env::var_os(&key).filter(|value| !value.is_empty()) {
        return value.to_string_lossy().into_owned();
    }
    if target.contains("android") {
        if let Some(tool) = android_tool(target, kind) {
            return tool;
        }
    }
    let var = if kind == "cc" { "CC" } else { "AR" };
    env::var_os(var)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| if kind == "cc" { "cc" } else { "ar" }.into())
}

fn android_tool(target: &str, kind: &str) -> Option<String> {
    let ndk = ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "ANDROID_NDK"]
        .into_iter()
        .find_map(|name| env::var_os(name).filter(|value| !value.is_empty()))
        .map(PathBuf::from)
        .or_else(|| {
            let sdk = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
                .into_iter()
                .find_map(|name| env::var_os(name).filter(|value| !value.is_empty()))?;
            let ndk_root = PathBuf::from(sdk).join("ndk");
            let mut versions: Vec<_> = fs::read_dir(ndk_root).ok()?.filter_map(|entry| entry.ok()).map(|entry| entry.path()).collect();
            versions.sort();
            versions.pop()
        })?;
    let host = if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else if cfg!(windows) {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    };
    let bin = ndk.join("toolchains/llvm/prebuilt").join(host).join("bin");
    if kind == "ar" {
        return Some(bin.join(if cfg!(windows) { "llvm-ar.exe" } else { "llvm-ar" }).to_string_lossy().into_owned());
    }
    let api = env::var("CARGO_APK2_MIN_SDK_VERSION").unwrap_or_else(|_| "26".into());
    let prefix = match target {
        "aarch64-linux-android" => "aarch64-linux-android",
        "armv7-linux-androideabi" => "armv7a-linux-androideabi",
        "x86_64-linux-android" => "x86_64-linux-android",
        "i686-linux-android" => "i686-linux-android",
        _ => return None,
    };
    let suffix = if cfg!(windows) { ".cmd" } else { "" };
    Some(bin.join(format!("{prefix}{api}-clang{suffix}")).to_string_lossy().into_owned())
}

pub fn build() {
    let root=PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let source=root.join("native/r1");
    let output=PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let target=env::var("TARGET").unwrap();let windows=target.contains("msvc");
    let android=target.contains("android");
    let compiler=||find_msvc_tools::find(&target,"cl.exe").expect("R1 native renderer requires MSVC");
    let cc=|| {
        let mut command=Command::new(target_tool(&target, "cc"));
        if target.contains("apple") {
            let arch = if target.starts_with("aarch64") { "arm64" } else { "x86_64" };
            command.args(["-arch", arch]).env("MACOSX_DEPLOYMENT_TARGET",
                env::var_os("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(||"11.0".into()));
        }
        command
    };
    let mut names=vec!["r1_llsm2.c".to_owned()];
    if windows {names.push("r1_math.c".to_owned());}
    for name in ["container","frame","dsputils","llsmutils","layer0","layer1","coder","llsmrt"] {
        names.push(format!("vendor/libllsm2/{name}.c"));
    }
    names.extend(["vendor/external/ciglet/ciglet.c","vendor/external/ciglet/external/fftsg_h.c",
        "vendor/external/ciglet/external/fast_median.c"].map(String::from));
    println!("cargo::rerun-if-changed=native/r1");
    println!("cargo::rerun-if-changed=native/build.rs");
    let mut objects=Vec::new();
    for name in names {
        let file=source.join(&name);
        let object=output.join(format!("r1_{}.{}",file.file_stem().unwrap().to_string_lossy(),if windows{"obj"}else{"o"}));
        let mut command=if windows {
            let mut command=compiler();
            command.args(["/nologo","/c","/O2","/MT","/std:c11","/fp:strict",
                "/DFP_TYPE=float","/D_USE_MATH_DEFINES","/DNOMINMAX","/D_CRT_SECURE_NO_WARNINGS","/U__SSE2__"])
                .arg(format!("/I{}",source.join("vendor/external").display()))
                .arg(format!("/Fo{}",object.display()));command
        }else{
            let mut command=cc();
            command.args(["-c","-O2","-std=c11","-fPIC","-ffp-contract=off","-DFP_TYPE=float","-D_GNU_SOURCE","-U__SSE2__"])
                .arg(format!("-I{}",source.join("vendor/external").display())).arg("-o").arg(&object);command
        };
        assert!(command.arg(file).status().expect("compile R1 renderer").success(),"R1 native source compilation failed: {name}");
        objects.push(object);
    }
    let name=if windows{"r1_llsm2.dll"}else if target.contains("apple"){"libr1_llsm2.dylib"}else{"libr1_llsm2.so"};
    let library=output.join(name);
    let status=if windows {
        compiler().args(["/nologo","/LD","/MT"]).args(objects)
            .arg(format!("/Fe:{}",library.display())).args(["/link","/INCREMENTAL:NO","/OPT:REF","/OPT:ICF"]).status()
    }else{
        cc().arg("-shared").arg("-o").arg(&library).args(objects).arg("-lm").status()
    }.expect("link R1 renderer");
    assert!(status.success(),"R1 native link failed");
    let profile=output.ancestors().nth(3).expect("Cargo profile output directory");
    let destination=profile.join("std-resources/r1").join(name);
    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    fs::copy(&library,&destination).expect("install R1 renderer beside fixed-target application");
    if android {
        let abi = match target.as_str() {
            "aarch64-linux-android" => "arm64-v8a",
            "armv7-linux-androideabi" => "armeabi-v7a",
            "x86_64-linux-android" => "x86_64",
            "i686-linux-android" => "x86",
            _ => "arm64-v8a",
        };
        let libs = env::var_os("CARGO_APK2_RUNTIME_LIBS_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("android/libs"));
        // cargo-apk2 expects runtime_libs/<android_abi>/*.so.
        let destination = if libs.ends_with(abi) { libs } else { libs.join(abi) };
        fs::create_dir_all(&destination).unwrap();
        fs::copy(&library, destination.join(name)).expect("install R1 renderer into Android APK libs");
    }
}
