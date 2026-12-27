use std::{env, fs, path::Path};

/// Gives the executable its icon and version details.
fn main() {
    println!("cargo:rerun-if-changed=VERSION");
    println!("cargo:rerun-if-changed=assets/app.ico");
    let version = fs::read_to_string("VERSION").expect("VERSION should be readable");
    let version = version.trim();
    let parts: Vec<u16> = version
        .split('.')
        .map(|part| part.parse().expect("VERSION should look like 1.2.3"))
        .collect();
    let [major, minor, patch] = parts[..] else {
        panic!("VERSION should look like 1.2.3, not {version}");
    };
    let icon = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/app.ico");
    let icon = icon.display().to_string().replace('\\', "/");
    // GPUI's Windows backend loads the application icon from resource 1.
    let script = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "FileDescription", "Process Treemap"
            VALUE "ProductName", "Process Treemap"
            VALUE "OriginalFilename", "process-treemap.exe"
            VALUE "FileVersion", "{version}"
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
    let resource = Path::new(&env::var("OUT_DIR").unwrap()).join("app.rc");
    fs::write(&resource, script).unwrap();
    embed_resource::compile(resource, embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
