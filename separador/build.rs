use std::path::{Path, PathBuf};

fn main() {
    for ruta in [
        "nativo/CMakeLists.txt",
        "nativo/puente.cpp",
        "nativo/vulkan_al_vuelo.cpp",
        "nativo/BSRoformer.cpp/src",
        "nativo/ggml/src",
    ] {
        println!("cargo:rerun-if-changed={ruta}");
    }
    assert!(
        Path::new("nativo/ggml/CMakeLists.txt").exists() && Path::new("nativo/BSRoformer.cpp/src").exists(),
        "faltan los submódulos: git submodule update --init"
    );
    let sistema = std::env::var("CARGO_CFG_TARGET_OS").expect("cargo siempre lo define");
    let (mac, windows) = (sistema == "macos", sistema == "windows");
    let vulkan = windows || cfg!(feature = "vulkan");
    let mut nativo = cmake::Config::new("nativo");
    nativo.profile("Release").build_target("separador_nativo");
    nativo.define("SEPARADOR_VULKAN", if vulkan { "ON" } else { "OFF" });
    if mac || windows {
        // la app se compila en un computador y corre en otro
        nativo.define("GGML_NATIVE", "OFF");
    }
    if mac {
        nativo.define("CMAKE_OSX_DEPLOYMENT_TARGET", "14.0");
    }
    if windows {
        nativo.cflag("-include").cflag(std::env::current_dir().expect("hay carpeta").join("nativo/mingw_viejo.h"));
    }
    let salida = nativo.build().join("build");
    let enlazar = |nombre: &str| println!("cargo:rustc-link-lib={nombre}");
    // en Windows, ggml nombra sus bibliotecas sin el «lib» de adelante
    let ggml = |nombre: &str| match windows {
        true => enlazar(&format!("static:+verbatim={nombre}.a")),
        false => enlazar(&format!("static={nombre}")),
    };

    println!("cargo:rustc-link-search=native={}", salida.join("lib").display());
    enlazar("static=separador_nativo");
    ggml("ggml");
    if mac {
        ggml("ggml-metal");
        ggml("ggml-blas");
    }
    if vulkan {
        println!("cargo:rustc-link-search=native={}", salida.join("vk-shaderc/lib/Release").display());
        ggml("ggml-vulkan");
        ggml("shaderc_combined");
    }
    ggml("ggml-cpu");
    ggml("ggml-base");
    match sistema.as_str() {
        "macos" => {
            for marco in ["Foundation", "Metal", "MetalKit", "Accelerate"] {
                enlazar(&format!("framework={marco}"));
            }
            enlazar("c++");
        }
        "windows" => {
            // adentro del .exe, para no repartir las DLL de MinGW
            enlazar("advapi32");
            for nombre in ["stdc++", "winpthread"] {
                let ruta = de_mingw(&format!("lib{nombre}.a"));
                println!("cargo:rustc-link-search=native={}", ruta.parent().expect("está en una carpeta").display());
                enlazar(&format!("static:-bundle={nombre}"));
            }
        }
        _ => enlazar("stdc++"),
    }
}

/// Dónde tiene MinGW una de sus bibliotecas.
fn de_mingw(archivo: &str) -> PathBuf {
    let compilador = cc::Build::new().cpp(true).get_compiler();
    let salida = compilador.to_command().arg(format!("-print-file-name={archivo}")).output().expect("falta MinGW");
    PathBuf::from(String::from_utf8_lossy(&salida.stdout).trim())
}
