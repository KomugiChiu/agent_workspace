#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-gnu
if ! command -v x86_64-w64-mingw32-gcc >/dev/null && command -v x86_64-w64-mingw32-gcc-posix >/dev/null; then
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc-posix
    export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc-posix
    export WINDRES="$PWD/scripts/windres-gnu.sh"
fi
cargo build --locked --release --target "$target"
exe=komugi-agent-workspace.exe
out=dist/windows-x64
mkdir -p "$out"
cp "${CARGO_TARGET_DIR:-target}/$target/release/$exe" "$out/"
cp WINDOWS.md "$out/"
cd "$out"
file "$exe" | grep 'PE32+ executable (GUI) x86-64'
objdump -p "$exe" | awk '/DLL Name:/{print tolower($3)}' | sort -u > imports.txt
if grep -Ei 'lib(gcc|stdc|winpthread)|msys-' imports.txt; then
    echo "Unexpected MinGW runtime dependency" >&2
    exit 1
fi
sha256sum "$exe" > SHA256SUMS.txt
zip -q -FS ../komugi-agent-workspace-windows-x64.zip "$exe" WINDOWS.md SHA256SUMS.txt imports.txt
unzip -t ../komugi-agent-workspace-windows-x64.zip
sha256sum -c SHA256SUMS.txt
