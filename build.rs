use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if target_env != "gnu" {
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

    let profile_dir = find_profile_dir(&out_dir)
        .unwrap_or_else(|| panic!("Could not locate target/<profile> directory from OUT_DIR={}", out_dir.display()));

    let dll_source = find_webview2_loader(&out_dir, &profile_dir, arch_dir)
        .unwrap_or_else(|| panic!("Could not locate {arch_dir}/WebView2Loader.dll from webview2-com-sys"));

    let dll_dest = profile_dir.join("WebView2Loader.dll");
    let needs_copy = match (fs::metadata(&dll_source), fs::metadata(&dll_dest)) {
        (Ok(src_meta), Ok(dst_meta)) => {
            src_meta.len() != dst_meta.len()
                || fs::read(&dll_source).ok() != fs::read(&dll_dest).ok()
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
}

fn find_profile_dir(out_dir: &Path) -> Option<PathBuf> {
    // Typical OUT_DIR: <target>/<profile>/build/<pkg>-<hash>/out
    for ancestor in out_dir.ancestors() {
        if ancestor.file_name().and_then(|n| n.to_str()) == Some("build") {
            return ancestor.parent().map(Path::to_path_buf);
        }
    }
    None
}

fn find_webview2_loader(out_dir: &Path, profile_dir: &Path, arch_dir: &str) -> Option<PathBuf> {
    // 1. Check build output directory next to our own build script (handles resolved version cleanly).
    let build_dir = profile_dir.join("build");
    if let Some(found) = scan_dir_for_webview2_loader(&build_dir, "webview2-com-sys-", arch_dir) {
        return Some(found);
    }

    // 2. Check any OUT_DIR ancestor's deps/build directories.
    for ancestor in out_dir.ancestors() {
        if let Some(found) = scan_dir_for_webview2_loader(ancestor, "webview2-com-sys-", arch_dir) {
            return Some(found);
        }
    }

    // 3. Check Cargo registry src via CARGO_HOME or USERPROFILE/.cargo.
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

    let locked_version = read_locked_webview2_sys_version();

    for cargo_home in cargo_homes {
        let reg_src = cargo_home.join("registry").join("src");
        let Ok(indices) = fs::read_dir(&reg_src) else {
            continue;
        };
        for index_entry in indices.flatten() {
            let index_path = index_entry.path();
            if !index_path.is_dir() {
                continue;
            }
            if let Some(ref version) = locked_version {
                let exact = index_path
                    .join(format!("webview2-com-sys-{version}"))
                    .join(arch_dir)
                    .join("WebView2Loader.dll");
                if exact.is_file() {
                    return Some(exact);
                }
            }
            if let Some(found) = scan_dir_for_webview2_loader(&index_path, "webview2-com-sys-", arch_dir) {
                return Some(found);
            }
        }
    }

    None
}

fn scan_dir_for_webview2_loader(dir: &Path, prefix: &str, arch_dir: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut candidates = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.starts_with(prefix) {
            continue;
        }
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let direct = path.join(arch_dir).join("WebView2Loader.dll");
        if direct.is_file() {
            candidates.push(direct);
        }
        let in_out = path.join("out").join(arch_dir).join("WebView2Loader.dll");
        if in_out.is_file() {
            candidates.push(in_out);
        }
    }
    candidates.sort();
    candidates.pop()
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
