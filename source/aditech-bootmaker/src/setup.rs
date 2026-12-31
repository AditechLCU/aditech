//! autounattend.xml for Windows setup: skips the checks and questions the person chose.

#[derive(Clone, Default)]
pub struct WinOptions {
    /// no TPM 2.0 / Secure Boot / 4 GB RAM checks (Windows 11 on older PCs)
    pub bypass_checks: bool,
    /// set up without a Microsoft account or internet
    pub local_account: bool,
    /// local account name (empty = Windows asks)
    pub user: String,
    /// answer the privacy questions with "no" and skip them
    pub skip_privacy: bool,
    /// stop Windows from turning on BitLocker by itself
    pub no_bitlocker: bool,
    /// Thai formats, Thai keyboard and Bangkok time zone
    pub thai_region: bool,
    /// remove preinstalled extras (Clipchamp, News, Solitaire...) and stop new ones arriving
    pub debloat: bool,
    /// copy this PC's drivers onto the USB drive
    pub drivers_this_pc: bool,
    /// a folder of drivers (.inf) chosen by the person
    pub drivers_dir: Option<std::path::PathBuf>,
}

impl WinOptions {
    /// true when an autounattend.xml is needed
    pub fn any(&self) -> bool {
        self.bypass_checks || self.local_account || self.skip_privacy || self.no_bitlocker || self.thai_region || self.debloat
    }
}

/// Runs once at first sign-in (copied to C:\Windows\Setup\Scripts by setup).
pub const DEBLOAT_PS1: &str = r#"# Aditech BootMaker: removes apps most people never use. Store, Photos, Calculator, Xbox and drivers are kept.
$apps = @('Clipchamp.Clipchamp','Microsoft.BingNews','Microsoft.BingWeather','Microsoft.BingSearch','Microsoft.GetHelp',
  'Microsoft.Getstarted','Microsoft.MicrosoftOfficeHub','Microsoft.MicrosoftSolitaireCollection','Microsoft.People',
  'Microsoft.PowerAutomateDesktop','Microsoft.Todos','Microsoft.WindowsFeedbackHub','Microsoft.WindowsMaps',
  'Microsoft.ZuneVideo','MicrosoftTeams','MSTeams','Microsoft.OutlookForWindows','Microsoft.Windows.DevHome',
  'Microsoft.549981C3F5F10','Microsoft.Copilot','Microsoft.MicrosoftJournal','Microsoft.BingTranslator')
foreach ($a in $apps) {
  Get-AppxPackage -AllUsers -Name $a -ErrorAction SilentlyContinue | Remove-AppxPackage -AllUsers -ErrorAction SilentlyContinue
  Get-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -eq $a } | Remove-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Out-Null
}
"#;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Windows account names cannot contain these and are at most 20 characters.
pub fn clean_user(name: &str) -> String {
    name.trim().chars().filter(|c| !"\"/\\[]:;|=,+*?<>@".contains(*c) && !c.is_control()).take(20).collect::<String>().trim_end_matches('.').to_string()
}

const COMPONENT: &str = r#"processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS""#;

fn commands(cmds: &[String]) -> String {
    let mut out = String::from("      <RunSynchronous>\n");
    for (i, c) in cmds.iter().enumerate() {
        out.push_str(&format!(
            "        <RunSynchronousCommand wcm:action=\"add\"><Order>{}</Order><Path>{}</Path></RunSynchronousCommand>\n",
            i + 1,
            esc(c)
        ));
    }
    out.push_str("      </RunSynchronous>\n");
    out
}

