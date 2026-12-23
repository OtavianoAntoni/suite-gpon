# `crates/ams-jmx` — cliente Rust do servidor 5520 AMS (status e API)

Cliente do protocolo da porta 9999 do AMS, **sem JVM**. É a opção 1 do `docs/DEMANDAS.md`.
Medições do servidor em `docs/AMS-REMOTING-9999.md`; evidência local em
`suite-gpon-evidence/ams-poc-jmx-20261223`, `ams-wire-capture-20261223`, `ams-jmx-m2-golden`.

## Camadas (na ordem em que o fio as põe)

| Camada | O que faz | Módulo |
|---|---|---|
| Quadro | `[u32 BE tamanho][opcode][payload]` | `wire` |
| JBoss Remoting 5.0.20 | saudação (servidor fala 1º), CAPABILITIES, STARTTLS, SASL **PLAIN**, canal | `remoting` |
| TLS | sobe **depois** do STARTTLS; certificado fixável por SHA-256 | `tls` |
| remoting-jmx 3.0.4 v2 | saudação JMX, BEGIN, INVOKE, resposta | `jmx` |
| jboss-marshalling "river" | ler e escrever objetos (classe, SUID, campos, referências) | `decodificar`, `grafo`, `river` |
| Alvo | `application.sma:service=SmaService` → `getSmaGroups`, `findCustomers` | `sma`, `busca` |

## Status (23/12/2026)

- **Provado ao vivo:** `TCP → STARTTLS → TLS → SASL PLAIN → CONECTOU → getSmaGroups` (5 grupos,
  golden de 1211 B) e `findCustomers(EQUAL bponOntSerialNumber, <serial>)` → **1 ONT** com o mesmo
  `MObjectId` do PoC Java (`slotNr=6, ontNr=122`).
- **Marco 3 (23/12/2026):** `MObjectId` → `/elementNr=149/rackNr=1/subrackNr=1/slotNr=6/portNr=1/ontNr=122`
  (o real é `LinkedHashMap` chave→`MObjectIdField`, SUID `8366832696397676667`); N resultados/atributos;
  `--op equal|like|contains|begin_with` (amplo exige `AMS_AUTORIZA_AMPLO=1`, R1); `--gui`
  (`QueryService.findCustomers(List, Collection)`, 2º arg = coleção de `MObjectId`);
  `--ler <dump>` decodifica offline sem conectar; `--ne <elementNr>` é hipótese não provada.
- **Testes:** 43 (42 lib + 1 sonda); `oraculo_do_cliente` compara o `invoke` do Rust **byte a byte** com o do
  cliente Java; `golden_do_servidor` decodifica a resposta real.
- **Sonda:** `cargo run -p ams-jmx --bin ams-probe [--find <serial>]`; ambiente `AMS_HOST`, `AMS_USER`,
  `AMS_PASS`, opcional `AMS_PORT`, `AMS_CERT_SHA256`, `AMS_MOLDE`, `AMS_DUMP`, `AMS_SEM_LOGIN`.
- **Dependências:** `native-tls` (SChannel no Windows / OpenSSL no Linux), `sha2`.

## Pegadinhas (custaram tempo)

1. A 9999 **não** é TLS no socket cru: plaintext → `STARTTLS` (07) nos dois sentidos → TLS.
2. O servidor oferece **só `PLAIN`**; o corpo do PLAIN vai em **bytes crus** (`\0user\0pass`).
3. `serialVersionUID`: **não** se adivinha — sai do jar (`ObjectStreamClass.lookup`). As três classes
   de argumento (`CustomerCriteria`, `CustomerCriteriaAttribute`, `MObjectType`) têm **SUID 1**;
   `CustomerOperator` é enum (SUID 0).
4. Neste host Windows, `cargo` precisa de `PATH="$HOME/tools/mingw-binutils/mingw64/bin:$PATH"`
   (senão `dlltool.exe` não é achado ao compilar `schannel`).
5. Limite de sessões e bloqueio de conta no AMS: **uma tentativa por vez**, credencial recusada
   (`Erro::Recusado`) **não** se repete.

## Aberto / próximos passos

- **Molde:** o `--find` usa `AMS_MOLDE` (bytes gerados pelo oráculo Java `OraculoRiver`, patch do
  serial). O certo é construir os argumentos **em Rust puro** (os SUID e campos já são conhecidos) e
  aposentar o molde e o oráculo.
- `MObjectId` → string canônica (`/elementNr=…/…`) e `QueryService.findCustomers(List, Collection)`
  (o overload que a GUI usa, com NE ids) — marco 3 em curso.
- `elementNr` do `MObjectId` ≠ `neId` do inventário NBI (149 × 81): mapeamento em aberto.
- **Integração na suíte (decisão do dono):** hoje `find_onu_by_sn` responde `NaoSuportado` (varredura
  de PONs, R1). Com este crate, a busca pode ir **pelo AMS** — mas isso exige a suíte pedir
  host/usuário/senha do AMS (mesmo padrão de fonte do NE) e a UI deixar claro que a resposta vem do
  inventário do AMS, não do NE.
