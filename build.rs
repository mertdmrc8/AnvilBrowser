use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=installer/anvilbrowser.ico");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    println!("cargo:rerun-if-env-changed=CARGO_HOME");
    println!("cargo:rerun-if-env-changed=USERPROFILE");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if target_os != "windows" {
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

    embed_windows_resources(&out_dir, &target_arch, &target_env);
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn copy_bytes_if_changed(src: &Path, dst: &Path) -> (bool, u64) {
    let src_bytes = fs::read(src)
        .unwrap_or_else(|err| panic!("Failed to read {}: {err}", src.display()));
    let hash = fnv1a_64(&src_bytes);
    if let Ok(dst_bytes) = fs::read(dst) {
        if dst_bytes == src_bytes {
            return (false, hash);
        }
    }
    fs::write(dst, &src_bytes)
        .unwrap_or_else(|err| panic!("Failed to write {}: {err}", dst.display()));
    (true, hash)
}

fn write_if_changed(path: &Path, content: &str) -> bool {
    if let Ok(existing) = fs::read_to_string(path) {
        if existing == content {
            return false;
        }
    }
    fs::write(path, content)
        .unwrap_or_else(|err| panic!("Failed to write {}: {err}", path.display()));
    true
}

fn parse_pkg_version(version: &str) -> (u32, u32, u32) {
    let core = version
        .split(['-', '+'])
        .next()
        .unwrap_or(version);
    let mut parts = core.split('.');
    let major = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (major, minor, patch)
}

fn build_manifest_xml(major: u32, minor: u32, patch: u32) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity
      version="{major}.{minor}.{patch}.0"
      processorArchitecture="*"
      name="AnvilForge.AnvilBrowser"
      type="win32"/>
  <description>AnvilBrowser</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
          type="win32"
          name="Microsoft.Windows.Common-Controls"
          version="6.0.0.0"
          processorArchitecture="*"
          publicKeyToken="6595b64144ccf1df"
          language="*"/>
    </dependentAssembly>
  </dependency>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <!-- Windows 10 and Windows 11 -->
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#
    )
}

fn build_rc_content(has_ico: bool, version: &str, major: u32, minor: u32, patch: u32) -> String {
    let mut rc = String::new();
    // Reference resources by basename so non-ASCII user directory paths never break GNU windres.
    if has_ico {
        rc.push_str("1 ICON \"anvilbrowser.ico\"\n");
    }
    rc.push_str("1 24 \"anvilbrowser.manifest\"\n\n");
    rc.push_str(&format!(
        r#"1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x00040004L
FILETYPE 0x00000001L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "Anvil Forge (mertdmrc8)\0"
            VALUE "FileDescription", "AnvilBrowser\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "InternalName", "AnvilBrowser\0"
            VALUE "LegalCopyright", "Copyright (c) Anvil Forge (mertdmrc8)\0"
            VALUE "OriginalFilename", "AnvilBrowser.exe\0"
            VALUE "ProductName", "AnvilBrowser\0"
            VALUE "ProductVersion", "{version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 0x04B0
    END
END
"#
    ));
    rc
}