pub fn autounattend(o: &WinOptions) -> String {
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Made by Aditech BootMaker -->\n<unattend xmlns=\"urn:schemas-microsoft-com:unattend\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\n");
    if o.bypass_checks {
        let pe: Vec<String> = ["BypassTPMCheck", "BypassSecureBootCheck", "BypassRAMCheck", "BypassStorageCheck", "BypassCPUCheck"]
            .iter()
            .map(|v| format!("reg add HKLM\\SYSTEM\\Setup\\LabConfig /v {v} /t REG_DWORD /d 1 /f"))
            .collect();
        x.push_str(&format!("  <settings pass=\"windowsPE\">\n    <component name=\"Microsoft-Windows-Setup\" {COMPONENT}>\n{}      <UserData><AcceptEula>true</AcceptEula></UserData>\n    </component>\n  </settings>\n", commands(&pe)));
    }
    let mut sp = vec![];
    if o.local_account {
        sp.push("reg add HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\OOBE /v BypassNRO /t REG_DWORD /d 1 /f".to_string());
    }
    if o.no_bitlocker {
        sp.push("reg add HKLM\\SYSTEM\\CurrentControlSet\\Control\\BitLocker /v PreventDeviceEncryption /t REG_DWORD /d 1 /f".to_string());
    }
    if o.debloat {
        sp.push("reg add HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\CloudContent /v DisableWindowsConsumerFeatures /t REG_DWORD /d 1 /f".to_string());
    }
    if !sp.is_empty() {
        x.push_str(&format!("  <settings pass=\"specialize\">\n    <component name=\"Microsoft-Windows-Deployment\" {COMPONENT}>\n{}    </component>\n  </settings>\n", commands(&sp)));
    }
    let user = clean_user(&o.user);
    if o.local_account || o.skip_privacy || o.thai_region || o.debloat {
        x.push_str("  <settings pass=\"oobeSystem\">\n");
        if o.thai_region {
            x.push_str(&format!("    <component name=\"Microsoft-Windows-International-Core\" {COMPONENT}>\n      <InputLocale>0409:00000409;041e:0000041e</InputLocale>\n      <SystemLocale>th-TH</SystemLocale>\n      <UserLocale>th-TH</UserLocale>\n    </component>\n"));
        }
        x.push_str(&format!("    <component name=\"Microsoft-Windows-Shell-Setup\" {COMPONENT}>\n"));
        if o.thai_region {
            x.push_str("      <TimeZone>SE Asia Standard Time</TimeZone>\n");
        }
        if o.local_account || o.skip_privacy {
            x.push_str("      <OOBE>\n");
            if o.local_account {
                x.push_str("        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>\n");
            }
            if o.skip_privacy {
                x.push_str("        <HideEULAPage>true</HideEULAPage>\n        <ProtectYourPC>3</ProtectYourPC>\n");
            }
            x.push_str("      </OOBE>\n");
        }
        let mut first = vec![];
        if o.local_account && !user.is_empty() {
            // empty password; Windows asks for a new one at first sign-in
            x.push_str(&format!(
                "      <UserAccounts>\n        <LocalAccounts>\n          <LocalAccount wcm:action=\"add\"><Name>{0}</Name><DisplayName>{0}</DisplayName><Group>Administrators</Group><Password><Value></Value><PlainText>true</PlainText></Password></LocalAccount>\n        </LocalAccounts>\n      </UserAccounts>\n",
                esc(&user)
            ));
            x.push_str(&format!("      <AutoLogon><Enabled>true</Enabled><LogonCount>1</LogonCount><Username>{}</Username><Password><Value></Value><PlainText>true</PlainText></Password></AutoLogon>\n", esc(&user)));
            first.push(format!("net user \"{user}\" /logonpasswordchg:yes"));
            first.push("net accounts /maxpwage:unlimited".to_string());
        }
        if o.debloat {
            first.push("powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\\Windows\\Setup\\Scripts\\aditech-debloat.ps1".to_string());
        }
        if !first.is_empty() {
            x.push_str("      <FirstLogonCommands>\n");
            for (i, c) in first.iter().enumerate() {
                x.push_str(&format!("        <SynchronousCommand wcm:action=\"add\"><Order>{}</Order><CommandLine>{}</CommandLine></SynchronousCommand>\n", i + 1, esc(c)));
            }
            x.push_str("      </FirstLogonCommands>\n");
        }
        x.push_str("    </component>\n  </settings>\n");
    }
    x.push_str("</unattend>\n");
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml() {
        let o = WinOptions { bypass_checks: true, local_account: true, user: " สมชาย<1>/ ".into(), skip_privacy: true, no_bitlocker: true, thai_region: true, debloat: true, ..Default::default() };
        let x = autounattend(&o);
        assert!(x.contains("BypassTPMCheck") && x.contains("BypassNRO") && x.contains("PreventDeviceEncryption"));
        assert!(x.contains("<Name>สมชาย1</Name>"));
        assert!(x.contains("<ProtectYourPC>3</ProtectYourPC>"));
        // well formed enough: every opened settings block is closed
        assert_eq!(x.matches("<settings").count(), x.matches("</settings>").count());
        assert_eq!(x.matches("<settings").count(), 3);
        assert!(x.contains("SE Asia Standard Time") && x.contains("th-TH") && x.contains("aditech-debloat.ps1"));
        assert!(x.contains("<Order>3</Order><CommandLine>powershell.exe"));
        let only = autounattend(&WinOptions { no_bitlocker: true, ..Default::default() });
        assert!(!only.contains("windowsPE") && !only.contains("oobeSystem") && only.contains("specialize"));
        assert_eq!(clean_user("a.b."), "a.b");
        assert_eq!(clean_user(&"x".repeat(30)).len(), 20);
    }
}
