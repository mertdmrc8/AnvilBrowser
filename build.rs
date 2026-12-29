use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=installer/anvilbrowser.ico");
    println!("cargo:rerun-if-env-changed=CARGO_HOME");
    println!("cargo:rerun-if-env-changed=USERPROFILE");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if target_os != "windows" || target_env == "msvc" {
        return;
    }

    let arch_dir = match target_arch.as_str() {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        other => {
            println!("cargo:warning=Unsupported arch '{other}' for WebView2Loader.dll copy");
            return;
        }
    };

    let out_dir = match env::var_os("OUT_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => return,
    };

    let profile_dir = find_profile_dir(&out_dir).unwrap_or_else(|| {
        panic!(
            "Could not locate target/<profile> directory from OUT_DIR={}",
            out_dir.display()
        )
    });

    let dll_dest = profile_dir.join("WebView2Loader.dll");
    println!("cargo:rerun-if-changed={}", dll_dest.display());

    let dll_source = find_webview2_loader(&out_dir, &profile_dir, arch_dir).unwrap_or_else(|| {
        panic!("Could not locate {arch_dir}/WebView2Loader.dll from webview2-com-sys")
    });

    let needs_copy = match (fs::metadata(&dll_source), fs::metadata(&dll_dest)) {
        (Ok(src_meta), Ok(dst_meta)) if src_meta.len() == dst_meta.len() => {
            match (fs::read(&dll_source), fs::read(&dll_dest)) {
                (Ok(src_bytes), Ok(dst_bytes)) => src_bytes != dst_bytes,
                _ => true,
            }
        }
        _ => true,
    };

    if needs_copy {
        fs::copy(&dll_source, &dll_dest).unwrap_or_else(|err| {
            panic!(
                "Failed to copy {} to {}: {err}",
                dll_source.display(),
                dll_dest.display()
            )
        });
    }

    embed_windows_icon(&out_dir, &target_arch);
}

fn embed_windows_icon(out_dir: &Path, target_arch: &str) {
    let Some(manifest_dir) = env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from) else {
        return;
    };
    let ico_path = manifest_dir.join("installer").join("anvilbrowser.ico");
    if !ico_path.is_file() {
        return;
    }

    let ico_escaped = ico_path
        .to_string_lossy()
        .replace('\\', "/");
    let rc_path = out_dir.join("anvilbrowser.rc");
    let res_obj_path = out_dir.join("anvilbrowser_res.o");
    let rc_content = format!("1 ICON \"{ico_escaped}\"\n");
    fs::write(&rc_path, rc_content).unwrap_or_else(|err| {
        panic!("Failed to write {}: {err}", rc_path.display())
    });

    let mut cmd = Command::new("windres");
    cmd.arg("-i")
        .arg(&rc_path)
        .arg("-o")
        .arg(&res_obj_path)
        .arg("-O")
        .arg("coff");
    match target_arch {
        "x86_64" => {
            cmd.arg("-F").arg("pe-x86-64");
        }
        "x86" => {
            cmd.arg("-F").arg("pe-i386");
        }
        _ => {}
    }

    let output = cmd.output().unwrap_or_else(|err| {
        panic!(
            "Failed to run windres to embed {}: {err}",
            ico_path.display()
        )
    });
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        panic!(
            "windres failed (exit {:?}) embedding {}: {stderr}",
            output.status.code(),
            ico_path.display()
        );
    }

    println!("cargo:rustc-link-arg-bins={}", res_obj_path.display());
}

fn find_profile_dir(out_dir: &Path) -> Option<PathBuf> {
    // Typical OUT_DIR:
    // - Cargo 1.100+: <target>/<profile>/build/<pkg>/<hash>/out
    // - Legacy Cargo: <target>/<profile>/build/<pkg>-<hash>/out
    for ancestor in out_dir.ancestors() {
        if ancestor.file_name().and_then(|n| n.to_str()) == Some("build") {
            return ancestor.parent().map(Path::to_path_buf);
        }
    }
    None
}