fn embed_windows_resources(out_dir: &Path, target_arch: &str, target_env: &str) {
    let Some(manifest_dir) = env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from) else {
        return;
    };
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());
    let (major, minor, patch) = parse_pkg_version(&version);

    let ico_src_path = manifest_dir.join("installer").join("anvilbrowser.ico");
    let ico_out_path = out_dir.join("anvilbrowser.ico");
    let (has_ico, ico_changed, ico_bytes_hash) = if ico_src_path.is_file() {
        let (changed, hash) = copy_bytes_if_changed(&ico_src_path, &ico_out_path);
        (true, changed, hash)
    } else {
        (false, false, 0)
    };

    let manifest_name = "anvilbrowser.manifest";
    let rc_name = "anvilbrowser.rc";
    let manifest_path = out_dir.join(manifest_name);
    let rc_path = out_dir.join(rc_name);
    let stamp_path = out_dir.join("anvilbrowser_res.stamp");
    let res_obj_name = if target_env == "msvc" {
        "anvilbrowser_res.res"
    } else {
        "anvilbrowser_res.o"
    };
    let res_obj_path = out_dir.join(res_obj_name);

    let manifest_xml = build_manifest_xml(major, minor, patch);
    let rc_content = build_rc_content(has_ico, &version, major, minor, patch);

    let manifest_changed = write_if_changed(&manifest_path, &manifest_xml);
    let rc_changed = write_if_changed(&rc_path, &rc_content);

    let stamp_content = format!(
        "arch={target_arch}\nenv={target_env}\nhas_ico={has_ico}\nico_hash={ico_bytes_hash:016x}\nmanifest_hash={:016x}\nrc_hash={:016x}\n",
        fnv1a_64(manifest_xml.as_bytes()),
        fnv1a_64(rc_content.as_bytes()),
    );
    let stamp_changed = match fs::read_to_string(&stamp_path) {
        Ok(existing) => existing != stamp_content,
        Err(_) => true,
    };

    let needs_compile =
        manifest_changed || rc_changed || ico_changed || stamp_changed || !res_obj_path.is_file();
    if needs_compile {
        if target_env == "msvc" {
            let output = Command::new("rc.exe")
                .current_dir(out_dir)
                .arg("/nologo")
                .arg("/I")
                .arg(".")
                .arg("/fo")
                .arg(res_obj_name)
                .arg(rc_name)
                .output()
                .unwrap_or_else(|err| {
                    panic!(
                        "Failed to run rc.exe to embed Windows resources ({}): {err}",
                        rc_path.display()
                    )
                });
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let stdout = String::from_utf8_lossy(&output.stdout);
                panic!(
                    "rc.exe failed (exit {:?}) compiling {}: {stdout}{stderr}",
                    output.status.code(),
                    rc_path.display()
                );
            }
        } else {
            let mut cmd = Command::new("windres");
            cmd.current_dir(out_dir)
                .arg("--include-dir")
                .arg(".")
                .arg("-i")
                .arg(rc_name)
                .arg("-o")
                .arg(res_obj_name)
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
                    "Failed to run windres to embed Windows resources ({}): {err}",
                    rc_path.display()
                )
            });
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                panic!(
                    "windres failed (exit {:?}) compiling {}: {stderr}",
                    output.status.code(),
                    rc_path.display()
                );
            }
        }
        write_if_changed(&stamp_path, &stamp_content);
    }

    println!("cargo:rustc-link-arg-bins={}", res_obj_path.display());

    // WinLibs GCC links a non-empty `default-manifest.o` (with `longPathAware`), causing GNU ld
    // to warn ".rsrc merge failure: multiple non-default manifests" and emit duplicate manifests.
    // Generate a minimal specs override that omits only `default-manifest.o` from `*endfile:`.
    if target_env == "gnu" {
        if let Some(specs_path) = write_no_default_manifest_specs(out_dir) {
            println!("cargo:rustc-link-arg-bins=-specs={}", specs_path.display());
        }
    }
}

fn write_no_default_manifest_specs(out_dir: &Path) -> Option<PathBuf> {
    let output = Command::new("gcc").arg("-dumpspecs").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let specs = String::from_utf8_lossy(&output.stdout);
    let saw_default_manifest = specs.contains("default-manifest.o");
    let mut lines = specs.lines();
    let mut endfile_line: Option<String> = None;
    while let Some(line) = lines.next() {
        if line.trim() == "*endfile:" {
            if let Some(body) = lines.next() {
                endfile_line = Some(body.to_string());
            }
            break;
        }
    }
    let Some(body) = endfile_line else {
        if saw_default_manifest {
            println!(
                "cargo:warning=default-manifest.o was seen in gcc specs but *endfile: section was not found; duplicate manifest warnings may occur"
            );
        }
        return None;
    };
    let mut removed = 0usize;
    let kept: Vec<&str> = body
        .split_whitespace()
        .filter(|tok| {
            if tok.contains("default-manifest.o") {
                removed += 1;
                false
            } else {
                true
            }
        })
        .collect();
    let patched = kept.join(" ");
    if removed == 0 || patched.contains("default-manifest.o") {
        if saw_default_manifest {
            println!(
                "cargo:warning=default-manifest.o was seen in gcc specs but was not removed from *endfile:; duplicate manifest warnings may occur"
            );
        }
        return None;
    }
    let specs_content = format!("*endfile:\n{patched}\n\n");
    let specs_path = out_dir.join("anvilbrowser_no_default_manifest.specs");
    write_if_changed(&specs_path, &specs_content);
    Some(specs_path)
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
