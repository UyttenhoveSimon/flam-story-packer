#!/usr/bin/env bash
# Essai complet sur un disque FAT virtuel qui imite une Flam (clés inventées).
# Usage : tests/usb.sh chemin/vers/flam
set -euo pipefail
flam=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
work=$(mktemp -d)
official=11111111-2222-4333-8444-555555555555

if [ "$(uname)" = Darwin ]; then
  hdiutil create -quiet -size 64m -fs "MS-DOS FAT32" -volname FLAMTEST "$work/disk.dmg"
  hdiutil attach -quiet -nobrowse "$work/disk.dmg"
  disk=/Volumes/FLAMTEST
  cleanup() { [ ! -d "$disk" ] || hdiutil detach -quiet "$disk"; rm -rf "$work"; }
else
  disk=/media/$USER/FLAMTEST
  truncate -s 64M "$work/disk.img"
  mkfs.vfat -F 32 "$work/disk.img" > /dev/null
  sudo mkdir -p "$disk"
  sudo mount -o "loop,uid=$(id -u)" "$work/disk.img" "$disk"
  # Comme sur un poste de bureau, où udisks donne l'accès au dossier.
  sudo chmod 755 "/media/$USER"
  cleanup() { sudo umount "$disk"; rm -rf "$work"; }
fi
trap cleanup EXIT

{
  printf '\1\0'
  printf 'main: 2.0.0\ncomm: 2.0.0\n' | dd bs=48 count=1 conv=sync 2> /dev/null
  printf '00aabbccddeeff' | dd bs=24 count=1 conv=sync 2> /dev/null
  printf '\0\0\0\0' # identifiants USB
  printf '0123456789abcdefFEDCBA9876543210'
} > "$disk/.mdf"
mkdir -p "$disk/etc/library" "$disk/str"
echo "$official" > "$disk/etc/library/list"

mkdir "$work/Contes d'été"
for i in 1 2; do
  ffmpeg -nostdin -v error -f lavfi -i "sine=duration=3" "$work/Contes d'été/$i - Histoire $i.wav"
done

# Une carte presque pleine est refusée, sans laisser de trace.
dd if=/dev/zero of="$disk/filler" bs=1000000 count=20 2> /dev/null
"$flam" add "$work/Contes d'été" 2> /dev/null && { echo "carte pleine acceptée"; exit 1; }
[ -z "$(find "$disk/str" -mindepth 1 ! -name '._*')" ]
rm "$disk/filler"

# Sans --flam : la détection automatique est testée aussi.
"$flam" list | grep -qx "$official"
"$flam" add "$work/Contes d'été"
"$flam" list | grep -qF "Contes d'été *"
story=$(find "$disk/str" -mindepth 1 -maxdepth 1 ! -name '._*')
[ -z "$(find "$disk/str" "$disk/etc/library" -name '._*')" ]
[ "$(find "$story/sounds" -name '*.mp3' | wc -l)" -eq 5 ]
[ "$(find "$story/sounds" -name '*.mp3map' | wc -l)" -eq 5 ]
[ -s "$story/main.lsf" ] && [ -s "$story/script/story.lsf" ]
"$flam" add "$work/Contes d'été" 2> /dev/null && { echo "doublon accepté"; exit 1; }
"$flam" remove "Contes d'été"
[ ! -e "$story" ]
[ "$(cat "$disk/etc/library/list")" = "$official" ]

if [ "$(uname)" = Darwin ]; then
  "$flam" web "$work" > /dev/null &
  server=$!
  sleep 2
  curl -sf -H 'X-Flam: 1' -d '{}' http://localhost:3526/api/ejecter
  kill "$server"
  [ ! -d "$disk" ]
fi
echo OK
