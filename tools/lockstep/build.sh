#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
source=${CEMU_CORE:-$here/../../../networking/CEmu-lwIP-CE/core}
out=$here/../../target/lockstep
rm -rf "$out/core"
mkdir -p "$out"
cp -r "$source" "$out/core"
find "$out/core" -name '*.o' -delete
rm -f "$out/core/libcemucore.a" "$out/core/usb/physical.c" "$out/core/usb/physical_macos.c" "$out/core/os/os-win32.c" "$out/core/os/os-emscripten.c" "$out/core/arm/tinycthread.c"
sed -i 's/^static void cpu_inst_start(void) {$/void lockstep_trace(void);\nstatic void cpu_inst_start(void) {\n    lockstep_trace();/' "$out/core/cpu.c"
grep -q 'lockstep_trace();' "$out/core/cpu.c"
files=$(find "$out/core" -name '*.c' -not -path '*/arm/*/*')
cc -O2 -std=gnu11 -DHAVE_C11_THREADS -w -I"$out/core" -I"$out/core/arm/CMSIS/Core/Include" $files "$here/harness.c" -o "$out/harness" -lm -lpthread
echo "$out/harness"
