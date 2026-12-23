#!/usr/bin/env python
"""Roda o ams-probe (Rust) com a credencial do cofre; nunca imprime a senha.

Uso: python roda_probe.py [--sem-login] [--cert-sha256 <hex>]
"""
import os
import re
import subprocess
import sys

VAULT = os.path.join(os.path.expanduser("~"), "Documents", "Processos", "Analyser", "credenciais",
                     "credenciais_otaviano.md")
HOST = os.environ.get("AMS_HOST")  # obrigatorio; sem IP no repo (repo publico)
BIN = os.environ.get("AMS_PROBE_BIN",
                     os.path.join(os.path.expanduser("~"), "dev", "suite-gpon", "target", "debug",
                                  "ams-probe.exe"))


def creds():
    txt = open(VAULT, encoding="utf-8", errors="replace").read()
    m = re.search(r"^##[^\n]*NBI AMS[^\n]*\n(.*?)(?=^## |\Z)", txt, re.S | re.M)
    blk = m.group(1)
    return (re.search(r"user\s*=\s*(\S+)", blk).group(1),
            re.search(r"passwd\s*=\s*(\S+)", blk).group(1))


def main():
    u, p = creds()
    if not HOST:
        raise SystemExit("defina AMS_HOST=<host-do-ams>")
    env = dict(os.environ, AMS_HOST=HOST, AMS_USER=u, AMS_PASS=p)
    if "--amplo" in sys.argv:
        env["AMS_AUTORIZA_AMPLO"] = "1"
    if "--sem-login" in sys.argv:
        env["AMS_SEM_LOGIN"] = "1"
    if "--cert-sha256" in sys.argv:
        env["AMS_CERT_SHA256"] = sys.argv[sys.argv.index("--cert-sha256") + 1]
    if "--molde" in sys.argv:
        env["AMS_MOLDE"] = sys.argv[sys.argv.index("--molde") + 1]
    args = []
    if "--" in sys.argv:
        args = sys.argv[sys.argv.index("--") + 1:]
    elif "--find" in sys.argv:
        args = ["--find", sys.argv[sys.argv.index("--find") + 1]]
    r = subprocess.run([BIN] + args, capture_output=True, text=True, env=env, timeout=180)
    print(((r.stdout or "") + (r.stderr or "")).replace(p, "<redacted>"))
    print("exit", r.returncode)


if __name__ == "__main__":
    main()
