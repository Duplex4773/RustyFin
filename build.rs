use std::{env, fs, io, path::PathBuf};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    println!("cargo:rerun-if-env-changed=RUSTYFIN_BUILD_VERSION");
    println!("cargo:rerun-if-changed=VERSION");
    let version = env::var("RUSTYFIN_BUILD_VERSION").unwrap_or_else(|_| {
        match fs::read_to_string("VERSION") {
            Ok(value) => value.trim().to_owned(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                env!("CARGO_PKG_VERSION").into()
            }
            Err(error) => panic!("reading VERSION: {error}"),
        }
    });
    let parts: Vec<_> = version.split('.').collect();
    assert!(
        parts.len() == 3
            && parts.iter().all(|part| {
                part.parse::<u16>()
                    .is_ok_and(|number| number.to_string() == *part)
            }),
        "invalid RustyFin build version: {version}"
    );
    println!("cargo:rustc-env=RUSTYFIN_VERSION={version}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        fs::write(
            out.join("rustyfin-version.h"),
            format!(
                "#define RUSTYFIN_VERSION_NUM {},0\n#define RUSTYFIN_VERSION_STR \"{version}\"\n",
                parts.join(",")
            ),
        )
        .expect("writing the Windows version header");

        println!("cargo:rerun-if-changed=native/rustyfin.rc");
        println!("cargo:rerun-if-changed=assets/brand/waterline.ico");
        embed_resource::compile(
            "native/rustyfin.rc",
            embed_resource::ParamsIncludeDirs([&out]),
        )
        .manifest_required()
        .expect("embedding the RustyFin application icon and version");
    }
    println!("cargo:rerun-if-changed=assets/shaders");
    // Cargo's package directory can have a separate fingerprint directory.
    // Keep the shaders and notices beside the executable in either layout.
    let shaders = out
        .ancestors()
        .find(|directory| directory.file_name().is_some_and(|name| name == "build"))
        .and_then(|directory| directory.parent())
        .expect("Cargo profile directory")
        .join("shaders");
    fs::create_dir_all(&shaders).expect("creating the shader directory");
    for asset in fs::read_dir("assets/shaders").expect("reading bundled shaders") {
        let asset = asset.expect("reading a bundled shader");
        fs::copy(asset.path(), shaders.join(asset.file_name()))
            .expect("installing a bundled shader");
    }
}
