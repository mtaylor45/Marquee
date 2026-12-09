#!/usr/bin/env bash
# Builds a flashable Raspberry Pi image of Marquee on Ubuntu Server LTS.
#
#   sudo image/build.sh [--artifacts DIR] [--out DIR] [--version VERSION]
#
# Output: <out>/marquee-pi-<version>.img.xz (+ .sha256 and an rpi-imager.json
# entry). Flash it with Raspberry Pi Imager ("Use custom") or balenaEtcher.
#
# Needs: root, docker with buildx, xz-utils, cloud-guest-utils (growpart),
# e2fsprogs, curl, and on non-arm64 hosts qemu-user-static with binfmt
# registered. MARQUEE_HUB=<registry>/library pulls base images through a
# cache. --artifacts skips the docker build and uses a tree made earlier
# by image/Dockerfile.artifacts.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
# shellcheck source-path=SCRIPTDIR source=config.env
source "$HERE/config.env"

ARTIFACTS=""
OUT="$HERE/out"
VERSION="$(git -C "$REPO" describe --tags --always --dirty 2>/dev/null || echo dev)"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --artifacts) ARTIFACTS="$(realpath "$2")"; shift 2 ;;
    --out)       OUT="$(realpath -m "$2")"; shift 2 ;;
    --version)   VERSION="$2"; shift 2 ;;
    -h|--help)   sed -n '2,14p' "$0"; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

log() { printf '\n\033[1;35m==> %s\033[0m\n' "$*"; }
die() { printf '\033[1;31merror:\033[0m %s\n' "$*" >&2; exit 1; }

[[ $EUID -eq 0 ]] || die "run as root (loop devices and chroot need it)"
for c in xz curl losetup partx e2fsck resize2fs growpart sha256sum chroot; do
  command -v "$c" >/dev/null || die "missing tool: $c"
done
if [[ "$(uname -m)" != "aarch64" && ! -e /proc/sys/fs/binfmt_misc/qemu-aarch64 ]]; then
  die "this host is $(uname -m); install qemu-user-static (and binfmt-support) so arm64 binaries can run in the chroot"
fi

mkdir -p "$OUT" "$HERE/.cache"
WORK="$(mktemp -d "$OUT/work.XXXX")"
ROOT="$WORK/root"
IMG="$WORK/marquee.img"
BOOT_DEV=""
ROOT_DEV=""

cleanup() {
  set +e
  for m in boot/firmware dev/pts dev proc sys run; do
    mountpoint -q "$ROOT/$m" && umount -l "$ROOT/$m"
  done
  mountpoint -q "$ROOT" && umount -l "$ROOT"
  [[ -n "$BOOT_DEV" ]] && losetup -d "$BOOT_DEV"
  [[ -n "$ROOT_DEV" ]] && losetup -d "$ROOT_DEV"
  rm -rf "$WORK"
}
trap cleanup EXIT

# 1. Marquee for arm64 --------------------------------------------------------
if [[ -z "$ARTIFACTS" ]]; then
  log "Building Marquee for arm64 (docker buildx)"
  ARTIFACTS="$WORK/artifacts"
  docker buildx build --platform linux/arm64 -f "$HERE/Dockerfile.artifacts" \
    --build-arg "HUB=${MARQUEE_HUB:-docker.io/library}" \
    --output "type=local,dest=$ARTIFACTS" "$REPO"
fi
[[ -x "$ARTIFACTS/opt/marquee/bin/marquee" ]] || die "no marquee binary in $ARTIFACTS/opt/marquee/bin"
if command -v file >/dev/null && ! file -L "$ARTIFACTS/opt/marquee/bin/marquee" | grep -q aarch64; then
  die "the marquee binary in $ARTIFACTS is not arm64"
fi

# 2. Base image ---------------------------------------------------------------
BASE="$HERE/.cache/$UBUNTU_IMAGE"
if [[ ! -f "$BASE" ]] || ! echo "$UBUNTU_SHA256  $BASE" | sha256sum -c --status; then
  log "Downloading $UBUNTU_IMAGE"
  curl -fL --retry 3 -o "$BASE.part" "$UBUNTU_URL"
  echo "$UBUNTU_SHA256  $BASE.part" | sha256sum -c - || die "checksum mismatch for $UBUNTU_IMAGE"
  mv "$BASE.part" "$BASE"
fi

log "Unpacking and growing the root partition by ${EXTRA_MB} MiB"
xz -dc -T0 "$BASE" > "$IMG"
truncate -s "+${EXTRA_MB}M" "$IMG"
growpart "$IMG" 2
# One loop device per partition, by offset: works in containers and CI
# runners where partition nodes (/dev/loopNpM) never appear.
part_loop() {
  local start sectors
  read -r start sectors < <(partx -g -o START,SECTORS -n "$1" "$IMG")
  losetup -f --show -o $((start * 512)) --sizelimit $((sectors * 512)) "$IMG"
}
BOOT_DEV="$(part_loop 1)"
ROOT_DEV="$(part_loop 2)"
e2fsck -pf "$ROOT_DEV" || [[ $? -le 1 ]]
resize2fs "$ROOT_DEV"

