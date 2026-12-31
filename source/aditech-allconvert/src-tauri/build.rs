fn main() {
    // Aditech version (YYYY.MM.DD[.N]) from the VERSION file
    println!("cargo:rerun-if-changed=../VERSION");
    let ver = std::fs::read_to_string("../VERSION").unwrap_or_else(|_| std::env::var("CARGO_PKG_VERSION").unwrap()).trim().to_string();
    println!("cargo:rustc-env=ADITECH_VERSION={ver}");
    // stamp the same version into the exe (Software Update All reads it): 2026.12.19.4 -> 2026.12.19+4
    let mut p = ver.splitn(4, '.');
    let (y, m, d, n) = (p.next().unwrap_or("0"), p.next().unwrap_or("0"), p.next().unwrap_or("0"), p.next());
    let semver = match n { Some(n) => format!("{}.{}.{}+{}", y.parse::<u64>().unwrap_or(0), m.parse::<u64>().unwrap_or(0), d.parse::<u64>().unwrap_or(0), n), None => format!("{}.{}.{}", y.parse::<u64>().unwrap_or(0), m.parse::<u64>().unwrap_or(0), d.parse::<u64>().unwrap_or(0)) };
    #[allow(unused_unsafe)]
    unsafe { std::env::set_var("TAURI_CONFIG", format!("{{\"version\":\"{semver}\"}}")) };
    let target = std::env::var("TARGET").unwrap_or_default();
    let host = std::env::var("HOST").unwrap_or_default();
    if target.contains("windows") && !host.contains("windows") {
        println!("cargo:rerun-if-changed=shim/unrar_isnt.cpp");
        cc::Build::new()
            .cpp(true)
            .cpp_link_stdlib(None)
            .file("shim/unrar_isnt.cpp")
            .cargo_metadata(false)
            .compile("unrar_isnt_shim");
        let out = std::env::var("OUT_DIR").unwrap();
        println!("cargo:rustc-link-search=native={out}");
        // whole-archive: the symbols must be present even though unrar_sys
        // comes later on the linker command line.
        println!("cargo:rustc-link-lib=static:+whole-archive=unrar_isnt_shim");
        println!("cargo:rustc-link-lib=powrprof");
        // unrar_sys asks for -lpthread (it checks the *host* OS); give the linker only the
        // static library so the exe doesn't need libwinpthread-1.dll next to it.
        let sys = std::path::Path::new("/usr/x86_64-w64-mingw32/lib/libwinpthread.a");
        if sys.exists() {
            let out = std::env::var("OUT_DIR").unwrap();
            for name in ["libpthread.a", "libwinpthread.a"] {
                let _ = std::fs::copy(sys, std::path::Path::new(&out).join(name));
            }
            println!("cargo:rustc-link-search=native={out}");
        }
    }
    tauri_build::build()
}
