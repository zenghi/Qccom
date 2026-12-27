#!/bin/sh
# QCCOM size diff lab. Build data-only examples in a new directory.
# Run with sh symbols.sh beside sample.c and layout.ld on Linux x86-64.
set -eu
export LC_ALL=C
cd "$(dirname "$0")"
out=$(mktemp -d ./symbols.XXXXXXXX)
printf 'Output directory: %s\n' "$out"
cd "$out"
mkdir a b
printf '%s\n' 'static unsigned char NAME[COUNT] __attribute__((used, aligned(4)));' > page.c

compile() {
    gcc -m32 -ffreestanding -fno-pie -fno-pic -fdata-sections -fno-common \
        -fno-toplevel-reorder -Wall -Wextra -Werror -c "$@"
}

link_map() {
    image=$1
    shift
    ld -m elf_i386 -T ../layout.ld -Map="$image.map" -o "$image.elf" sample.o "$@"
    sed -i 's/[[:blank:]]*$//' "$image.map"
}

# The two original builds from the size lab. Keep the baseline object for later.
compile -DCASE=1 ../sample.c -o sample.o
link_map zero
objcopy --strip-symbol=buffer zero.elf hidden.elf
compile -DCASE=0 ../sample.c -o sample.o
link_map base

# Compile two internal arrays. Change just the object names or the symbol names.
# Arguments: build, two symbol names, two object stems, two sizes in bytes.
pages() {
    compile -DNAME="$2" -DCOUNT="$6" page.c -o "a/$4.o"
    compile -DNAME="$3" -DCOUNT="$7" page.c -o "b/$5.o"
    link_map "$1" "a/$4.o" "b/$5.o"
}

for version in old new
do
    if [ "$version" = old ]; then
        rx=256
        tx=768
    else
        rx=512
        tx=512
    fi
    pages "shared-$version"  page    page    page page "$rx" "$tx"
    pages "files-$version"   page    page    rx   tx   "$rx" "$tx"
    pages "symbols-$version" rx_page tx_page page page "$rx" "$tx"
done

size ./*.elf
for image in ./*.elf
do
    objcopy -O binary "$image" "${image%.elf}.bin"
done
for image in ./*.bin
do
    cmp base.bin "$image"
done
wc -c ./*.bin
