// Embeds the icon, version info and an "always run as administrator" manifest into the .exe.
// Changing what Windows allows for USB storage needs admin rights, so Windows asks once at start.
fn main() {
    // Aditech version = release date (YYYY.MM.DD[.N]) kept in the VERSION file.
    println!("cargo:rerun-if-changed=VERSION");
    let ver = std::fs::read_to_string("VERSION").unwrap_or_else(|_| "0.0.0".into()).trim().to_string();
    println!("cargo:rustc-env=ADITECH_VERSION={ver}");
    let mut parts = ver.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).chain(std::iter::repeat(0));
    let packed = (0..4).fold(0u64, |acc, _| (acc << 16) | (parts.next().unwrap() & 0xffff));
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "Aditech Software Update All")
            .set("FileDescription", "Aditech Software Update All")
            .set("CompanyName", "Aditech")
            .set("FileVersion", &ver)
            .set("ProductVersion", &ver)
            .set_version_info(winresource::VersionInfo::FILEVERSION, packed)
            .set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed)
            .set("LegalCopyright", "Free software by Aditech")
            .set("OriginalFilename", "AditechSoftwareUpdateAll.exe")
            .set("InternalName", "AditechSoftwareUpdateAll")
            .set_manifest(
                r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
<requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
</requestedPrivileges></security></trustInfo>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
<supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
</application></compatibility>
</assembly>"#,
            );
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed Windows resources: {e}");
        }
    }
}