fn find_webview2_loader(out_dir: &Path, profile_dir: &Path, arch_dir: &str) -> Option<PathBuf> {
    // 1. Check target/<profile>/build (supports both Cargo 1.100 and legacy layouts).
    let build_dir = profile_dir.join("build");
    if let Some(found) = scan_build_dir_for_webview2_loader(&build_dir, arch_dir) {
        return Some(found);
    }

    // 2. Check any OUT_DIR ancestor as a build directory.
    for ancestor in out_dir.ancestors() {
        if let Some(found) = scan_build_dir_for_webview2_loader(ancestor, arch_dir) {
            return Some(found);
        }
    }

    // 3. Check Cargo registry src via CARGO_HOME and USERPROFILE/.cargo.
    let index_dirs = collect_registry_index_dirs();
    let locked_version = read_locked_webview2_sys_version();

    // Pass 1: prefer exact locked version across ALL cargo homes & registry index dirs.
    if let Some(ref version) = locked_version {
        let pkg_dir_name = format!("webview2-com-sys-{version}");
        for index_path in &index_dirs {
            let exact = index_path
                .join(&pkg_dir_name)
                .join(arch_dir)
                .join("WebView2Loader.dll");
            if exact.is_file() {
                return Some(exact);
            }
        }
    }

    // Pass 2: wildcard fallback across all index dirs sorted by parsed numeric semver.
    let mut candidates: Vec<(SemVerKey, PathBuf)> = Vec::new();
    for index_path in &index_dirs {
        let Ok(entries) = fs::read_dir(index_path) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            let Some(version_str) = name_str.strip_prefix("webview2-com-sys-") else {
                continue;
            };
            let Some(semver_key) = parse_semver_key(version_str) else {
                continue;
            };
            let dll = entry.path().join(arch_dir).join("WebView2Loader.dll");
            if dll.is_file() {
                candidates.push((semver_key, dll));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    candidates.pop().map(|(_, path)| path)
}

fn scan_build_dir_for_webview2_loader(dir: &Path, arch_dir: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut candidates: Vec<(SystemTime, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }

        if name_str == "webview2-com-sys" {
            // Cargo 1.100+ layout: build/webview2-com-sys/<hash>/out/<arch>/WebView2Loader.dll
            if let Ok(hash_entries) = fs::read_dir(&path) {
                for hash_entry in hash_entries.flatten() {
                    let hash_path = hash_entry.path();
                    if !hash_path.is_dir() {
                        continue;
                    }
                    push_if_loader_exists(
                        &mut candidates,
                        hash_path.join("out").join(arch_dir).join("WebView2Loader.dll"),
                    );
                    push_if_loader_exists(
                        &mut candidates,
                        hash_path.join(arch_dir).join("WebView2Loader.dll"),
                    );
                }
            }
        } else if name_str.starts_with("webview2-com-sys-") {
            // Legacy layout: build/webview2-com-sys-<hash>/{out/}<arch>/WebView2Loader.dll
            push_if_loader_exists(
                &mut candidates,
                path.join("out").join(arch_dir).join("WebView2Loader.dll"),
            );
            push_if_loader_exists(
                &mut candidates,
                path.join(arch_dir).join("WebView2Loader.dll"),
            );
        }
    }

    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    candidates.pop().map(|(_, path)| path)
}

fn push_if_loader_exists(candidates: &mut Vec<(SystemTime, PathBuf)>, path: PathBuf) {
    if !path.is_file() {
        return;
    }
    let mtime = fs::metadata(&path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
    candidates.push((mtime, path));
}

fn collect_registry_index_dirs() -> Vec<PathBuf> {
    let mut cargo_homes = Vec::new();
    if let Some(ch) = env::var_os("CARGO_HOME") {
        cargo_homes.push(PathBuf::from(ch));
    }
    if let Some(up) = env::var_os("USERPROFILE") {
        let fallback = PathBuf::from(up).join(".cargo");
        if !cargo_homes.contains(&fallback) {
            cargo_homes.push(fallback);
        }
    }

    let mut index_dirs = Vec::new();
    for cargo_home in cargo_homes {
        let reg_src = cargo_home.join("registry").join("src");
        let Ok(indices) = fs::read_dir(&reg_src) else {
            continue;
        };
        for index_entry in indices.flatten() {
            let index_path = index_entry.path();
            if index_path.is_dir() {
                index_dirs.push(index_path);
            }
        }
    }
    index_dirs
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct SemVerKey {
    major: u64,
    minor: u64,
    patch: u64,
    is_stable: bool,
    pre: String,
}

fn parse_semver_key(version: &str) -> Option<SemVerKey> {
    let without_build = version.split('+').next().unwrap_or(version);
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = parts.next()?.parse().ok()?;
    let patch: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(SemVerKey {
        major,
        minor,
        patch,
        is_stable: pre.is_none(),
        pre: pre.unwrap_or("").to_string(),
    })
}

fn read_locked_webview2_sys_version() -> Option<String> {
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR")?);
    let lock_path = manifest_dir.join("Cargo.lock");
    let content = fs::read_to_string(lock_path).ok()?;
    let mut in_pkg = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == "[[package]]" {
            in_pkg = false;
        } else if trimmed == "name = \"webview2-com-sys\"" {
            in_pkg = true;
        } else if in_pkg && trimmed.starts_with("version = ") {
            let ver = trimmed
                .trim_start_matches("version = ")
                .trim_matches('"')
                .to_string();
            return Some(ver);
        }
    }
    None
}
