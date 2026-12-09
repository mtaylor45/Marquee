#!/usr/bin/env python3
"""Marquee appliance setup: network onboarding and first-run settings.

Runs as root on the Raspberry Pi image (marquee-setup.service). It

* waits briefly at boot for a network (Ethernet, or Wi-Fi saved earlier);
* if there is none, scans for Wi-Fi networks and opens an access point
  ("Marquee-Setup-XXXX") with a captive portal, so a phone that joins it is
  shown the setup page;
* joins the network the person picks, then starts Marquee (marquee.target);
* keeps watching: if the network goes away for a while it opens the access
  point again, and while the access point is idle it retries saved Wi-Fi
  (for example after a power cut, when the Pi boots faster than the router);
* on the home network, serves http://<name>.local/ : first-run settings until
  they are saved, then a redirect to Marquee on port 8070.

Standard library only. All system changes go through `nmcli`, `iw`,
`systemctl`, `hostnamectl` and `timedatectl`, so the whole thing can be
exercised with fake versions of those on PATH (see image/tests).
"""

from __future__ import annotations

import json
import logging
import os
import re
import shlex
import subprocess
import threading
import time
import zoneinfo
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

log = logging.getLogger("marquee-setup")

HERE = Path(__file__).resolve().parent
STATE_FILE = Path(os.environ.get("MARQUEE_SETUP_STATE", "/var/lib/marquee-setup/state.json"))
BOOT_CONFIG = Path(os.environ.get("MARQUEE_BOOT_CONFIG", "/boot/firmware/marquee-config.txt"))
ENV_FILE = Path(os.environ.get("MARQUEE_ENV_FILE", "/etc/marquee/marquee.env"))
HOSTS_FILE = Path(os.environ.get("MARQUEE_HOSTS_FILE", "/etc/hosts"))
ZONEINFO = Path(os.environ.get("MARQUEE_ZONEINFO", "/usr/share/zoneinfo"))
LISTEN = os.environ.get("MARQUEE_SETUP_LISTEN", "0.0.0.0")
PORT = int(os.environ.get("MARQUEE_SETUP_PORT", "80"))
IFACE = os.environ.get("MARQUEE_WIFI_IFACE", "wlan0")
SYS_NET = Path(os.environ.get("MARQUEE_SYS_NET", "/sys/class/net"))

APP_PORT = 8070
AP_CON = "marquee-setup-ap"
WIFI_CON = "marquee-wifi"
AP_ADDR = "10.42.0.1"

# Timings, in seconds (overridable so tests run quickly).
BOOT_WAIT = float(os.environ.get("MARQUEE_BOOT_WAIT", "30"))
OFFLINE_GRACE = float(os.environ.get("MARQUEE_OFFLINE_GRACE", "90"))
AP_IDLE_RETRY = float(os.environ.get("MARQUEE_AP_IDLE_RETRY", "300"))
RETRY_WAIT = float(os.environ.get("MARQUEE_RETRY_WAIT", "45"))
CONNECT_WAIT = float(os.environ.get("MARQUEE_CONNECT_WAIT", "45"))
TICK = float(os.environ.get("MARQUEE_TICK", "3"))
HANDOFF_DELAY = float(os.environ.get("MARQUEE_HANDOFF_DELAY", "3"))

HOSTNAME_RE = re.compile(r"^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$")
COUNTRY_RE = re.compile(r"^[A-Z]{2}$")


# --------------------------------------------------------------------------
# Small helpers
# --------------------------------------------------------------------------

def run(args: list[str], timeout: float = 30, secret: bool = False) -> tuple[int, str]:
    """Run a command; return (exit code, stdout+stderr). Never raises."""
    shown = args[0] + " …" if secret else shlex.join(args)
    try:
        p = subprocess.run(args, capture_output=True, text=True, timeout=timeout)
    except FileNotFoundError:
        log.warning("missing command: %s", args[0])
        return 127, ""
    except subprocess.TimeoutExpired:
        log.warning("timed out: %s", shown)
        return 124, ""
    out = (p.stdout or "") + (p.stderr or "")
    if p.returncode != 0:
        log.info("%s -> %s %s", shown, p.returncode, out.strip()[:300])
    return p.returncode, out


