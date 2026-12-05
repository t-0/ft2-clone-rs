// Finds and links SDL2, sets the build date and SDL2 version for the program,
// and compiles the Windows resources.

use std::path::{Path, PathBuf};

fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();

    // (the SDL2 version the program is built against: ft2_main.rs checks it at startup)
    println!("cargo:rustc-env=FT2_SDL_VERSION={}", find_sdl2(&target_os));

    // the build date in C's __DATE__ format ("Nov 28 2026"), for the about screen
    println!("cargo:rustc-env=FT2_BUILD_DATE={}", build_date());

    if target_os == "macos" {
        for fw in ["Cocoa", "CoreAudio", "CoreFoundation"] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    } else if target_os == "linux" {
        if pkg_config::probe_library("libfts").is_err() {
            // glibc provides fts; musl needs musl-fts
        }
    } else if target_os == "windows" {
        for lib in ["shlwapi", "winmm", "ole32", "shell32", "user32", "gdi32"] {
            println!("cargo:rustc-link-lib={lib}");
        }
        windows_resources();
    }
}

/// Windows: compiles src/ft2-clone.rc (version info, icon, manifest) into the
/// program, with zig's or MinGW's resource compiler for the GNU targets (e.g.
/// cross-compiling with cargo-zigbuild) or rc.exe (via embed-resource) for
/// MSVC. Without a resource compiler the program builds without them.
fn windows_resources() {
    for f in ["src/ft2-clone.rc", "src/ft2-clone.manifest", "src/gfxdata/icon/ft2-clone.ico"] {
        println!("cargo:rerun-if-changed={f}");
    }
    // the version ("2.30"; the same as ft2_video.rs's PROG_VER_STR)
    let ver = format!(
        "{}.{}",
        std::env::var("CARGO_PKG_VERSION_MAJOR").unwrap(),
        std::env::var("CARGO_PKG_VERSION_MINOR").unwrap()
    );
    let wide = std::env::var("CARGO_CFG_TARGET_POINTER_WIDTH").unwrap() == "64";
    let mut defines = vec![format!("PROG_VER_STR=\"{ver}\"")];
    if wide {
        defines.push("_WIN64".into());
    }

    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        #[cfg(windows)]
        {
            embed_resource::compile("src/ft2-clone.rc", &defines).manifest_required().unwrap();
            return;
        }
        #[cfg(not(windows))]
        {
            println!("cargo:warning=no Windows resources (icon, version, manifest): MSVC builds need Windows");
            return;
        }
    }

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ft2-clone-res.o");
    let _ = std::fs::remove_file(&out);
    let run = |cmd: &mut std::process::Command| cmd.current_dir("src").status().is_ok_and(|s| s.success());
    let zig = std::env::var("ZIG").unwrap_or_else(|_| "zig".into());
    let mut zig_cmd = std::process::Command::new(&zig);
    zig_cmd.args(["rc", "/:auto-includes", "gnu", "/:target", if wide { "x64" } else { "x86" }]);
    for d in &defines {
        zig_cmd.arg("/d").arg(d);
    }
    if !wide {
        // (zig's preprocessor defines it whatever the target)
        zig_cmd.args(["/u", "_WIN64"]);
    }
    zig_cmd.arg("/fo").arg(&out).arg("ft2-clone.rc");
    let ok = run(&mut zig_cmd)
        || ["x86_64-w64-mingw32-windres", "i686-w64-mingw32-windres", "windres"].iter().any(|w| {
            let mut c = std::process::Command::new(w);
            c.args(["-O", "coff", "-F", if wide { "pe-x86-64" } else { "pe-i386" }]);
            for d in &defines {
                c.arg(format!("-D{d}"));
            }
            run(c.arg("-i").arg("ft2-clone.rc").arg("-o").arg(&out))
        });
    if ok {
        println!("cargo:rustc-link-arg-bins={}", out.display());
    } else {
        println!("cargo:warning=no Windows resources (icon, version, manifest): no zig or windres found");
    }
}

/// Links SDL2 and returns its version ("major.minor.patch").
fn find_sdl2(target_os: &str) -> String {
    if target_os == "windows" {
        return find_sdl2_windows();
    }
    println!("cargo:rerun-if-env-changed=SDL2_FRAMEWORK_DIR");
    if target_os == "macos" {
        if let Some(dir) = std::env::var_os("SDL2_FRAMEWORK_DIR") {
            return find_sdl2_framework(PathBuf::from(dir));
        }
    }
    pkg_config::Config::new()
        .atleast_version("2.0.0")
        .probe("sdl2")
        .expect("SDL2 not found via pkg-config")
        .version
}

/// Windows: SDL2's development files (include/SDL2/*.h and the import
/// libraries, lib64/SDL2.lib or lib/ for 32-bit) from SDL2_DIR, by default the
/// copy in windows-sdl2/. The program needs SDL2.dll next to it
/// (release/win64/SDL2.dll, release/win32/SDL2.dll).
fn find_sdl2_windows() -> String {
    println!("cargo:rerun-if-env-changed=SDL2_DIR");
    let dir = std::env::var_os("SDL2_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("windows-sdl2"));
    let wide = std::env::var("CARGO_CFG_TARGET_POINTER_WIDTH").unwrap() == "64";
    let libdir = dir.join(if wide { "lib64" } else { "lib" });
    assert!(libdir.join("SDL2.lib").exists(), "SDL2 not found: set SDL2_DIR (no {})", libdir.join("SDL2.lib").display());
    println!("cargo:rustc-link-search=native={}", libdir.display());
    println!("cargo:rustc-link-lib=dylib=SDL2");

    sdl_header_version(&dir.join("include/SDL2"))
}

/// macOS app bundle: link SDL2.framework from SDL2_FRAMEWORK_DIR (the folder
/// holding it, e.g. the bundle's Contents/Frameworks) instead of pkg-config's
/// SDL2, and find it next to the executable at run time
/// (@executable_path/../Frameworks).
fn find_sdl2_framework(dir: PathBuf) -> String {
    let headers = dir.join("SDL2.framework/Headers");
    assert!(headers.join("SDL.h").exists(), "no SDL2.framework in SDL2_FRAMEWORK_DIR ({})", dir.display());
    println!("cargo:rustc-link-search=framework={}", dir.display());
    println!("cargo:rustc-link-lib=framework=SDL2");
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks");
    sdl_header_version(&headers)
}

/// "major.minor.patch" from the SDL_version.h in `include`.
fn sdl_header_version(include: &Path) -> String {
    let header = std::fs::read_to_string(include.join("SDL_version.h")).expect("SDL_version.h");
    let num = |name: &str| {
        header
            .lines()
            .find_map(|l| l.strip_prefix("#define ")?.trim().strip_prefix(name)?.trim().parse::<u32>().ok())
            .unwrap_or_else(|| panic!("{name} not in SDL_version.h"))
    };
    format!("{}.{}.{}", num("SDL_MAJOR_VERSION"), num("SDL_MINOR_VERSION"), num("SDL_PATCHLEVEL"))
}

/// Today's date as C's `__DATE__` ("Mmm dd yyyy", day padded with a space).
fn build_date() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // days since 1970-01-01 -> civil date (Howard Hinnant's algorithm)
    let z = (secs / 86400) as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {:>2} {}", MONTHS[(m - 1) as usize], d, y)
}