# 3. Mount and chroot ---------------------------------------------------------
log "Mounting"
mkdir -p "$ROOT"
mount "$ROOT_DEV" "$ROOT"
mkdir -p "$ROOT/boot/firmware"
# Without vfat in the kernel (some containers), copy the boot partition in
# and out with mtools instead.
BOOT_MTOOLS=""
export MTOOLS_SKIP_CHECK=1
if ! mount "$BOOT_DEV" "$ROOT/boot/firmware" 2>/dev/null; then
  command -v mcopy >/dev/null || die "can't mount the FAT boot partition; install mtools"
  BOOT_MTOOLS=1
  mcopy -s -p -n -i "$BOOT_DEV" '::/*' "$ROOT/boot/firmware/"
fi
mount --bind /dev "$ROOT/dev"
mount --bind /dev/pts "$ROOT/dev/pts"
mount -t proc proc "$ROOT/proc"
mount -t sysfs sys "$ROOT/sys"
mount -t tmpfs tmpfs "$ROOT/run"

log "Copying Marquee and system files"
cp -a "$ARTIFACTS/opt/marquee" "$ROOT/opt/"
cp -a "$HERE/rootfs/." "$ROOT/"
cp -a "$HERE/boot/." "$ROOT/boot/firmware/"
echo "$VERSION" > "$ROOT/opt/marquee/VERSION"

# Name resolution inside the chroot (the image's resolv.conf points at
# systemd-resolved, which is not running here).
RESOLV_BACKUP=""
if [[ -L "$ROOT/etc/resolv.conf" || -e "$ROOT/etc/resolv.conf" ]]; then
  RESOLV_BACKUP="$(readlink "$ROOT/etc/resolv.conf" || true)"
  rm -f "$ROOT/etc/resolv.conf"
fi
cp -L /etc/resolv.conf "$ROOT/etc/resolv.conf"

log "Configuring the system (chroot)"
install -m 0755 "$HERE/customize.sh" "$ROOT/tmp/customize.sh"
chroot "$ROOT" /usr/bin/env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin HOME=/root \
  LANG=C.UTF-8 DEBIAN_FRONTEND=noninteractive /bin/bash /tmp/customize.sh
rm -f "$ROOT/tmp/customize.sh"

rm -f "$ROOT/etc/resolv.conf"
if [[ -n "$RESOLV_BACKUP" ]]; then ln -s "$RESOLV_BACKUP" "$ROOT/etc/resolv.conf"; fi

# 4. Finish -------------------------------------------------------------------
log "Unmounting"
if [[ -n "$BOOT_MTOOLS" ]]; then
  mdel -i "$BOOT_DEV" '::/*' 2>/dev/null || true
  mdeltree -i "$BOOT_DEV" '::/overlays' '::/current' '::/new' 2>/dev/null || true
  mcopy -s -p -o -i "$BOOT_DEV" "$ROOT"/boot/firmware/* '::/'
  find "$ROOT/boot/firmware" -mindepth 1 -delete
else
  umount "$ROOT/boot/firmware"
fi
for m in dev/pts dev proc sys run; do umount "$ROOT/$m"; done
umount "$ROOT"
e2fsck -pf "$ROOT_DEV" || [[ $? -le 1 ]]
if command -v zerofree >/dev/null; then zerofree "$ROOT_DEV"; fi
losetup -d "$BOOT_DEV" "$ROOT_DEV"; BOOT_DEV=""; ROOT_DEV=""

NAME="${IMAGE_BASENAME}-${VERSION}"
log "Compressing $NAME.img.xz"
EXTRACT_SIZE="$(stat -c %s "$IMG")"
EXTRACT_SHA="$(sha256sum "$IMG" | cut -d' ' -f1)"
xz -T0 -6 -c "$IMG" > "$OUT/$NAME.img.xz"
( cd "$OUT" && sha256sum "$NAME.img.xz" > "$NAME.img.xz.sha256" )
DL_SIZE="$(stat -c %s "$OUT/$NAME.img.xz")"
DL_SHA="$(cut -d' ' -f1 "$OUT/$NAME.img.xz.sha256")"

# A Raspberry Pi Imager repository entry. Imager can open it with
# "rpi-imager --repo <url-of-this-file>"; set MARQUEE_IMAGE_URL to where the
# .img.xz will be downloaded from (for example a GitHub release asset).
cat > "$OUT/rpi-imager.json" <<EOF
{
  "os_list": [
    {
      "name": "Marquee light show server",
      "description": "Marquee $VERSION on Ubuntu Server 24.04 LTS. Plug in and follow the setup on your phone.",
      "url": "${MARQUEE_IMAGE_URL:-$NAME.img.xz}",
      "release_date": "$(date -u +%Y-%m-%d)",
      "extract_size": $EXTRACT_SIZE,
      "extract_sha256": "$EXTRACT_SHA",
      "image_download_size": $DL_SIZE,
      "image_download_sha256": "$DL_SHA",
      "devices": ["pi5-64bit", "pi4-64bit", "pi3-64bit"]
    }
  ]
}
EOF

log "Done: $OUT/$NAME.img.xz ($(numfmt --to=iec "$DL_SIZE"))"
