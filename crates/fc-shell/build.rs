//! Gives the DLL a version resource, as the .NET assembly had one.
//!
//! The installer needs it: Windows Installer keeps an existing versioned file
//! over an unversioned new one, and the 2.2.0 extension is versioned 1.2.1.0.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }

    let number = |name: &str| {
        env::var(name)
            .ok()
            .and_then(|value| value.parse::<u16>().ok())
            .unwrap_or_else(|| panic!("{name} is not a version number"))
    };
    let major = number("CARGO_PKG_VERSION_MAJOR");
    let minor = number("CARGO_PKG_VERSION_MINOR");
    let patch = number("CARGO_PKG_VERSION_PATCH");
    let version = format!("{major}.{minor}.{patch}.0");

    // Numbers stand for VERSIONINFO, VOS_NT_WINDOWS32 and VFT_DLL, so that no
    // Windows header is needed. 040904B0 is US English, Unicode.
    let script = format!(
        r#"1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004L
FILETYPE 0x2L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "FileConverterExtension"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "FileConverterExtension.dll"
            VALUE "LegalCopyright", L"Copyright \xA9 2026"
            VALUE "OriginalFilename", "FileConverterExtension.dll"
            VALUE "ProductName", "FileConverterExtension"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let path = out.join("version.rc");
    fs::write(&path, script).expect("write the resource script");
    embed_resource::compile_for_everything(&path, embed_resource::NONE)
        .manifest_required()
        .expect("compile the version resource");
}
