// Embeds the icon and version info into the .exe.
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
            .set("ProductName", "Aditech BootMaker")
            .set("FileDescription", "Aditech BootMaker")
            .set("CompanyName", "Aditech")
            .set("FileVersion", &ver)
            .set("ProductVersion", &ver)
            .set_version_info(winresource::VersionInfo::FILEVERSION, packed)
            .set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed)
            .set("LegalCopyright", "Free software by Aditech")
            .set("OriginalFilename", "AditechBootMaker.exe")
            .set("InternalName", "AditechBootMaker")
            // writes whole disks: needs Administrator; Common Controls 6; sharp text on high-DPI screens
            .set_manifest(
                r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
<requestedExecutionLevel level="requireAdministrator" uiAccess="false"/>
</requestedPrivileges></security></trustInfo>
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
<dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
<dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
</windowsSettings></application>
</assembly>"#,
            );
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed Windows resources: {e}");
        }
    }
}
