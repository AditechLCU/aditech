// unrar_sys decides whether to compile isnt.cpp from the *host* OS, so a
// Linux -> Windows cross build misses these two functions. Provide them here.
#include <windows.h>

DWORD WinNT()
{
  OSVERSIONINFOW v;
  ZeroMemory(&v, sizeof(v));
  v.dwOSVersionInfoSize = sizeof(v);
#pragma GCC diagnostic ignored "-Wdeprecated-declarations"
  if (!GetVersionExW(&v) || v.dwPlatformId != VER_PLATFORM_WIN32_NT)
    return 0;
  return v.dwMajorVersion * 0x100 + v.dwMinorVersion;
}

bool IsWindows11OrGreater()
{
  OSVERSIONINFOW v;
  ZeroMemory(&v, sizeof(v));
  v.dwOSVersionInfoSize = sizeof(v);
  if (!GetVersionExW(&v)) return false;
  return v.dwMajorVersion >= 10 && v.dwBuildNumber >= 22000;
}
