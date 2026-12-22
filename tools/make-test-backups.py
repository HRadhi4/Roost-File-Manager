import json, io, tarfile, os
from pathlib import Path
from securetar import SecureTarArchive
def make(out, version, password):
    meta={"slug":"abc123","name":f"Test backup v{version}" + (" protected" if password else ""),"date":"2026-12-20T03:00:00+03:00","type":"full","protected":bool(password),"compressed":True,
          "homeassistant":{"version":"2026.12.1"},"addons":[{"slug":"core_mosquitto","name":"Mosquitto broker","version":"6.5"}],"folders":["share"]}
    kw={"create_version":version} if version else {}
    with SecureTarArchive(Path(out),"w",password=password,**kw) as arc:
        b=json.dumps(meta).encode(); ti=tarfile.TarInfo("./backup.json"); ti.size=len(b); arc.tar.addfile(ti,io.BytesIO(b))
        for part,files in [("./homeassistant.tar.gz",{"data/configuration.yaml":"homeassistant:\n  name: Home\n","data/automations.yaml":"[]\n","data/.storage/core.config":"{}"}),("./share.tar.gz",{"notes.txt":"hello"}),("./core_mosquitto.tar.gz",{"data/mosquitto.conf":"listener 1883\n"})]:
            with arc.create_tar(part) as inner:
                for n,c in files.items():
                    cb=c.encode(); t=tarfile.TarInfo("./"+n); t.size=len(cb); inner.addfile(t,io.BytesIO(cb))
make("/tmp/rfm/backups/plain.tar", None, None)
make("/tmp/rfm/backups/protected_v2.tar", 2, "ABCD-1234-EFGH")
make("/tmp/rfm/backups/protected_v3.tar", 3, "ABCD-1234-EFGH")
print("ok")
