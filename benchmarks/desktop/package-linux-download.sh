#!/usr/bin/env bash
# Publish an existing GNU/Linux tracker build, not a new Cargo configuration.
set -euo pipefail
export LC_ALL=C
unset TAR_OPTIONS XZ_DEFAULTS XZ_OPT

usage="Usage: $0 PATH/issue_tracker EXISTING_OUTPUT_DIRECTORY"
if [[ $# == 1 && $1 == --help ]]; then
    echo "$usage"
    echo "Archive an x86-64 GNU/Linux build as tar.xz; no rebuild or overwrite."
    exit 0
fi
if [[ $# != 2 || ${1##*/} != issue_tracker || ! -f $1 || ! -x $1 || -L $1 || ! -d $2 ]]; then
    echo "$usage" >&2
    exit 1
fi
# Take a stable copy so a concurrent relink cannot change the loader
# requirement between checking the ELF tags and writing the archive.
stage=$(mktemp -d -- "$2/.issue_tracker.XXXXXXXX")
tmp=$stage/download.tar.xz
trap 'rm -f -- "$tmp" "$stage/issue_tracker"; rmdir -- "$stage"' EXIT
cp --reflink=auto -- "$1" "$stage/issue_tracker"
elf=$(readelf -WhldV -- "$stage/issue_tracker")
if [[ $elf != *"Advanced Micro Devices X86-64"* ||
      $elf != *"Requesting program interpreter: /lib64/ld-linux-x86-64.so.2]"* ]]; then
    echo "Expected an x86-64 GNU/Linux executable." >&2
    exit 1
fi

# Never label a compact RELR build as the ordinary Linux package.
suffix=
if [[ $elf == *"(RELR)"* ]]; then
    if [[ $elf != *"Name: GLIBC_ABI_DT_RELR "* ]]; then
        echo "Missing GLIBC_ABI_DT_RELR version requirement." >&2
        exit 1
    fi
    suffix=-relr
fi
archive=$2/issue_tracker-linux-x86_64$suffix.tar.xz
if [[ -e $archive || -L $archive ]]; then
    echo "Refusing to replace $archive" >&2
    exit 1
fi

# Normalize the tar header, then encode x86 call addresses before LZMA2.
# Limit both encoders and decoders to one worker. Verify the entire stream
# and the executable bytes before atomically publishing without replacement.
tar --format=ustar --numeric-owner --owner=0 --group=0 --mode=0755 --mtime=@0 \
    -C "$stage" -cf - issue_tracker |
    xz -T1 --x86 --lzma2=preset=4 -c > "$tmp"
xz -T1 -dc -- "$tmp" | tar -xOf - issue_tracker | cmp -- "$stage/issue_tracker" -
chmod 0644 -- "$tmp"
ln -T -- "$tmp" "$archive"
sha256sum -- "$archive"
