#!/usr/bin/env python
"""Roda o PoC JMX do servidor 5520 AMS lendo a credencial do cofre (nunca imprime a senha).

Uso:
  AMS_HOST=<host-do-ams> python run_poc.py [--port 9999] [--timeout 60]
      [--call "mbean|operacao"]  [--mbeans "m1,m2"]  [--find <serial>]

O que ele usa: o JDK e o `wildfly-client-all.jar` do proprio cliente AMS instalado
(`AMS_DIR`, default `~/Documents/Network/AMS`), a credencial da secao "NBI AMS" do cofre
(`AMS_VAULT`) e o host em `AMS_HOST`. Uma conexao por execucao, fechada no fim.
"""
import os
import re
import subprocess
import sys

BASE = os.path.abspath(os.path.dirname(__file__))
AMS = os.environ.get("AMS_DIR", os.path.join(os.path.expanduser("~"), "Documents", "Network", "AMS"))
JDK = os.path.join(AMS, "jdk", "bin")
LIB = os.path.join(AMS, "plugins", "com.alcatel.axs.gui.platform_9.7.15.202406181241", "lib")
WILDFLY = os.path.join(LIB, "wildfly-client-all.jar")
VAULT = os.environ.get(
    "AMS_VAULT",
    os.path.join(os.path.expanduser("~"), "Documents", "Processos", "Analyser", "credenciais",
                 "credenciais_otaviano.md"),
)
HOST = os.environ.get("AMS_HOST", "")


def creds():
    txt = open(VAULT, encoding="utf-8", errors="replace").read()
    m = re.search(r"^##[^\n]*NBI AMS[^\n]*\n(.*?)(?=^## |\Z)", txt, re.S | re.M)
    blk = m.group(1)
    u = re.search(r"user\s*=\s*(\S+)", blk).group(1)
    p = re.search(r"passwd\s*=\s*(\S+)", blk).group(1)
    return u, p


def arg(nome, padrao):
    if nome in sys.argv:
        return sys.argv[sys.argv.index(nome) + 1]
    return padrao


def main():
    if not HOST:
        print("defina AMS_HOST=<host-do-ams>")
        sys.exit(2)
    port = arg("--port", "9999")
    espera = int(arg("--timeout", "60"))
    u, p = creds()

    javac = os.path.join(JDK, "javac.exe")
    java = os.path.join(JDK, "java.exe")
    cp = os.pathsep.join([WILDFLY] + sorted(os.path.join(LIB, f) for f in os.listdir(LIB) if f.endswith(".jar")))

    print("compilando PocAms.java ...")
    r = subprocess.run([javac, "-cp", cp, "-d", BASE, os.path.join(BASE, "PocAms.java")],
                       capture_output=True, text=True)
    if r.returncode != 0:
        print("javac falhou:\n" + r.stdout + r.stderr)
        sys.exit(1)
    print("compilado.")

    env = dict(os.environ, AMS_HOST=HOST, AMS_PORT=port, AMS_USER=u, AMS_PASS=p)
    for opcao, chave in (("--call", "AMS_CALL"), ("--mbeans", "AMS_MBEANS"), ("--find", "AMS_FIND_SN")):
        valor = arg(opcao, "")
        if valor:
            env[chave] = valor

    print("conectando em %s:%s (uma tentativa, espera %ss) ..." % (HOST, port, espera))
    try:
        r = subprocess.run([java, "-cp", cp + os.pathsep + BASE, "PocAms"],
                           capture_output=True, text=True, env=env, timeout=espera)
        rc, saida = r.returncode, (r.stdout or "") + (r.stderr or "")
    except subprocess.TimeoutExpired as e:
        rc = "TIMEOUT"
        partes = []
        for bruto in (e.stdout, e.stderr):
            if bruto:
                partes.append(bruto.decode("utf-8", "replace") if isinstance(bruto, bytes) else bruto)
        saida = "\n".join(partes) + "\n-- tempo esgotado (%ss): processo pendurado --\n" % espera

    print(saida.replace(p, "<redacted>"))
    print("exit", rc)


if __name__ == "__main__":
    main()
