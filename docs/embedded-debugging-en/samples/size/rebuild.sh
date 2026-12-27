#!/bin/sh
# Run with sh rebuild.sh on Linux/x86-64. No target hardware or libc needed.
# All outputs go in a new subdirectory. The ELFs contain data only.
set -eu
export LC_ALL=C
cd "$(dirname "$0")"
out=$(mktemp -d ./size-check.XXXXXXXX)
printf 'Output directory: %s\n' "$out"
cd "$out"

build_case() {
    name=$1
    variant=$2
    shift 2
    gcc -m32 -ffreestanding -fno-pie -fno-pic -fdata-sections -fno-common \
        -fno-toplevel-reorder -Wall -Wextra -Werror -DCASE="$variant" "$@" \
        -c ../sample.c -o sample.o
    ld -m elf_i386 -T ../layout.ld -Map="$name.map" -o "$name.elf" sample.o
    sed -i 's/[[:blank:]]*$//' "$name.map"
    objcopy -O binary "$name.elf" "$name.bin"
}

build_case base 0
build_case zero 1
build_case seed 2
build_case table 3
build_case pad 4
build_case forced 1 -fno-zero-initialized-in-bss

size base.elf zero.elf seed.elf table.elf pad.elf forced.elf
wc -c ./*.bin
for image in seed.bin forced.bin
do
    printf '%s at offset 0x20: ' "$image"
    od -An -tx1 -j32 -N1 "$image"
done
