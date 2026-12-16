use std::path::Path;

use anyhow::{bail, Context, Result};

/// Downloads a prebuilt Pdfium dynamic library (from `bblanchon/pdfium-binaries`)
/// next to the executable so that `pdfium-render` can bind to it at runtime.
///
/// Environment variables:
/// * `PDFIUM_SKIP_DOWNLOAD=1` — skip the download entirely (bring your own library).
/// * `PDFIUM_VERSION`         — release tag to download (default: `latest`).
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PDFIUM_SKIP_DOWNLOAD");
    println!("cargo:rerun-if-env-changed=PDFIUM_VERSION");

    if let Err(err) = run() {
        // Don't fail the build: a system library may still be available at runtime.
        println!("cargo:warning=Pdfium prebuilt binary download skipped: {err:#}");
    }
}

fn run() -> Result<()> {
    if std::env::var_os("PDFIUM_SKIP_DOWNLOAD").is_some() {
        return Ok(());
    }

    let target = std::env::var("TARGET").context("TARGET not set")?;
    let Some((asset, lib_name)) = platform_asset(&target) else {
        return Ok(()); // Unsupported target: let the user provide the library manually.
    };

    // target/<profile>/ — OUT_DIR is something like
    // target/<profile>/build/<pkg>/<hash>/out (or .../build/<pkg>-<hash>/out,
    // depending on the cargo version), so walk up to the parent of `build`.
    let out_dir = std::env::var("OUT_DIR").context("OUT_DIR not set")?;
    let profile_dir = Path::new(&out_dir)
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(|build_dir| build_dir.parent())
        .context("unexpected OUT_DIR layout")?
        .to_path_buf();
    let dest = profile_dir.join(lib_name);
    println!("cargo:rerun-if-changed={}", dest.display());
    if dest.exists() {
        return Ok(());
    }

    let version =
        std::env::var("PDFIUM_VERSION").unwrap_or_else(|_| "latest".to_owned());
    let url = if version == "latest" {
        format!("https://github.com/bblanchon/pdfium-binaries/releases/latest/download/{asset}")
    } else {
        format!("https://github.com/bblanchon/pdfium-binaries/releases/download/{version}/{asset}")
    };

    eprintln!("Downloading {url} ...");
    let mut response = ureq::get(&url).call().context("HTTP request failed")?;
    let bytes = response
        .body_mut()
        .read_to_vec()
        .context("reading response body failed")?;

    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(&bytes[..]));
    for entry in archive.entries().context("reading tgz archive failed")? {
        let mut entry = entry?;
        let path = entry.path()?.to_path_buf();
        if path.file_name().and_then(|name| name.to_str()) == Some(lib_name) {
            std::fs::create_dir_all(&profile_dir)?;
            let mut file = std::fs::File::create(&dest)
                .with_context(|| format!("creating {}", dest.display()))?;
            std::io::copy(&mut entry, &mut file)?;
            eprintln!("Extracted Pdfium library to {}", dest.display());
            return Ok(());
        }
    }

    bail!("{lib_name} not found inside {asset}");
}

fn platform_asset(target: &str) -> Option<(&'static str, &'static str)> {
    let musl = target.contains("musl");
    match target {
        "x86_64-unknown-linux-gnu" if !musl => Some(("pdfium-linux-x64.tgz", "libpdfium.so")),
        "x86_64-unknown-linux-musl" => Some(("pdfium-linux-musl-x64.tgz", "libpdfium.so")),
        "aarch64-unknown-linux-gnu" => Some(("pdfium-linux-arm64.tgz", "libpdfium.so")),
        "aarch64-unknown-linux-musl" => Some(("pdfium-linux-musl-arm64.tgz", "libpdfium.so")),
        "x86_64-apple-darwin" => Some(("pdfium-mac-x64.tgz", "libpdfium.dylib")),
        "aarch64-apple-darwin" => Some(("pdfium-mac-arm64.tgz", "libpdfium.dylib")),
        "x86_64-pc-windows-msvc" => Some(("pdfium-win-x64.tgz", "pdfium.dll")),
        "aarch64-pc-windows-msvc" => Some(("pdfium-win-arm64.tgz", "pdfium.dll")),
        _ => None,
    }
}
