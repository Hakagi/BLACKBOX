// Build an original high-contrast tray glyph at native icon sizes, with no image dependencies.
use std::{env, fs, path::PathBuf, process::Command};
fn icon() -> Vec<u8> {
    let sizes = [16u32, 24, 32, 48, 64];
    let mut output = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = Vec::new();
    for n in sizes {
        let mut pixels = Vec::new();
        let mask = n * n.div_ceil(32) * 4;
        for val in [40, n, n * 2, 0x00200001, 0, n * n * 4 + mask, 0, 0, 0, 0] {
            pixels.extend(val.to_le_bytes())
        }
        for y in (0..n).rev() {
            for x in 0..n {
                let u = (x as f64 + 0.5) / n as f64 - 0.5;
                let v = (y as f64 + 0.5) / n as f64 - 0.5;
                let inside = u.abs() < 0.49 && v.abs() + u.abs() * 0.52 < 0.50;
                let shell = u.abs() > 0.36 || v.abs() + u.abs() * 0.52 > 0.395;
                let ribs =
                    (v + u.abs() * 0.52 - 0.022).abs() < 0.039 || (v > 0. && u.abs() < 0.035);
                let orange = u > 0.083 && u < 0.307 && v + u * 0.52 > 0.105 && v + u * 0.52 < 0.329;
                let bgra: [u8; 4] = if !inside {
                    [0, 0, 0, 0]
                } else if orange {
                    [33, 128, 255, 255]
                } else if shell || ribs {
                    [248, 242, 237, 255]
                } else {
                    [24, 18, 12, 255]
                };
                pixels.extend(bgra);
            }
        }
        pixels.resize(pixels.len() + mask as usize, 0);
        output.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        output.extend((pixels.len() as u32).to_le_bytes());
        output.extend((6 + 16 * sizes.len() as u32 + images.len() as u32).to_le_bytes());
        images.extend(pixels);
    }
    output.extend(images);
    output
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(dir.join("app.ico"), icon()).unwrap();
    fs::write(
        dir.join("app.rc"),
        r#"1 ICON "app.ico"
1 VERSIONINFO
 FILEVERSION 1,0,0,0
 PRODUCTVERSION 1,0,0,0
 FILETYPE 1
 BEGIN
 BLOCK "StringFileInfo"
 BEGIN
 BLOCK "040904B0"
 BEGIN
 VALUE "FileDescription", "BLACKBOX Windows 1.0.0\0"
 VALUE "ProductName", "BLACKBOX\0"
 VALUE "ProductVersion", "1.0.0\0"
 VALUE "FileVersion", "1.0.0.0\0"
 END
 END
 BLOCK "VarFileInfo"
 BEGIN
 VALUE "Translation", 0x0409, 1200
 END
 END
"#,
    )
    .unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    let mut command = if msvc {
        Command::new("rc.exe")
    } else if env::var("HOST").unwrap().contains("windows") {
        Command::new("windres")
    } else {
        Command::new("x86_64-w64-mingw32-windres")
    };
    let obj = if msvc { "app.res" } else { "app.o" };
    if msvc {
        command.args(["/nologo", "/fo", "app.res", "app.rc"]);
    } else {
        command.args(["app.rc", "-O", "coff", "-o", "app.o"]);
    }
    if command
        .current_dir(&dir)
        .status()
        .is_ok_and(|s| s.success())
    {
        println!("cargo:rustc-link-arg-bins={}", dir.join(obj).display());
    } else {
        println!("cargo:warning=Resource compiler unavailable. Using system icon.");
    }
}
