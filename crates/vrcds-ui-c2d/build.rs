//! 编译 citro2d C 桥接层并链接 devkitPro 官方 citro2d / citro3d 静态库

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=src/c2d_bridge.c");
    println!("cargo:rerun-if-env-changed=DEVKITPRO");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "horizon" {
        return;
    }

    let devkitpro = env::var("DEVKITPRO").unwrap_or_else(|_| "/opt/devkitpro".to_string());
    let libctru_inc = PathBuf::from(&devkitpro).join("libctru/include");
    let libctru_lib = PathBuf::from(&devkitpro).join("libctru/lib");
    let arm_gcc = PathBuf::from(&devkitpro).join("devkitARM/bin/arm-none-eabi-gcc");

    cc::Build::new()
        .compiler(&arm_gcc)
        .file("src/c2d_bridge.c")
        .include(&libctru_inc)
        .flag("-march=armv6k")
        .flag("-mtune=mpcore")
        .flag("-mfloat-abi=hard")
        .flag("-mtp=soft")
        .flag("-D__3DS__")
        .flag("-O2")
        .compile("vrcds_c2d_bridge");

    println!("cargo:rustc-link-search=native={}", libctru_lib.display());
    println!("cargo:rustc-link-lib=static=citro2d");
    println!("cargo:rustc-link-lib=static=citro3d");
}