def split_terse(line: str) -> list[str]:
    """Split one line of `nmcli -t` output: ':' separates, '\\' escapes."""
    fields, cur, esc = [], [], False
    for ch in line:
        if esc:
            cur.append(ch)
            esc = False
        elif ch == "\\":
            esc = True
        elif ch == ":":
            fields.append("".join(cur))
            cur = []
        else:
            cur.append(ch)
    fields.append("".join(cur))
    return fields


def slug_hostname(name: str) -> str:
    s = re.sub(r"[^a-z0-9-]+", "-", name.strip().lower()).strip("-")
    return re.sub(r"-{2,}", "-", s)[:63].strip("-")


def parse_kv_file(text: str) -> dict[str, str]:
    out: dict[str, str] = {}
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        k, v = line.split("=", 1)
        v = v.strip()
        if len(v) >= 2 and v[0] == v[-1] and v[0] in "\"'":
            v = v[1:-1]
        out[k.strip().upper()] = v
    return out


def load_countries() -> dict[str, str]:
    names: dict[str, str] = {}
    try:
        for line in (ZONEINFO / "iso3166.tab").read_text(encoding="utf-8").splitlines():
            if line and not line.startswith("#") and "\t" in line:
                code, name = line.split("\t", 1)
                names[code.strip()] = name.strip()
    except OSError:
        pass
    return names or {"US": "United States", "GB": "Britain (UK)", "CA": "Canada"}


def load_zone_countries() -> dict[str, str]:
    """Time zone -> its (first) country code, from zone1970.tab / zone.tab."""
    zones: dict[str, str] = {}
    for tab in ("zone.tab", "zone1970.tab"):
        try:
            for line in (ZONEINFO / tab).read_text(encoding="utf-8").splitlines():
                if line.startswith("#"):
                    continue
                parts = line.split("\t")
                if len(parts) >= 3:
                    zones.setdefault(parts[2], parts[0].split(",")[0])
        except OSError:
            pass
    return zones


def list_timezones() -> list[str]:
    try:
        zones = zoneinfo.available_timezones()
    except Exception:  # pragma: no cover - tzdata missing
        zones = set()
    keep = [z for z in zones if "/" in z and not z.startswith(("Etc/", "SystemV/", "posix/", "right/"))]
    return sorted(keep) + ["UTC"]


# --------------------------------------------------------------------------
# Persistent state
# --------------------------------------------------------------------------

DEFAULT_STATE = {
    "hostname": "marquee",
    "timezone": "",
    "country": "US",
    "configured": False,   # first-run settings saved
    "wifi_ssid": "",
    "last_error": "",
    "ap_password": "",     # optional WPA2 passphrase for the setup network
}


class State:
    def __init__(self, path: Path):
        self.path = path
        self.lock = threading.Lock()
        self.data = dict(DEFAULT_STATE)
        try:
            self.data.update(json.loads(path.read_text()))
        except (OSError, ValueError):
            pass

    def get(self, key: str):
        with self.lock:
            return self.data.get(key)

    def update(self, **changes) -> None:
        with self.lock:
            self.data.update(changes)
            self.path.parent.mkdir(parents=True, exist_ok=True)
            tmp = self.path.with_suffix(".tmp")
            tmp.write_text(json.dumps(self.data, indent=2))
            os.chmod(tmp, 0o600)
            tmp.replace(self.path)

    def snapshot(self) -> dict:
        with self.lock:
            return dict(self.data)


# --------------------------------------------------------------------------
# The controller
# --------------------------------------------------------------------------

