#!/usr/bin/env python3
"""Ad-blocker guard.

Browser ad blockers (uBlock Origin, AdBlock, Edge and Chrome extensions) stop requests whose
address looks like advertising or visitor tracking. In 0.8.1 the address "api/stat" was caught
by EasyPrivacy, so Recent and the picture viewer failed with "Can't reach Roost File Manager".

This check tries every server address (from server/src/main.rs) and every built screen file
(web/dist) against EasyList and EasyPrivacy, the lists most blockers use, as the App's own page
would request them. Any match fails the check, and the release with it.

Usage: adblock_check.py <folder with the easylist repository>
Needs: pip install adblock
"""
import glob
import os
import re
import sys

import adblock

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
lists = sys.argv[1]

files = glob.glob(os.path.join(lists, "easyprivacy", "*.txt")) + glob.glob(os.path.join(lists, "easylist", "*.txt"))
if len(files) < 10:
    sys.exit(f"Block lists not found in {lists}")
rules = adblock.FilterSet()
rules.add_filter_list("\n".join(open(f, encoding="utf8", errors="ignore").read() for f in files))
engine = adblock.Engine(rules)

# Where the App runs: behind Home Assistant's ingress, and on its own.
PAGES = [
    ("https://home.ui.nabu.casa/api/hassio_ingress/TOKEN/", "https://home.ui.nabu.casa/2ddcd10a_roost_file_manager"),
    ("http://192.168.1.10:8099/", "http://192.168.1.10:8099/"),
]
QUERIES = ["", "?path=config%2Fnotes.txt", "?path=media%2Fphoto.jpg&s=128", "?q=photo&root=media", "?kind=photos"]

main_rs = open(os.path.join(ROOT, "server", "src", "main.rs"), encoding="utf8").read()
addresses = sorted({re.sub(r"\{[^}]*\}", "abc123", m) for m in re.findall(r'\.route\(\s*"(/[^"]+)"', main_rs)})
if len(addresses) < 20:
    sys.exit("Could not read the server's addresses")

dist = os.path.join(ROOT, "web", "dist")
built = [os.path.relpath(p, dist).replace(os.sep, "/") for p in glob.glob(os.path.join(dist, "**", "*"), recursive=True) if os.path.isfile(p)]

caught = []
for base, page in PAGES:
    for a in addresses:
        for q in QUERIES:
            url = base + a.lstrip("/") + q
            for kind in ("xmlhttprequest", "image", "media", "script", "other"):
                if engine.check_network_urls(url, page, kind).matched:
                    caught.append(f"{a}{q}  ({kind})")
                    break
    for f in built:
        kind = "script" if f.endswith((".js", ".mjs")) else "stylesheet" if f.endswith(".css") else "image" if f.endswith((".svg", ".png")) else "other"
        if engine.check_network_urls(base + f, page, kind).matched:
            caught.append(f"web/dist/{f}  ({kind})")

if caught:
    print("Ad blockers would stop these addresses. Rename them:")
    for c in sorted(set(caught)):
        print("  " + c)
    sys.exit(1)
print(f"OK: {len(addresses)} addresses and {len(built)} screen files pass EasyList and EasyPrivacy.")
