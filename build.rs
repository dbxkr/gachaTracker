use std::{env, path::PathBuf, process::Command};
/// 아이콘, 매니페스트, 버전 정보를 exe 에 넣는다.
fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let ver = env::var("CARGO_PKG_VERSION").unwrap();
    let nums = format!("{},0", ver.split('-').next().unwrap().replace('.', ","));
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc = format!(
        r#"1 ICON "assets/icon.ico"
1 24 "assets/app.manifest"
1 VERSIONINFO
FILEVERSION {nums}
PRODUCTVERSION {nums}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "041204B0"
  BEGIN
   VALUE "FileDescription", "GachaTracker"
   VALUE "FileVersion", "{ver}"
   VALUE "OriginalFilename", "GachaTracker.exe"
   VALUE "ProductName", "GachaTracker"
   VALUE "ProductVersion", "{ver}"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0412, 1200
 END
END
"#
    );
    let (src, obj) = (out.join("app.rc"), out.join("app_res.o"));
    std::fs::write(&src, rc).unwrap();
    let ok = Command::new("x86_64-w64-mingw32-windres").args(["-c", "65001", "-O", "coff", "-i"]).arg(&src).arg("-o").arg(&obj).status();
    assert!(ok.expect("windres 가 필요해요").success());
    println!("cargo:rustc-link-arg-bins={}", obj.display());
}
