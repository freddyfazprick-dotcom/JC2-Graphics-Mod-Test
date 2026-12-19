#!/bin/sh
# Linker for i686-pc-windows-gnu using zig's bundled mingw toolchain (no system mingw needed).
# Drops or rewrites the few flags zig's lld front end does not take:
#  - libgcc/mingw runtime libraries (zig links its own mingw CRT)
#  - "-Wl,x.def" -> "x.def"
#  - "-lname.with.dots" (windows-sys import libraries) -> the full path of libname.with.dots.a from the -L dirs
args=""; libdirs=""
prev=""; for a in "$@"; do if [ "$prev" = "-L" ]; then libdirs="$libdirs $a"; fi; case "$a" in -L?*) libdirs="$libdirs ${a#-L}" ;; esac; prev="$a"; done
for a in "$@"; do
  case "$a" in
    -lgcc_eh|-lgcc_s|-lmsvcrt|-lmingwex|-lmingw32|-lgcc|-nodefaultlibs|-l:libpthread.a|-fno-use-linker-plugin|-Wl,--disable-auto-image-base|-Wl,--dynamicbase|-Wl,--large-address-aware|-Wl,--nxcompat|-Wl,-O1) ;;
    -Wl,*.def) args="$args '${a#-Wl,}'" ;;
    -l*.*)
      n="${a#-l}"; found=""
      for d in $libdirs; do [ -f "$d/lib$n.a" ] && found="$d/lib$n.a" && break; done
      if [ -n "$found" ]; then args="$args '$found'"; else args="$args '$a'"; fi ;;
    *) args="$args '$a'" ;;
  esac
done
eval exec "${ZIG:-/tmp/claude-0/s/369473292985/scratchpad/zigtc/ziglang/zig}" cc -target x86-windows-gnu $args -lunwind "$(dirname "$0")/frame_stubs.c"
