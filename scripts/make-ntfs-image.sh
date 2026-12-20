#!/usr/bin/env bash
# Builds a small NTFS image used by the MFT reader test (Linux, needs ntfs-3g + FUSE).
#   sudo scripts/make-ntfs-image.sh /tmp/test.ntfs
#   GZ_NTFS_IMAGE=/tmp/test.ntfs cargo test scans_ntfs_image
set -euo pipefail
IMG=${1:-/tmp/gz-clean-test.ntfs}
MNT=$(mktemp -d)
rm -f "$IMG"
truncate -s 64M "$IMG"
mkntfs -F -Q -q "$IMG"
ntfs-3g "$IMG" "$MNT"
mkdir -p "$MNT/docs/a/b/c" "$MNT/many"
head -c $((5 * 1024 * 1024)) /dev/urandom > "$MNT/docs/big.bin"
printf 'hello world\n' > "$MNT/docs/small.txt"
printf 'x' > "$MNT/docs/a/b/c/deep.txt"
for i in $(seq 1 3000); do head -c 100 /dev/zero > "$MNT/many/file-$i.dat"; done
printf 'abc' > "$MNT/Nombre largo con espacios y ñ.txt"
umount "$MNT"
rmdir "$MNT"
echo "NTFS image ready: $IMG"
