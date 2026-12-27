//! Compiles the user interface and embeds the icon and manifest, for Windows
//! targets only.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }

    // The original only has a light theme.
    let configuration = slint_build::CompilerConfiguration::new().with_style("fluent-light".into());
    slint_build::compile_with_config("ui/app.slint", configuration)?;

    println!("cargo::rerun-if-changed=resources");
    println!("cargo::rerun-if-changed=assets/ApplicationIcon.ico");
    embed_resource::compile("resources/FileConverter.rc", embed_resource::NONE)
        .manifest_required()?;
    Ok(())
}
