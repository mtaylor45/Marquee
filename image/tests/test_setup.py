"""End-to-end tests for the Pi setup service, with fake nmcli/iw/systemctl.

    python3 -m unittest discover -s image/tests -v

Each test starts marquee_setup.py as a real process on a free port, with the
fakes in tests/fakebin first on PATH and short timings.
"""
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
import unittest
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
SETUP = HERE.parent / "rootfs/opt/marquee/setup/marquee_setup.py"
sys.path.insert(0, str(SETUP.parent))
import marquee_setup  # noqa: E402  (pure helpers only)

SCAN = [["Home Net", 72, "WPA2"], ["Café: Guest", 40, ""], ["Neighbour", 20, "WPA2 WPA3"],
        ["Home Net", 30, "WPA2"], ["", 50, "WPA2"]]


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a, **k):
        return None


OPENER = urllib.request.build_opener(NoRedirect)


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class Box:
    """One running setup service against a fake world."""

    def __init__(self, world: dict, boot_config: str = ""):
        self.dir = Path(tempfile.mkdtemp())
        self.world = self.dir / "world.json"
        base = {"eth": False, "ap_up": False, "wifi_up": "", "cons": {}, "scan": SCAN,
                "good": {"Home Net": "correct horse"}, "clients": 0}
        base.update(world)
        self.world.write_text(json.dumps(base))
        (self.dir / "net/wlan0").mkdir(parents=True)
        (self.dir / "net/wlan0/address").write_text("dc:a6:32:12:ab:cd\n")
        (self.dir / "hosts").write_text("127.0.0.1\tlocalhost\n127.0.1.1\tmarquee\n")
        if boot_config:
            (self.dir / "marquee-config.txt").write_text(boot_config)
        self.port = free_port()
        env = dict(os.environ,
                   PATH=f"{HERE / 'fakebin'}:{os.environ['PATH']}",
                   FAKE_WORLD=str(self.world),
                   MARQUEE_SETUP_STATE=str(self.dir / "state/state.json"),
                   MARQUEE_BOOT_CONFIG=str(self.dir / "marquee-config.txt"),
                   MARQUEE_ENV_FILE=str(self.dir / "marquee.env"),
                   MARQUEE_HOSTS_FILE=str(self.dir / "hosts"),
                   MARQUEE_SYS_NET=str(self.dir / "net"),
                   MARQUEE_SETUP_LISTEN="127.0.0.1",
                   MARQUEE_SETUP_PORT=str(self.port),
                   MARQUEE_BOOT_WAIT="0.5", MARQUEE_OFFLINE_GRACE="1",
                   MARQUEE_AP_IDLE_RETRY="1.5", MARQUEE_RETRY_WAIT="0.6",
                   MARQUEE_CONNECT_WAIT="1", MARQUEE_TICK="0.1",
                   MARQUEE_HANDOFF_DELAY="0.1", LOG_LEVEL="WARNING")
        self.proc = subprocess.Popen([sys.executable, str(SETUP)], env=env,
                                     stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        self.wait_for(lambda: self.get("/api/status")[0] == 200)

    def close(self):
        self.proc.kill()
        self.proc.wait()
        self.proc.stdout.close()

    def w(self) -> dict:
        return json.loads(self.world.read_text())

    def set_world(self, **kv):
        w = self.w()
        w.update(kv)
        self.world.write_text(json.dumps(w))

    def calls(self) -> list:
        p = self.world.with_suffix(".json.calls")
        return [json.loads(x) for x in p.read_text().splitlines()] if p.exists() else []

    def req(self, path, body=None, host=None, ctype="application/json"):
        data = None if body is None else (body if isinstance(body, bytes) else json.dumps(body).encode())
        r = urllib.request.Request(f"http://127.0.0.1:{self.port}{path}", data=data)
        if data is not None:
            r.add_header("Content-Type", ctype)
        if host:
            r.add_header("Host", host)
        try:
            with OPENER.open(r, timeout=5) as resp:
                return resp.status, resp.headers, resp.read()
        except urllib.error.HTTPError as e:
            return e.code, e.headers, e.read()
        except OSError:
            return 0, {}, b""

    def get(self, path, host=None):
        return self.req(path, host=host)

    def status(self):
        return json.loads(self.get("/api/status")[2])

    def wait_for(self, cond, timeout=8.0):
        end = time.time() + timeout
        while time.time() < end:
            try:
                if cond():
                    return
            except Exception:
                pass
            time.sleep(0.05)
        out = self.proc.stdout.read1(65536).decode() if self.proc.poll() is not None else ""
        raise AssertionError(f"timed out; world={self.w()} output={out}")


class Helpers(unittest.TestCase):
    def test_split_terse(self):
        self.assertEqual(marquee_setup.split_terse(r"Caf\:e:72:WPA2"), ["Caf:e", "72", "WPA2"])
        self.assertEqual(marquee_setup.split_terse(r"a\\b::"), ["a\\b", "", ""])

    def test_slug(self):
        self.assertEqual(marquee_setup.slug_hostname("  Front Yard Lights! "), "front-yard-lights")
        self.assertEqual(marquee_setup.slug_hostname("---"), "")

    def test_kv(self):
        cfg = marquee_setup.parse_kv_file('# x\nWIFI_SSID="My Net"\nwifi_password=a=b\nBAD\n')
        self.assertEqual(cfg, {"WIFI_SSID": "My Net", "WIFI_PASSWORD": "a=b"})


class Flows(unittest.TestCase):
    def tearDown(self):
        self.box.close()

    def test_ethernet_starts_marquee_and_first_run_settings(self):
        self.box = b = Box({"eth": True})
        b.wait_for(lambda: b.status()["mode"] == "online")
        b.wait_for(lambda: "marquee.target" in b.w().get("started", []))
        self.assertFalse(b.w()["ap_up"])
        st = b.status()
        self.assertEqual((st["online_kind"], st["online_ip"]), ("ethernet", "192.168.1.50"))
        # Not configured yet: the page, not a redirect.
        code, _, body = b.get("/", host="marquee.local")
        self.assertEqual(code, 200)
        self.assertIn(b"Marquee", body)
        code, _, body = b.req("/api/settings", {"hostname": "Front Yard", "timezone": "Europe/London"})
        self.assertEqual(code, 200, body)
        st = b.status()
        self.assertEqual((st["hostname"], st["timezone"], st["country"], st["configured"]),
                         ("front-yard", "Europe/London", "GB", True))
        self.assertIn("127.0.1.1\tfront-yard", (b.dir / "hosts").read_text())
        self.assertIn(["iw", "reg", "set", "GB"], b.calls())
        code, hdr, _ = b.get("/", host="front-yard.local")
        self.assertEqual(code, 302)
        self.assertEqual(hdr["Location"], "http://front-yard.local:8070/")

    def test_no_network_opens_setup_network_with_captive_portal(self):
        self.box = b = Box({})
        b.wait_for(lambda: b.w()["ap_up"])
        ap = b.w()["cons"]["marquee-setup-ap"]
        self.assertEqual(ap["ssid"], "Marquee-Setup-ABCD")
        self.assertEqual(ap["802-11-wireless.mode"], "ap")
        self.assertNotIn("wifi-sec.psk", ap)
        st = b.status()
        self.assertEqual(st["mode"], "ap")
        self.assertEqual([n["ssid"] for n in st["networks"]], ["Home Net", "Café: Guest", "Neighbour"])
        self.assertEqual(st["networks"][0]["signal"], 72)
        self.assertFalse(st["networks"][1]["secure"])
        # Captive-portal probes from phones are sent to the setup page.
        for host, path in [("connectivitycheck.gstatic.com", "/generate_204"),
                           ("captive.apple.com", "/hotspot-detect.html")]:
            code, hdr, _ = b.get(path, host=host)
            self.assertEqual((code, hdr["Location"]), (302, "http://10.42.0.1/"))
        code, _, body = b.get("/", host="10.42.0.1")
        self.assertEqual(code, 200)
        self.assertIn(b"Choose your Wi-Fi", body)
        self.assertNotIn("marquee.target", b.w().get("started", []))

    def test_join_wifi_then_marquee_starts(self):
        self.box = b = Box({})
        b.wait_for(lambda: b.w()["ap_up"])
        code, _, body = b.req("/api/settings", {"hostname": "marquee", "timezone": "America/New_York",
                                                "ssid": "Home Net", "password": "correct horse"},
                              host="10.42.0.1")
        self.assertEqual(code, 200, body)
        self.assertEqual(json.loads(body)["url"], "http://marquee.local")
        b.wait_for(lambda: b.w()["wifi_up"] == "marquee-wifi")
        b.wait_for(lambda: b.status()["mode"] == "online")
        b.wait_for(lambda: "marquee.target" in b.w().get("started", []))
        con = b.w()["cons"]["marquee-wifi"]
        self.assertEqual((con["ssid"], con["wifi-sec.key-mgmt"]), ("Home Net", "wpa-psk"))
        st = b.status()
        self.assertEqual((st["wifi_ssid"], st["configured"], st["last_error"]), ("Home Net", True, ""))
        self.assertFalse(b.w()["ap_up"])

    def test_wrong_password_reopens_setup_network_with_error(self):
        self.box = b = Box({})
        b.wait_for(lambda: b.w()["ap_up"])
        b.req("/api/settings", {"timezone": "America/New_York", "ssid": "Home Net",
                                "password": "wrong password"}, host="10.42.0.1")
        b.wait_for(lambda: "couldn't join" in b.status()["last_error"])
        b.wait_for(lambda: b.w()["ap_up"])
        self.assertNotIn("marquee-wifi", b.w()["cons"])
        self.assertEqual(b.status()["mode"], "ap")

    def test_short_password_rejected(self):
        self.box = b = Box({})
        b.wait_for(lambda: b.w()["ap_up"])
        code, _, body = b.req("/api/settings", {"ssid": "Home Net", "password": "short"}, host="10.42.0.1")
        self.assertEqual(code, 400)
        self.assertIn(b"8 to 63", body)

    def test_cross_site_posts_refused(self):
        self.box = b = Box({"eth": True})
        b.wait_for(lambda: b.status()["mode"] == "online")
        code, _, _ = b.req("/api/forget-wifi", b"ssid=x", ctype="application/x-www-form-urlencoded")
        self.assertEqual(code, 403)
        r = urllib.request.Request(f"http://127.0.0.1:{b.port}/api/forget-wifi", data=b"{}",
                                   headers={"Content-Type": "application/json", "Origin": "http://evil.example"})
        with self.assertRaises(urllib.error.HTTPError) as e:
            OPENER.open(r, timeout=5)
        self.assertEqual(e.exception.code, 403)

    def test_router_slower_than_pi_after_power_cut(self):
        # Wi-Fi saved, but the router isn't up yet when the Pi boots.
        saved = {"marquee-wifi": {"con-name": "marquee-wifi", "ssid": "Home Net", "wifi-sec.psk": "correct horse"}}
        self.box = b = Box({"cons": saved, "router_up": False})
        b.wait_for(lambda: b.w()["ap_up"])
        b.set_world(router_up=True)
        # Nobody joins the setup network, so it closes and the saved Wi-Fi is retried.
        b.wait_for(lambda: b.status()["mode"] == "online", timeout=10)
        self.assertEqual(b.w()["wifi_up"], "marquee-wifi")
        b.wait_for(lambda: "marquee.target" in b.w().get("started", []))

    def test_ethernet_plugged_in_during_setup(self):
        self.box = b = Box({})
        b.wait_for(lambda: b.w()["ap_up"])
        b.set_world(eth=True)
        b.wait_for(lambda: b.status()["mode"] == "online")
        self.assertFalse(b.w()["ap_up"])

    def test_boot_config_presets_wifi_and_scrubs_secrets(self):
        cfg = ("# comment\nWIFI_SSID=Home Net\nWIFI_PASSWORD=correct horse\nHOSTNAME=Yard\n"
               "TIMEZONE=America/Chicago\nMARQUEE_TOKEN=s3cret\n")
        self.box = b = Box({}, boot_config=cfg)
        # Marquee-wifi is saved before the AP would open, so the box comes up
        # on Wi-Fi once the radio is free.
        b.wait_for(lambda: b.status()["mode"] == "online", timeout=10)
        st = b.status()
        self.assertEqual((st["hostname"], st["timezone"], st["country"], st["configured"]),
                         ("yard", "America/Chicago", "US", True))
        text = (b.dir / "marquee-config.txt").read_text()
        self.assertNotIn("correct horse", text)
        self.assertNotIn("s3cret", text)
        self.assertIn("WIFI_SSID=Home Net", text)
        self.assertEqual((b.dir / "marquee.env").read_text(), "MARQUEE_TOKEN=s3cret\n")


if __name__ == "__main__":
    unittest.main()
