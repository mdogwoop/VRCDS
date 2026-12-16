//! 编译 3DS mbedTLS 2.28 HTTPS 客户端 C 桥接层并链接 portlibs 静态库

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=src/tls_client.c");
    println!("cargo:rerun-if-env-changed=DEVKITPRO");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "horizon" {
        return;
    }

    let devkitpro = env::var("DEVKITPRO").unwrap_or_else(|_| "/opt/devkitpro".to_string());
    let libctru_inc = PathBuf::from(&devkitpro).join("libctru/include");
    let portlibs_inc = PathBuf::from(&devkitpro).join("portlibs/3ds/include");
    let portlibs_lib = PathBuf::from(&devkitpro).join("portlibs/3ds/lib");
    let arm_gcc = PathBuf::from(&devkitpro).join("devkitARM/bin/arm-none-eabi-gcc");

    cc::Build::new()
        .compiler(&arm_gcc)
        .file("src/tls_client.c")
        .include(&libctru_inc)
        .include(&portlibs_inc)
        .flag("-march=armv6k")
        .flag("-mtune=mpcore")
        .flag("-mfloat-abi=hard")
        .flag("-mtp=soft")
        .flag("-D__3DS__")
        .flag("-O2")
        .compile("vrcds_tls_client");

    println!("cargo:rustc-link-search=native={}", portlibs_lib.display());
    /* 链接顺序必须满足静态库依赖：curl -> mbedtls -> mbedx509 -> mbedcrypto -> z */
    println!("cargo:rustc-link-lib=static=curl");
    println!("cargo:rustc-link-lib=static=mbedtls");
    println!("cargo:rustc-link-lib=static=mbedx509");
    println!("cargo:rustc-link-lib=static=mbedcrypto");
    println!("cargo:rustc-link-lib=static=z");
}