class Controller:
    """Owns the network state machine: starting -> online | ap -> connecting."""

    def __init__(self, state: State):
        self.state = state
        self.lock = threading.RLock()
        self.mode = "starting"
        self.networks: list[dict] = []
        self.scanned_at = 0.0
        self.last_online = 0.0
        self.ap_started = 0.0
        self.last_client = 0.0
        self.app_started = False
        self.online_kind = ""
        self.online_ip = ""
        self.countries = load_countries()
        self.zone_countries = load_zone_countries()
        self.timezones = list_timezones()

    # ---- facts about the network -------------------------------------

    def has_wifi(self) -> bool:
        return (SYS_NET / IFACE).exists()

    def connectivity(self) -> tuple[bool, str, str]:
        """(online, 'ethernet'|'wifi', ip) for any connection but our AP."""
        rc, out = run(["nmcli", "-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"])
        if rc != 0:
            return False, "", ""
        best: tuple[bool, str, str] = (False, "", "")
        for line in out.splitlines():
            f = split_terse(line)
            if len(f) < 4:
                continue
            dev, typ, st, con = f[:4]
            if typ not in ("ethernet", "wifi") or not st.startswith("connected") or con == AP_CON:
                continue
            rc2, ip_out = run(["nmcli", "-g", "IP4.ADDRESS", "device", "show", dev])
            ip = ip_out.strip().split("|")[0].split("/")[0].strip() if rc2 == 0 else ""
            if ip:
                found = (True, typ, ip)
                if typ == "ethernet":
                    return found
                best = found
        return best

    def ap_clients(self) -> int:
        rc, out = run(["iw", "dev", IFACE, "station", "dump"])
        return sum(1 for line in out.splitlines() if line.startswith("Station")) if rc == 0 else 0

    def saved_wifi(self) -> list[str]:
        rc, out = run(["nmcli", "-t", "-f", "NAME,TYPE", "connection", "show"])
        names = []
        for line in out.splitlines() if rc == 0 else []:
            f = split_terse(line)
            if len(f) >= 2 and f[1] == "802-11-wireless" and f[0] != AP_CON:
                names.append(f[0])
        return names

    def scan(self, rescan: bool = True) -> list[dict]:
        rc, out = run(["nmcli", "-t", "-f", "SSID,SIGNAL,SECURITY", "device", "wifi", "list",
                       "ifname", IFACE, "--rescan", "yes" if rescan else "no"], timeout=40)
        if rc != 0:
            return self.networks
        seen: dict[str, dict] = {}
        for line in out.splitlines():
            f = split_terse(line)
            if len(f) < 3 or not f[0].strip():
                continue
            ssid, sec = f[0], f[2].strip()
            try:
                sig = int(f[1])
            except ValueError:
                sig = 0
            if ssid.startswith("Marquee-Setup-"):
                continue
            if ssid not in seen or sig > seen[ssid]["signal"]:
                seen[ssid] = {"ssid": ssid, "signal": sig,
                              "secure": sec not in ("", "--"), "security": sec}
        nets = sorted(seen.values(), key=lambda n: -n["signal"])
        if nets or not self.networks:
            self.networks = nets
            self.scanned_at = time.time()
        return self.networks

    # ---- actions -----------------------------------------------------

    def ap_ssid(self) -> str:
        try:
            mac = (SYS_NET / IFACE / "address").read_text().strip().replace(":", "")
        except OSError:
            mac = "0000"
        return f"Marquee-Setup-{mac[-4:].upper()}"

    def start_ap(self) -> None:
        with self.lock:
            if not self.has_wifi():
                self.mode = "offline"
                return
            log.info("opening the setup network")
            run(["rfkill", "unblock", "wifi"])
            run(["nmcli", "radio", "wifi", "on"])
            self.scan(rescan=True)  # one radio: scan before it becomes an AP
            run(["nmcli", "connection", "delete", AP_CON])
            args = ["nmcli", "connection", "add", "type", "wifi", "ifname", IFACE,
                    "con-name", AP_CON, "autoconnect", "no", "ssid", self.ap_ssid(),
                    "802-11-wireless.mode", "ap", "802-11-wireless.band", "bg",
                    "802-11-wireless.channel", "6",
                    "ipv4.method", "shared", "ipv4.addresses", f"{AP_ADDR}/24",
                    "ipv6.method", "disabled"]
            pw = self.state.get("ap_password") or ""
            if len(pw) >= 8:
                args += ["wifi-sec.key-mgmt", "wpa-psk", "wifi-sec.psk", pw]
            run(args, secret=bool(pw))
            rc, _ = run(["nmcli", "connection", "up", AP_CON], timeout=40)
            self.mode = "ap"
            self.ap_started = self.last_client = time.time()
            if rc != 0:
                log.warning("the setup network did not come up; will retry")
                self.ap_started = 0.0

    def stop_ap(self) -> None:
        run(["nmcli", "connection", "down", AP_CON], timeout=20)

    def ensure_app(self) -> None:
        if not self.app_started:
            log.info("starting Marquee")
            rc, _ = run(["systemctl", "start", "--no-block", "marquee.target"])
            self.app_started = rc == 0

    def wait_online(self, seconds: float) -> bool:
        end = time.time() + seconds
        while time.time() < end:
            on, kind, ip = self.connectivity()
            if on:
                self.online_kind, self.online_ip = kind, ip
                return True
            time.sleep(min(2.0, max(0.05, TICK)))
        return False

    def add_wifi(self, ssid: str, password: str, hidden: bool, security: str = "") -> None:
        """Save a Wi-Fi network as our single managed connection."""
        run(["nmcli", "connection", "delete", WIFI_CON])
        args = ["nmcli", "connection", "add", "type", "wifi", "ifname", IFACE,
                "con-name", WIFI_CON, "ssid", ssid, "connection.autoconnect", "yes",
                "connection.autoconnect-priority", "10"]
        if hidden:
            args += ["802-11-wireless.hidden", "yes"]
        if password:
            mgmt = "sae" if ("WPA3" in security and "WPA2" not in security) else "wpa-psk"
            args += ["wifi-sec.key-mgmt", mgmt, "wifi-sec.psk", password]
        run(args, secret=bool(password))

    def connect(self, ssid: str, password: str, hidden: bool) -> bool:
        """Leave the setup network and join `ssid`. Reopens the AP on failure."""
        with self.lock:
            self.mode = "connecting"
            security = next((n["security"] for n in self.networks if n["ssid"] == ssid), "")
            self.add_wifi(ssid, password, hidden, security)
            self.stop_ap()
            log.info("joining %r", ssid)
            rc, _ = run(["nmcli", "--wait", str(int(CONNECT_WAIT)), "connection", "up", WIFI_CON],
                        timeout=CONNECT_WAIT + 10)
            if rc == 0 and self.wait_online(20):
                self.state.update(wifi_ssid=ssid, last_error="", configured=True)
                self.mode = "online"
                self.last_online = time.time()
                self.ensure_app()
                log.info("online via Wi-Fi at %s", self.online_ip)
                return True
            log.warning("could not join %r", ssid)
            run(["nmcli", "connection", "delete", WIFI_CON])
            self.state.update(last_error=(
                f"Marquee couldn't join “{ssid}”. Check the password and that the "
                "network is 2.4 or 5 GHz Wi-Fi in range of the Pi, then try again."))
            if self.wait_online(3):  # still reachable over Ethernet
                self.mode = "online"
            else:
                self.start_ap()
            return False

    def forget_wifi(self) -> None:
        for name in self.saved_wifi():
            run(["nmcli", "connection", "delete", name])
        self.state.update(wifi_ssid="")

    # ---- settings ----------------------------------------------------

    def apply_hostname(self, name: str) -> str:
        name = slug_hostname(name) or "marquee"
        if not HOSTNAME_RE.match(name):
            raise ValueError("Use letters, numbers and dashes for the name.")
        run(["hostnamectl", "set-hostname", name])
        try:
            lines = HOSTS_FILE.read_text().splitlines()
            lines = [ln for ln in lines if not ln.startswith("127.0.1.1")]
            lines.insert(1 if lines else 0, f"127.0.1.1\t{name}")
            HOSTS_FILE.write_text("\n".join(lines) + "\n")
        except OSError as e:
            log.warning("could not update %s: %s", HOSTS_FILE, e)
        self.state.update(hostname=name)
        return name

    def apply_timezone(self, tz: str) -> None:
        if tz not in self.timezones:
            raise ValueError("Pick a time zone from the list.")
        run(["timedatectl", "set-timezone", tz])
        self.state.update(timezone=tz)
        if self.app_started:
            run(["systemctl", "try-restart", "--no-block", "marquee.service"])

    def apply_country(self, cc: str | None = None) -> None:
        cc = (cc or self.state.get("country") or "US").upper()
        if not COUNTRY_RE.match(cc):
            raise ValueError("Pick a country from the list.")
        run(["iw", "reg", "set", cc])
        self.state.update(country=cc)

    def apply_boot_config(self) -> None:
        """Settings written to marquee-config.txt on the card before first boot."""
        try:
            text = BOOT_CONFIG.read_text(encoding="utf-8-sig")
        except OSError:
            return
        cfg = parse_kv_file(text)
        if not any(cfg.values()):
            return
        log.info("applying %s", BOOT_CONFIG)
        try:
            if cfg.get("WIFI_COUNTRY"):
                self.apply_country(cfg["WIFI_COUNTRY"])
            if cfg.get("HOSTNAME"):
                self.apply_hostname(cfg["HOSTNAME"])
            if cfg.get("TIMEZONE"):
                self.apply_timezone(cfg["TIMEZONE"])
                if not cfg.get("WIFI_COUNTRY"):
                    self.apply_country(self.zone_countries.get(cfg["TIMEZONE"]))
        except ValueError as e:
            log.warning("marquee-config.txt: %s", e)
        if cfg.get("SETUP_PASSWORD"):
            self.state.update(ap_password=cfg["SETUP_PASSWORD"])
        if cfg.get("WIFI_SSID"):
            hidden = cfg.get("WIFI_HIDDEN", "").lower() in ("1", "yes", "true")
            self.add_wifi(cfg["WIFI_SSID"], cfg.get("WIFI_PASSWORD", ""), hidden)
            self.state.update(wifi_ssid=cfg["WIFI_SSID"])
        if cfg.get("HOSTNAME") and cfg.get("TIMEZONE"):
            self.state.update(configured=True)
        if cfg.get("MARQUEE_TOKEN"):
            ENV_FILE.parent.mkdir(parents=True, exist_ok=True)
            ENV_FILE.write_text(f"MARQUEE_TOKEN={cfg['MARQUEE_TOKEN']}\n")
            os.chmod(ENV_FILE, 0o600)
        if cfg.get("SSH_PASSWORD"):
            p = subprocess.run(["chpasswd"], input=f"admin:{cfg['SSH_PASSWORD']}\n",
                               text=True, capture_output=True)
            if p.returncode == 0:
                run(["usermod", "--unlock", "admin"])
                run(["ssh-keygen", "-A"])
                run(["systemctl", "enable", "--now", "ssh.socket"])
        # Don't leave secrets lying around on a partition any computer can read.
        scrubbed = []
        for raw in text.splitlines():
            key = raw.split("=", 1)[0].strip().upper()
            if key in ("WIFI_PASSWORD", "SSH_PASSWORD", "SETUP_PASSWORD", "MARQUEE_TOKEN") \
                    and "=" in raw and raw.split("=", 1)[1].strip():
                scrubbed.append(f"{raw.split('=', 1)[0]}=   # (applied and removed)")
            else:
                scrubbed.append(raw)
        try:
            BOOT_CONFIG.write_text("\n".join(scrubbed) + "\n", encoding="utf-8")
        except OSError as e:
            log.warning("could not scrub %s: %s", BOOT_CONFIG, e)

    # ---- main loop ---------------------------------------------------

    def start(self) -> None:
        self.apply_boot_config()
        self.apply_country()
        run(["rfkill", "unblock", "wifi"])
        if self.wait_online(BOOT_WAIT):
            log.info("online via %s at %s", self.online_kind, self.online_ip)
        while True:
            try:
                self.tick()
            except Exception:  # keep the appliance alive whatever happens
                log.exception("tick failed")
            time.sleep(TICK)

    def tick(self) -> None:
        with self.lock:
            if self.mode == "connecting":
                return
            now = time.time()
            on, kind, ip = self.connectivity()
            if on:
                self.last_online = now
                self.online_kind, self.online_ip = kind, ip
                if self.mode == "ap":
                    log.info("network appeared on %s; closing the setup network", kind)
                    self.stop_ap()
                self.mode = "online"
                self.ensure_app()
                return
            if not self.has_wifi():
                self.mode = "offline"   # wait for Ethernet
                return
            if self.mode == "ap":
                if self.ap_started == 0.0:  # the AP failed to come up last time
                    self.start_ap()
                    return
                if self.ap_clients():
                    self.last_client = now
                idle_since = max(self.ap_started, self.last_client)
                if self.saved_wifi() and now - idle_since > AP_IDLE_RETRY:
                    log.info("setup network idle; retrying saved Wi-Fi")
                    self.stop_ap()
                    if self.wait_online(RETRY_WAIT):
                        return  # next tick switches to online
                    self.start_ap()
                return
            if self.mode in ("starting", "offline") or now - self.last_online > OFFLINE_GRACE:
                self.start_ap()

    # ---- what the page needs ------------------------------------------

    def status(self) -> dict:
        s = self.state.snapshot()
        return {
            "mode": self.mode,
            "hostname": s["hostname"],
            "timezone": s["timezone"],
            "country": s["country"],
            "configured": s["configured"],
            "wifi_ssid": s["wifi_ssid"],
            "last_error": s["last_error"],
            "networks": self.networks,
            "online_kind": self.online_kind,
            "online_ip": self.online_ip,
            "app_port": APP_PORT,
            "version": read_version(),
        }


