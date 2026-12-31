# source this before a Windows cross build
H=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export CXXFLAGS_x86_64_pc_windows_gnu="-I$H/mingw-include"
export CFLAGS_x86_64_pc_windows_gnu="-I$H/mingw-include"
