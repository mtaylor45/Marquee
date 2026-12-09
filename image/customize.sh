#!/bin/bash
# Runs inside the image (chroot) from image/build.sh. Installs the system
# packages Marquee needs, switches networking to NetworkManager and enables
# the setup service. Marquee itself is already in /opt/marquee.
set -euxo pipefail
export DEBIAN_FRONTEND=noninteractive
# flash-kernel can't read the board model in a chroot. Its "pi" method is the
# same for every Pi (all device trees and overlays go to /boot/firmware), so
# any model will do.
export FK_MACHINE="Raspberry Pi 4 Model B"

# Nothing may start services inside the chroot.
printf '#!/bin/sh\nexit 101\n' > /usr/sbin/policy-rc.d
chmod +x /usr/sbin/policy-rc.d

# command-not-found rebuilds its database on every update; not needed here.
rm -f /etc/apt/apt.conf.d/50command-not-found
apt-get update
# Snaps make the first boot slow and Marquee doesn't use them.
apt-get -y purge snapd lxd-installer command-not-found || true
apt-get -y upgrade
apt-get -y install --no-install-recommends \
  network-manager dnsmasq-base wpasupplicant iw rfkill wireless-regdb \
  avahi-daemon libnss-mdns \
  python3 libsndfile1 ffmpeg tzdata ca-certificates libssl3t64 \
  cloud-guest-utils zram-tools
apt-get -y autoremove --purge

# --- Networking: NetworkManager instead of systemd-networkd -----------------
rm -f /etc/netplan/50-cloud-init.yaml
chmod 600 /etc/netplan/*.yaml
systemctl disable systemd-networkd.service systemd-networkd.socket \
  systemd-networkd-wait-online.service 2>/dev/null || true
systemctl mask systemd-networkd-wait-online.service
systemctl enable NetworkManager.service avahi-daemon.service

# --- Users -----------------------------------------------------------------
id marquee >/dev/null 2>&1 || useradd --system --user-group --home-dir /var/lib/marquee \
  --shell /usr/sbin/nologin marquee
usermod -aG dialout marquee   # USB DMX adapters
install -d -o marquee -g marquee /var/lib/marquee /var/lib/marquee/project /var/lib/marquee/.cache
# A console/SSH user, locked until marquee-config.txt sets SSH_PASSWORD.
id admin >/dev/null 2>&1 || useradd -m -s /bin/bash -G sudo,adm,dialout admin
passwd -l admin

# --- Marquee -----------------------------------------------------------------
chown -R root:root /opt/marquee
chmod 0755 /opt/marquee/bin/* /opt/marquee/setup/marquee_setup.py
systemctl enable marquee-setup.service
# marquee.target is started by marquee-setup once there is a network.

# SSH stays off until asked for (see marquee-config.txt).
systemctl disable ssh.service ssh.socket 2>/dev/null || true

# Compressed swap in RAM helps song analysis on 1-2 GB boards.
printf 'ALGO=zstd\nPERCENT=50\n' > /etc/default/zramswap
systemctl enable zramswap.service || true

echo marquee > /etc/hostname
sed -i '/^127\.0\.1\.1/d' /etc/hosts
sed -i '1a 127.0.1.1\tmarquee' /etc/hosts

# --- Smoke tests: fail the build, not the user's first boot ------------------
/opt/marquee/bin/marquee --help >/dev/null
/opt/marquee/bin/node --version
/opt/marquee/venv/bin/python3 -c 'import numpy, librosa, soundfile, pylutron_caseta'
/opt/marquee/venv/bin/marquee-worker --help >/dev/null
python3 -c 'import ast,sys; ast.parse(open("/opt/marquee/setup/marquee_setup.py").read())'
# Byte-compile now so the first start on the Pi is quicker.
# (pip already byte-compiled the venv.)
/opt/marquee/venv/bin/python3 -m compileall -q /opt/marquee/sdk/python \
  /opt/marquee/drivers >/dev/null || true

# --- Tidy up ------------------------------------------------------------------
rm -f /usr/sbin/policy-rc.d
apt-get clean
rm -rf /var/lib/apt/lists/* /var/cache/apt/*.bin /tmp/* /var/tmp/* /root/.cache
find /var/log -type f -exec truncate -s 0 {} +
: > /etc/machine-id
rm -f /var/lib/dbus/machine-id
rm -f /etc/ssh/ssh_host_*   # made fresh on first boot
cloud-init clean --logs || true
