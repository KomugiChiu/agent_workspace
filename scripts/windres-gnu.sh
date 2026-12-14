#!/usr/bin/env bash
set -euo pipefail
compiler="${CC_x86_64_pc_windows_gnu:-x86_64-w64-mingw32-gcc}"
exec x86_64-w64-mingw32-windres --preprocessor="$compiler" --preprocessor-arg=-E --preprocessor-arg=-xc --preprocessor-arg=-DRC_INVOKED "$@"
