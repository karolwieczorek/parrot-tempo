use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    // ONNX Runtime's prebuilt CoreML code calls ___isPlatformVersionAtLeast
    // from clang's runtime library. std defines it too, but LTO drops that
    // copy (rust-lang/rust#164915, pykeio/ort#681), so link clang's runtime.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-fapple-link-rtlib");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        place_directml();
    }
    tauri_build::build()
}

/// Where the installer takes DirectML.dll from (see tauri.windows.conf.json).
const STAGED_DIRECTML: &str = "target/bundle-dlls/DirectML.dll";

/// ONNX Runtime's prebuilt Windows binaries import DirectML.dll, which DirectML
/// GPU acceleration needs anyway, so the exe can't start without it next to
/// it. ort-sys puts it there as a symbolic link into its download cache, and
/// Windows' loader doesn't accept that link when the exe is started on its own
/// (from Explorer, not through cargo, which adds the cache to PATH). So the
/// link is replaced with a real copy; ort-sys leaves a real file alone. The
/// copy is also staged for the installer.
fn place_directml() {
    let Some(out_dir) = std::env::var_os("OUT_DIR") else {
        return;
    };
    // OUT_DIR is <target>/<profile>/build/<package>-<hash>/out, or
    // build/<package>/<hash>/out in newer Cargo layouts.
    let Some(profile_dir) = Path::new(&out_dir)
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(Path::parent)
    else {
        return;
    };
    let next_to_exe = profile_dir.join("DirectML.dll");
    println!("cargo:rerun-if-changed={}", next_to_exe.display());

    let is_link = fs::symlink_metadata(&next_to_exe).is_ok_and(|m| m.file_type().is_symlink());
    if is_link {
        if let Err(e) = replace_link_with_copy(&next_to_exe) {
            println!(
                "cargo:warning=couldn't copy DirectML.dll next to the exe: {e}; the exe will only start through cargo"
            );
            return;
        }
    }
    if !next_to_exe.is_file() {
        println!("cargo:warning=DirectML.dll isn't next to the exe; ONNX Runtime may not have provided it");
        return;
    }

    let staged = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join(STAGED_DIRECTML);
    let up_to_date = fs::metadata(&staged)
        .ok()
        .zip(fs::metadata(&next_to_exe).ok())
        .is_some_and(|(staged, current)| staged.len() == current.len());
    if !up_to_date {
        let staged_ok = staged
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::copy(&next_to_exe, &staged).map(|_| ()));
        if let Err(e) = staged_ok {
            println!("cargo:warning=couldn't stage DirectML.dll for the installer: {e}");
        }
    }
}

/// Swaps the symbolic link at `link` for a copy of the file it points to.
fn replace_link_with_copy(link: &Path) -> std::io::Result<()> {
    let source = fs::canonicalize(link)?;
    let temporary = link.with_extension("dll.tmp");
    fs::copy(&source, &temporary)?;
    fs::remove_file(link)?;
    fs::rename(&temporary, link)
}
