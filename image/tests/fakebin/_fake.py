#!/usr/bin/env python3
"""Stand-ins for nmcli, iw, systemctl and friends, driven by $FAKE_WORLD.

The world is a JSON file the test edits; every call is appended to
$FAKE_WORLD.calls so the test can see what the controller did.
"""
import fcntl, json, os, sys

name = os.path.basename(sys.argv[0])
args = sys.argv[1:]
path = os.environ["FAKE_WORLD"]

with open(path + ".lock", "w") as lk:
    fcntl.flock(lk, fcntl.LOCK_EX)
    w = json.load(open(path))
    with open(path + ".calls", "a") as c:
        c.write(json.dumps([name] + args) + "\n")
    rc, out = 0, ""

    def wifi_con():
        if w.get("ap_up"):
            return "marquee-setup-ap"
        return w.get("wifi_up") or ""

    if name == "nmcli":
        a = [x for x in args if x not in ("-t",)]
        if a[:1] == ["--wait"]:
            a = a[2:]
        if a[:2] == ["-f", "DEVICE,TYPE,STATE,CONNECTION"]:
            lines = []
            if w.get("has_eth", True):
                lines.append("eth0:ethernet:%s:%s" % (("connected", "Wired connection 1") if w.get("eth") else ("unavailable", "")))
            con = wifi_con()
            lines.append("wlan0:wifi:%s:%s" % ("connected" if con else "disconnected", con.replace(":", "\\:")))
            out = "\n".join(lines)
        elif a[:4] == ["-g", "IP4.ADDRESS", "device", "show"]:
            dev = a[4]
            if dev == "eth0" and w.get("eth"):
                out = "192.168.1.50/24"
            elif dev == "wlan0" and w.get("ap_up"):
                out = "10.42.0.1/24"
            elif dev == "wlan0" and w.get("wifi_up"):
                out = "192.168.1.77/24"
        elif a[:2] == ["-f", "NAME,TYPE"]:
            out = "\n".join("%s:802-11-wireless" % n for n in w["cons"])
        elif a[:2] == ["-f", "SSID,SIGNAL,SECURITY"]:
            if w.get("ap_up") and not w.get("scan_in_ap"):
                rc = 10
            else:
                out = "\n".join("%s:%d:%s" % (s.replace(":", "\\:"), sig, sec) for s, sig, sec in w["scan"])
        elif a[:2] == ["connection", "delete"]:
            if a[2] in w["cons"]:
                del w["cons"][a[2]]
                if w.get("wifi_up") == a[2]:
                    w["wifi_up"] = ""
            else:
                rc = 10
        elif a[:2] == ["connection", "add"]:
            kv = dict(zip(a[2::2], a[3::2]))
            w["cons"][kv["con-name"]] = kv
        elif a[:2] == ["connection", "up"]:
            con = w["cons"].get(a[2])
            if not con:
                rc = 10
            elif a[2] == "marquee-setup-ap":
                w["ap_up"] = True
                w["wifi_up"] = ""
            else:
                good = w.get("good", {}).get(con["ssid"])
                if good is not None and good == con.get("wifi-sec.psk", ""):
                    w["wifi_up"] = a[2]
                    w["ap_up"] = False
                else:
                    rc = 4
                    out = "Error: Connection activation failed: Secrets were required, but not provided"
        elif a[:2] == ["connection", "down"]:
            if a[2] == "marquee-setup-ap" and w.get("ap_up"):
                w["ap_up"] = False
                # NetworkManager autoconnects a saved network once the radio is free
                for n, con in w["cons"].items():
                    if n != "marquee-setup-ap" and w.get("router_up", True) and \
                            w.get("good", {}).get(con.get("ssid")) == con.get("wifi-sec.psk", ""):
                        w["wifi_up"] = n
                        break
            else:
                rc = 10
    elif name == "iw":
        if args[-2:] == ["station", "dump"]:
            out = "\n".join("Station aa:bb:cc:00:00:%02d (on wlan0)" % i for i in range(w.get("clients", 0)))
    elif name == "systemctl" and args[:1] == ["start"]:
        w.setdefault("started", []).extend(x for x in args[1:] if not x.startswith("-"))

    json.dump(w, open(path, "w"))
print(out)
sys.exit(rc)
