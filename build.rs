use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe(target_arch: &str) -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }

    let arch_dir = match target_arch {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        _ => "x64",
    };

    for root in [
        r"C:\Program Files (x86)\Windows Kits\10\bin",
        r"C:\Program Files\Windows Kits\10\bin",
    ] {
        let bin_root = Path::new(root);
        let Ok(entries) = fs::read_dir(bin_root) else {
            continue;
        };
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        versions.reverse();

        for ver in versions {
            let candidate = ver.join(arch_dir).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let direct = bin_root.join(arch_dir).join("rc.exe");
        if direct.is_file() {
            return Some(direct);
        }
    }

    if Command::new("llvm-rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("llvm-rc.exe"));
    }

    None
}

fn main() {
    println!("cargo:rerun-if-changed=assets/quant-visualizer.rc");
    println!("cargo:rerun-if-changed=assets/quant-visualizer.ico");
    println!("cargo:rerun-if-changed=assets/icon_64.rgba");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".to_string());
    let Some(rc_bin) = find_rc_exe(&target_arch) else {
        println!(
            "cargo:warning=Windows resource compiler (rc.exe) not found; skipping embedded icon resource"
        );
        return;
    };

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let res_path = out_dir.join("quant-visualizer.res");

    let status = Command::new(&rc_bin)
        .args([
            "/nologo",
            "/fo",
            res_path.to_str().expect("valid utf-8 res path"),
            "assets/quant-visualizer.rc",
        ])
        .status()
        .unwrap_or_else(|e| {
            panic!(
                "failed to invoke Windows resource compiler {:?}: {e}",
                rc_bin
            )
        });

    assert!(
        status.success(),
        "Windows resource compiler {:?} exited with {status}",
        rc_bin
    );
    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}
