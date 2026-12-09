# Raspberry Pi image

Builds `marquee-pi-<version>.img.xz`: Ubuntu Server 24.04 LTS for Raspberry Pi
with Marquee and everything it needs, plus a first-boot setup service. The
user guide is [`docs/raspberry-pi.md`](../docs/raspberry-pi.md).

## Build

Tagging `v*` runs `.github/workflows/pi-image.yml`, which builds on GitHub's
arm64 runner and attaches the image, its checksum and `rpi-imager.json` to the
release. To build by hand on Ubuntu or Debian (x86-64 or arm64):

```sh
sudo apt install docker.io docker-buildx xz-utils cloud-guest-utils zerofree file curl
sudo apt install qemu-user-static binfmt-support    # x86-64 hosts only
sudo image/build.sh                                  # -> image/out/marquee-pi-<version>.img.xz
```

`build.sh` does two things:

1. **Marquee for arm64** with `docker buildx` and `Dockerfile.artifacts`:
   the Rust server is cross-compiled on the build host, the web app is built
   on the host, and the Python venv (worker + plugins) is built in an arm64
   Ubuntu 24.04 container so its wheels match the image. Pass
   `--artifacts DIR` to reuse a tree from an earlier run, and set
   `MARQUEE_HUB=<registry>/library` to pull base images through Harbor or
   another cache instead of Docker Hub.
2. **The image**: downloads the Ubuntu base image pinned in `config.env`
   (checksum verified, cached in `image/.cache`), grows its root partition,
   copies in `/opt/marquee`, `rootfs/` and `boot/`, then runs `customize.sh`
   in a chroot (QEMU on x86-64) to install packages, switch to
   NetworkManager and enable `marquee-setup.service`. It finishes with smoke
   tests of every bundled runtime, so a broken build fails here and not on a
   user's Pi.

## Layout

| Path | What |
|---|---|
| `config.env` | Base image URL and SHA-256, extra space, output name |
| `Dockerfile.artifacts` | arm64 build of `/opt/marquee` |
| `build.sh`, `customize.sh` | Image assembly (host) and configuration (chroot) |
| `rootfs/opt/marquee/setup/` | Setup service (`marquee_setup.py`, Python standard library only) and its page (`portal.html`) |
| `rootfs/etc/` | systemd units, NetworkManager, captive DNS, netplan, cloud-init, Avahi |
| `boot/` | Files for the FAT partition: `marquee-config.txt`, cloud-init seed |
| `tests/` | Setup-service tests against fake `nmcli`/`iw`/`systemctl` |

## How first boot works

1. cloud-init grows the root partition and makes SSH host keys. It does
   nothing else: no users, no networking.
2. `marquee-setup.service` applies `marquee-config.txt` if filled in, then
   waits 30 s for a network (Ethernet DHCP or saved Wi-Fi).
3. **Online:** starts `marquee.target` (`marquee.service` and
   `marquee-worker.service`) and serves port 80: the first-run settings page
   until saved, then a redirect to Marquee on 8070.
4. **Offline:** scans Wi-Fi (one radio, so before the access point opens),
   opens an open `Marquee-Setup-XXXX` network on 10.42.0.1 with
   NetworkManager's shared mode, and answers every DNS name with the Pi so
   phones show the setup page.
5. After **Connect**, it saves the network as `marquee-wifi`, closes the
   access point and joins. Success starts Marquee; failure reopens the
   access point with the reason on the page.
6. It keeps watching. Offline for 90 s reopens the access point; while the
   access point is idle for 5 minutes it retries saved Wi-Fi (the Pi often
   boots faster than the router after a power cut); Ethernet appearing at
   any time closes the access point.

## Tests

```sh
python3 -m unittest discover -s image/tests -v
```
