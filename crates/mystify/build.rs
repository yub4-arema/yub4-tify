fn git(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !text.is_empty()).then_some(text)
}

/// `branch (commit)` for Settings and bug reports. A build without git just says less.
fn build_id() {
    println!("cargo:rerun-if-env-changed=MYSTIFY_COMMIT");
    println!("cargo:rerun-if-env-changed=GITHUB_REF_TYPE");
    // An unpacked source archive can lie inside someone else's repository.
    let ours = git(&["rev-parse", "--show-prefix"]).as_deref() == Some("crates/mystify/");
    let git = |args: &[&str]| ours.then(|| git(args)).flatten();
    // HEAD moves with a checkout, its log with every commit. In a worktree git knows where they are.
    for file in ["HEAD", "logs/HEAD"] {
        if let Some(path) = git(&["rev-parse", "--git-path", file]).filter(|p| std::path::Path::new(p).exists()) {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    // Nix builds without a repository and passes the commit.
    let commit = std::env::var("MYSTIFY_COMMIT").ok().filter(|c| !c.is_empty()).or_else(|| git(&["rev-parse", "HEAD"]));
    let commit = commit.map(|c| format!("({})", c.chars().take(7).collect::<String>()));
    // CI checks a release tag out without a branch. The tag would only repeat the version.
    let release = ours && std::env::var("GITHUB_REF_TYPE").as_deref() == Ok("tag");
    let branch = git(&["symbolic-ref", "--short", "-q", "HEAD"]).or_else(|| release.then(|| "release".into()));
    let id: Vec<String> = branch.into_iter().chain(commit).collect();
    println!("cargo:rustc-env=MYSTIFY_BUILD={}", id.join(" "));
}

fn compress_gz(src: &std::path::Path, dst: &std::path::Path) {
    use std::io::Write;
    let data = std::fs::read(src).unwrap_or_else(|e| panic!("read {}: {e}", src.display()));
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    enc.write_all(&data).unwrap_or_else(|e| panic!("compress {}: {e}", src.display()));
    let out = enc.finish().unwrap_or_else(|e| panic!("finish {}: {e}", src.display()));
    std::fs::write(dst, out).unwrap_or_else(|e| panic!("write {}: {e}", dst.display()));
}

fn compress_embedded_assets(manifest: &std::path::Path) {
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let i18n_out = out_dir.join("i18n");
    std::fs::create_dir_all(&i18n_out).expect("create OUT_DIR/i18n");
    for code in ["ar", "de", "es", "fr", "hi", "id", "it", "ja", "pl", "pt", "ru", "tr", "zh"] {
        let src = manifest.join(format!("src/i18n/{code}.json"));
        println!("cargo:rerun-if-changed={}", src.display());
        compress_gz(&src, &i18n_out.join(format!("{code}.json.gz")));
    }
    let fonts_out = out_dir.join("fonts");
    std::fs::create_dir_all(&fonts_out).expect("create OUT_DIR/fonts");
    for name in [
        "SpotifyMixUI-Regular.ttf",
        "SpotifyMixUI-Bold.ttf",
        "SpotifyMixUITitle-Bold.ttf",
        "SpotifyMixUITitle-Extrabold.ttf",
        "SpotifyMixUI-Cyrl-Regular.ttf",
        "SpotifyMixUI-Cyrl-Bold.ttf",
        "SpotifyMixUITitle-Cyrl-Bold.ttf",
        "SpotifyMixUITitle-Cyrl-Extrabold.ttf",
        "IBMPlexSansArabic-Regular.ttf",
        "IBMPlexSansArabic-Bold.ttf",
        "LINESeedJP-Regular.ttf",
        "LINESeedJP-Bold.ttf",
    ] {
        let src = manifest.join(format!("../../assets/fonts/{name}"));
        println!("cargo:rerun-if-changed={}", src.display());
        compress_gz(&src, &fonts_out.join(format!("{name}.gz")));
    }
}

fn main() {
    build_id();
    let manifest_dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    compress_embedded_assets(&manifest_dir);
    println!("cargo:rerun-if-changed=src/connect/wire.proto");
    protobuf_codegen::Codegen::new()
        .pure()
        .include("src/connect")
        .input("src/connect/wire.proto")
        .cargo_out_dir("connect")
        .run_from_script();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir");
    let icon = std::path::Path::new(&manifest)
        .join("../../assets/yub4-tify.ico")
        .canonicalize()
        .expect("assets/yub4-tify.ico");
    println!("cargo:rerun-if-changed={}", icon.display());

    let mut res = winresource::WindowsResource::new();
    res.set_language(0x0409);
    res.set_icon(icon.to_str().expect("icon path"));
    res.set("ProductName", "yub4-tify");
    res.set("FileDescription", "yub4-tify");
    res.set("OriginalFilename", "yub4-tify.exe");
    res.set("InternalName", "yub4-tify");
    res.set("CompanyName", "yub4-arema");
    res.set("LegalCopyright", "Copyright (c) 2026 yub4-arema and Mystify contributors");
    res.set("Comments", "yub4-tify - independent Spotify client");
    res.set_manifest(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>"#,
    );
    res.compile().expect("compile Windows resources");
}
