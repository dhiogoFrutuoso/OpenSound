use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../src-apo/CMakeLists.txt");
    println!("cargo:rerun-if-changed=../src-apo/opensound_apo.cpp");
    println!("cargo:rerun-if-changed=../src-apo/opensound_apo.hpp");
    println!("cargo:rerun-if-changed=../src-apo/apo_interfaces.hpp");
    println!("cargo:rerun-if-changed=../src-apo/shared_mem.hpp");
    println!("cargo:rerun-if-changed=../src-apo/OpenSoundAPO.def");

    #[cfg(target_os = "windows")]
    build_apo_dll_if_needed();

    tauri_build::build()
}

#[cfg(target_os = "windows")]
fn build_apo_dll_if_needed() {
    let manifest_dir = match env::var("CARGO_MANIFEST_DIR") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => return,
    };
    let apo_src_dir = manifest_dir.join("..").join("src-apo");
    if !apo_src_dir.join("CMakeLists.txt").exists() {
        return;
    }

    let resources_dir = manifest_dir.join("resources");
    let _ = std::fs::create_dir_all(&resources_dir);
    let target_dll = resources_dir.join("OpenSoundAPO.dll");

    // Skip rebuild if OpenSoundAPO.dll already exists and is newer than all src-apo sources
    if target_dll.exists() && is_dll_up_to_date(&target_dll, &apo_src_dir) {
        return;
    }

    let build_dir = apo_src_dir.join("build");
    let mut path_env = env::var("PATH").unwrap_or_default();

    // Prefer WinLibs 64-bit toolchain when building on Windows GNU target
    if let Ok(local_app) = env::var("LOCALAPPDATA") {
        let winlibs_bin = PathBuf::from(local_app)
            .join("Microsoft")
            .join("WinGet")
            .join("Packages")
            .join("BrechtSanders.WinLibs.POSIX.MSVCRT_Microsoft.Winget.Source_8wekyb3d8bbwe")
            .join("mingw64")
            .join("bin");
        if winlibs_bin.join("g++.exe").exists() {
            path_env = format!("{};{path_env}", winlibs_bin.display());
        }
    }

    let is_msvc = env::var("CARGO_CFG_TARGET_ENV")
        .map(|e| e == "msvc")
        .unwrap_or(false);

    let mut cfg_cmd = Command::new("cmake");
    cfg_cmd
        .env("PATH", &path_env)
        .arg("-S")
        .arg(&apo_src_dir)
        .arg("-B")
        .arg(&build_dir);

    if !is_msvc {
        cfg_cmd
            .arg("-G")
            .arg("MinGW Makefiles")
            .arg("-DCMAKE_BUILD_TYPE=Release");
    }

    let configured = cfg_cmd.status().map(|s| s.success()).unwrap_or(false);
    if !configured {
        println!("cargo:warning=CMake configure for OpenSoundAPO.dll skipped or failed.");
        return;
    }

    let built = Command::new("cmake")
        .env("PATH", &path_env)
        .arg("--build")
        .arg(&build_dir)
        .arg("--config")
        .arg("Release")
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if !built {
        println!("cargo:warning=Failed to build OpenSoundAPO.dll via CMake.");
    }
}

#[cfg(target_os = "windows")]
fn is_dll_up_to_date(dll: &Path, src_dir: &Path) -> bool {
    let Ok(dll_meta) = std::fs::metadata(dll) else {
        return false;
    };
    let Ok(dll_mtime) = dll_meta.modified() else {
        return false;
    };
    let sources = [
        "CMakeLists.txt",
        "opensound_apo.cpp",
        "opensound_apo.hpp",
        "apo_interfaces.hpp",
        "shared_mem.hpp",
        "OpenSoundAPO.def",
    ];
    for file in sources {
        let Ok(meta) = std::fs::metadata(src_dir.join(file)) else {
            continue;
        };
        if let Ok(mtime) = meta.modified() {
            if mtime > dll_mtime {
                return false;
            }
        }
    }
    true
}
