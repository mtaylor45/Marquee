# Marquee on a Raspberry Pi

The easiest way to run Marquee: write one file to a micro SD card, put it in a
Raspberry Pi, plug it in. No Linux, Docker or networking knowledge needed.

## What you need

* A **Raspberry Pi 5 or 4** (2 GB of memory or more). A Pi 3B+ works for
  shows but is slow at turning songs into sequences.
* A **micro SD card**, 8 GB or larger (16 GB or more if you keep music on it).
* The Pi's **power supply**.
* A phone or laptop with Wi-Fi.

## 1. Write the card

1. Download `marquee-pi-<version>.img.xz` from the
   [latest release](https://github.com/mtaylor45/Marquee/releases/latest).
   Don't unzip it.
2. Open **Raspberry Pi Imager** (or **balenaEtcher**).
   * Imager: *Choose Device* → your Pi, *Choose OS* → scroll down to
     **Use custom** → pick the file, *Choose Storage* → your card, *Next*.
     When it asks about **OS customisation, choose No**. Marquee has its own
     setup.
   * Etcher: *Flash from file* → pick the file → *Select target* → your
     card → *Flash!*
3. Put the card in the Pi.

## 2. Turn it on

**With an Ethernet cable** to your router: plug it in, power on, wait about
three minutes (the first start takes longest), then open
**http://marquee.local** on a phone or computer on the same network. Check the
name and time zone, tap **Save and open Marquee**, and you're in.

**With Wi-Fi:** power on and wait about three minutes. Then:

1. On your phone, open Wi-Fi settings and join **Marquee-Setup-XXXX**.
2. A setup page opens by itself. (If it doesn't, open a browser and go to
   **http://10.42.0.1**.)
3. Pick your home Wi-Fi, type its password, give Marquee a name and check the
   time zone. Tap **Connect**.
4. Your phone drops off the setup network. Rejoin your home Wi-Fi and open
   **http://marquee.local** (or the name you chose, plus `.local`).

Marquee starts by itself from then on, including after a power cut.

Then follow [Create your first show](../README.md#create-your-first-show).

## If something goes wrong

| What you see | What to do |
|---|---|
| No **Marquee-Setup** network after 5 minutes | Check the Pi's power light and that the card is fully in. The first start can take a while on slow cards. |
| **Marquee-Setup** comes back after you tapped Connect | Marquee couldn't join your network. Join Marquee-Setup again; the page says why. Usually the password was mistyped. |
| **marquee.local** doesn't open | Some Android phones and older Windows PCs don't support `.local` names. Find **marquee** in your router's app or device list and open `http://<its address>:8070`. |
| You changed your Wi-Fi name or password | Marquee notices it can't connect and opens **Marquee-Setup** again after about two minutes. |
| You moved house | Same: power on and look for **Marquee-Setup**. |

To change the name, time zone or Wi-Fi later, open **http://marquee.local/setup**.

## Setting it up without a phone

The card shows up as a drive called **system-boot** on your computer after
flashing. Open `marquee-config.txt` on it and fill in your Wi-Fi name,
password, country, a name and a time zone. Marquee uses them on first start
and erases the passwords from the file afterwards. The same file can turn on
SSH for the `admin` user and set `MARQUEE_TOKEN`.

## What's on the card

* Ubuntu Server 24.04 LTS (64-bit), with security updates installed
  automatically.
* Marquee in `/opt/marquee`: the show server, the web app, the bundled
  plugins, Node 22, and a Python environment with the song-analysis worker
  (`[audio]` extras) and `pylutron-caseta`.
* Your project in `/var/lib/marquee/project`. Back it up before reflashing.
* `marquee-setup.service`: the setup page and network watcher. It starts
  `marquee.target` (the server and the worker) once the Pi is on a network.
* NetworkManager for Ethernet and Wi-Fi, Wi-Fi power saving off (it adds
  jitter that shows as lights landing off the beat), and Avahi for
  `marquee.local`.
* SSH is off unless turned on in `marquee-config.txt`.

## Building the image

See [`image/README.md`](../image/README.md).