def read_version() -> str:
    try:
        return (HERE.parent / "VERSION").read_text().strip()
    except OSError:
        return "dev"


# --------------------------------------------------------------------------
# HTTP
# --------------------------------------------------------------------------

PAGE = (HERE / "portal.html").read_text(encoding="utf-8") if (HERE / "portal.html").exists() else ""


class Handler(BaseHTTPRequestHandler):
    ctl: Controller  # set on the class by serve()
    server_version = "MarqueeSetup"

    def log_message(self, fmt, *args):  # quiet: only errors go to the journal
        pass

    # ---- plumbing

    def send(self, code: int, body: bytes, ctype: str, headers: dict | None = None) -> None:
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        for k, v in (headers or {}).items():
            self.send_header(k, v)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def send_json(self, obj, code: int = 200) -> None:
        self.send(code, json.dumps(obj).encode(), "application/json")

    def redirect(self, url: str) -> None:
        self.send(302, b"", "text/plain", {"Location": url})

    def host(self) -> str:
        return (self.headers.get("Host") or "").split(":")[0].lower()

    def ours(self) -> bool:
        """Is the request addressed to this box (not a captive-portal probe)?"""
        h = self.host()
        name = (self.ctl.state.get("hostname") or "marquee").lower()
        return h in ("", AP_ADDR, "localhost", "127.0.0.1", name, f"{name}.local") \
            or h == self.ctl.online_ip or h == self.server.server_address[0]

    # ---- routes

    def do_HEAD(self):
        self.do_GET()

    def do_GET(self):
        path = urlsplit(self.path).path
        ctl = self.ctl
        in_setup = ctl.mode in ("ap", "connecting")
        if in_setup and not self.ours():
            # Phones probe a known URL to detect captive portals; anything
            # but the expected answer makes them show this page.
            return self.redirect(f"http://{AP_ADDR}/")
        if path == "/api/status":
            return self.send_json(ctl.status())
        if path == "/api/options":
            return self.send_json({"timezones": ctl.timezones,
                                   "countries": ctl.countries,
                                   "zone_countries": ctl.zone_countries})
        if path in ("/", "/index.html"):
            if not in_setup and ctl.state.get("configured"):
                return self.redirect(f"http://{self.headers.get('Host', '').split(':')[0] or ctl.online_ip}:{APP_PORT}/")
            return self.page()
        if path == "/setup":
            return self.page()
        if path == "/favicon.ico":
            return self.send(204, b"", "image/x-icon")
        return self.redirect("/")

    def page(self):
        self.send(200, PAGE.encode(), "text/html; charset=utf-8")

    def do_POST(self):
        ctl = self.ctl
        path = urlsplit(self.path).path
        # JSON only, and from our own page: a plain cross-site form post
        # can't set this content type, so other websites can't drive this.
        origin = self.headers.get("Origin")
        if "application/json" not in (self.headers.get("Content-Type") or "") or \
                (origin and urlsplit(origin).hostname not in (self.host(), None)):
            return self.send_json({"error": "Not allowed."}, 403)
        try:
            n = min(int(self.headers.get("Content-Length") or 0), 64 * 1024)
            body = json.loads(self.rfile.read(n) or b"{}")
            if not isinstance(body, dict):
                raise ValueError
        except ValueError:
            return self.send_json({"error": "Bad request."}, 400)

        if path == "/api/rescan":
            # While the setup network is up the radio may not scan; the list
            # from just before it opened is returned in that case.
            ctl.scan(rescan=True)
            return self.send_json({"networks": ctl.networks})

        if path == "/api/settings":
            try:
                self.apply_settings(body)
            except ValueError as e:
                return self.send_json({"error": str(e)}, 400)
            ssid = (body.get("ssid") or "").strip()
            name = ctl.state.get("hostname")
            if ssid:
                password = body.get("password") or ""
                if password and not 8 <= len(password) <= 63:
                    return self.send_json({"error": "Wi-Fi passwords are 8 to 63 characters."}, 400)
                ctl.state.update(last_error="")
                threading.Thread(target=self.handoff, args=(ssid, password, bool(body.get("hidden"))),
                                 daemon=True).start()
                return self.send_json({"ok": True, "connecting": True, "hostname": name,
                                       "url": f"http://{name}.local"})
            ctl.state.update(configured=True)
            return self.send_json({"ok": True, "hostname": name,
                                   "url": f"http://{self.host() or name + '.local'}:{APP_PORT}/"})

        if path == "/api/forget-wifi":
            ctl.forget_wifi()
            threading.Thread(target=ctl.tick, daemon=True).start()
            return self.send_json({"ok": True})

        return self.send_json({"error": "Not found."}, 404)

    def apply_settings(self, body: dict) -> None:
        ctl = self.ctl
        if body.get("hostname"):
            ctl.apply_hostname(str(body["hostname"]))
        if body.get("timezone"):
            ctl.apply_timezone(str(body["timezone"]))
        cc = body.get("country") or ctl.zone_countries.get(body.get("timezone") or "")
        if cc:
            ctl.apply_country(str(cc))

    def handoff(self, ssid: str, password: str, hidden: bool) -> None:
        time.sleep(HANDOFF_DELAY)  # let the reply reach the phone first
        self.ctl.connect(ssid, password, hidden)


def serve(ctl: Controller) -> ThreadingHTTPServer:
    Handler.ctl = ctl
    httpd = ThreadingHTTPServer((LISTEN, PORT), Handler)
    httpd.daemon_threads = True
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    return httpd


def main() -> None:
    logging.basicConfig(level=os.environ.get("LOG_LEVEL", "INFO"),
                        format="%(levelname)s %(message)s")
    ctl = Controller(State(STATE_FILE))
    httpd = serve(ctl)
    log.info("setup page on port %s", httpd.server_address[1])
    ctl.start()


if __name__ == "__main__":
    main()
