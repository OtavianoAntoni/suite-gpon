# Decisões do dono — errata viva da SPEC

Este arquivo existe porque a SPEC (`SPEC-suite-gpon-rust-tauri.md`, v0.6.2, fora do repo) diz em
três lugares que a decisão do módulo piloto e da navegação está **"congelada, não reabrir"** — e o
dono reabriu. Enquanto a SPEC não for regerada, **esta é a errata que vale**, e ela supersede os
pontos listados abaixo.

Regra de leitura: **o que está aqui ganha da SPEC; o que não está aqui continua valendo da SPEC.**
E o que é *medição* (nível de evidência) **não é decisão** — medição não muda por decisão.

---

## 2026-10-30 — piloto do adaptador passa a ser A (Nokia AMS)

**Decisão do dono:** o módulo piloto do adaptador é **A — Nokia 5520 AMS**, falando **TL1 via
TL1GW** direto no NE. Confirmado junto: a **UI espelha o AMS** (decisão de 2026-10-28, reafirmada).

### O que isto supersede na SPEC

| Ponto da SPEC | Dizia | Passa a valer |
|---|---|---|
| §0.2 `{{MODULO_PILOTO}}` | "C — Huawei U2000" | **A — Nokia 5520 AMS** |
| §7 (Fase 1) | "piloto **C (Huawei U2000)**, ambiente 100% mock" | piloto **A**, ambiente 100% mock |
| §7.2 | evidência remedida **no catálogo do U2000** (15 `E` + 1 `P`) | precisa ser **remedida em A** (ver tabela abaixo) |
| §8.1 | "estrutura de navegação **espelha a U2000**" | espelha o **AMS** (já era a decisão de 28/10) |
| §7 P4 | `{{MODELO_NE_HUAWEI}}` = MA5800 + MA5600T | deixa de ser o piloto; vira o **mock do 2º módulo** (C), se ele for usado |

### O que **não** muda

- **A matriz de evidência (§1.3)**: 33 operações × 4 módulos. Evidência é medição em disco, não
  preferência. A coluna **A continua como foi medida** — inclusive as células `—`.
- As **33** operações canônicas e as **16** da Fase 1 (12 leituras + 4 escritas).
- O trait `Transport`, os comandos, os resultados, a trava de escrita, o cofre, a auditoria.

### O número que a decisão expõe (medido no código, não estimado)

`crates/domain/src/phase1.rs` + `crates/domain/src/ops.rs` — as 16 da Fase 1 na coluna **A**:

| Nível em A | Qtd | Operações |
|---|---|---|
| `E` (evidência direta) | **4** | `list_sources`, `test_connectivity`, `list_alarms`, `export_inventory` |
| `P` (provável, sem comando nomeado) | **3** | `list_pon_ports`, `list_profiles`, `set_onu_description` |
| `?` (indício insuficiente) | **1** | `get_onu_auth_mode` |
| `—` (**nenhuma evidência no cliente**) | **8** | `list_olts`, `get_olt_info`, `list_onus`, `find_onu_by_sn`, `get_onu`, `authorize_onu`, `deauthorize_onu`, `reset_onu` |

**Consequência dura:** 8 das 16 — incluindo **as 3 escritas de ONU** — não têm evidência no cliente
do AMS. Não é falha da decisão: é o que o REA mediu. O catálogo TL1 do AMS **mora no servidor**, e o
cliente só expõe comandos de sessão/gateway (`ACT-USER`, `RTRV-GW-*`, `ED-GW-CONFIG`).

`test_connectivity` em A mede **a conexão com o servidor AMS**, não o alcance até a OLT (§2.1, P3).

### O que destrava (porta da Fase 2 de A)

Duas fontes de evidência, nesta ordem de preferência:

1. **Catálogo TL1 do servidor AMS** (arquivo, sem tocar em rede) → promove as 8 células `—` a
   `E-operador` com comando nomeado.
2. **Captura de uma sessão AMS ↔ OLT** (cut-through/TL1GW) com autorização explícita → mesma coisa,
   por engenharia reversa do tráfego, mais caro e mais frágil.

Sem (1) ou (2), o escopo real da Fase 1 em A é de **4 operações com evidência + 3 prováveis** — e
prometer 16 seria vender o que não foi medido.

### Ponto de código a virar (quando a evidência de A chegar)

Nada foi virado ainda, de propósito: mudar o rótulo sem a evidência faria a suíte **afirmar** A com
dado de mock Huawei — mentira na tela.

| Onde | Hoje | Vira |
|---|---|---|
| `crates/domain/src/phase1.rs` → `PHASE1_MODULE` | `Module::C` | `Module::A` |
| `crates/mock-ne-huawei/` | 2 perfis Huawei (MML) | fixture Nokia (TL1) — o mock deixa de se chamar "huawei" |
| `src-tauri/src/ne.rs` → `modulo: "C"` nas DTOs | `"C"` | `"A"` |
| `ui/src/routes/+page.svelte` → badge | `<span class="badge">via C · E</span>` (literal) | derivada do DTO (dívida registrada: hoje é hardcode) |
| `src-tauri/src/lib.rs` → testes de contrato | `escopo.modulo == "C"`, "15 `E` em C" | equivalentes em A |

### Guarda de integridade que **não** pode ser afrouxada

`crates/domain/src/ops.rs::em_a_nenhuma_operacao_de_onu_olt_tem_evidencia_direta` falha se alguém
promover a coluna A sem medição nova. Quando A vira piloto existe a tentação de "melhorar" a
evidência para o plano ficar bonito. **Esse teste é a trava** — se ele começar a atrapalhar, o
problema é a promoção sem medição, não o teste.

---

## 2026-10-28 — a navegação espelha o Nokia AMS

**Decisão do dono:** a árvore e o fluxo da suíte espelham o **AMS**, não o U2000 — porque o AMS está
vivo e observável nesta máquina, e a fraqueza de evidência estática de A se compensa por observação
direta.

Consequências já implementadas: árvore `Fonte > NE > Rack > Subrack > Slot > PON > ONU` com carga
sob demanda; `Slot 1` exibido como `LT1`; rack/subrack variáveis no caminho físico
(`PonRef { rack, subrack, slot, porta }`, exibido como `1/1/1/1`).

Supersede: SPEC §8.1 ("espelha a U2000") e o §4 (mapa de intenções), que ficam como histórico.

---

## 2026-12-23 — o canal do 7360 é por operação: TL1 pontual, CLI-XML para listar, SNMP para óptica

**Fonte:** relatório de análise do cliente AMS 9.7.15 (fora do repo) + fontes públicas
(`napalm-nokia_olt`, `nokia.isam`, `LMSGponNokiaPlugin`, LLD 7360 FX v15) + nossas fixtures em
`crates/tl1/tests/fixtures`.

### O que ficou estabelecido

1. **O AMS 9.7.15 não traz catálogo TL1 do 7360.** Gestão principal é SNMP; TL1 é canal
   secundário (terminal *cut-through* do operador e gateway TL1, produto separado). Não existe
   "command template" com o catálogo — o template é arquivo que o operador escreve.
2. **Não se achou comando TL1 que LISTE ONTs de uma PON** (nem no AMS, nem em fonte pública).
   TL1 só encosta numa ONT com AID completo — é o que já tínhamos medido (`IDNV` em AID parcial,
   `SARB` em `::ALL::`).
3. **Provado pelas nossas próprias fixtures**:
   - `rtrv_pon.txt`: `MAXRANGINGONTS=128` e `AUTHTYPE=SN` → o **modo de autenticação é da PON**,
     não da ONT; o teto por PON é 128 (posição vazia não marca o fim — há buracos).
   - `rtrv_ont.txt`: `SERNUM`, `SUBSLOCID` (SLID), `LOID` são legíveis por `RTRV-ONT`.
   - `rtrv_alm_all.txt`: o registro `NEWONT` **já traz a PON** (`PON-1-1-5-10`), então alarme
     responde "ONU nova nesta PON" sem precisar de `::ALL::` em `RTRV-COND-PON`.
4. **Índice SNMP da ONT conferido por cálculo** (`((slot+1)<<25)|(14<<21)|((pon-1)<<16)|((ont-1)<<9)`):
   `1/1/5/16/1` = 231669760 · `1/1/5/16/128` = 231734784 · PON (`13<<21`) = 229572608.

### Decisão — três canais, um por operação

| Operação | Canal | Comando / dado | Status |
|---|---|---|---|
| `get_onu` | TL1 | `RTRV-ONT::ONT-<r>-<s>-<slot>-<pon>-<ont>::;` | **medido** (fixture) |
| `list_alarms` | TL1 | `RTRV-ALM-ALL::ALL:::MN,,NSA;` (exceção medida) | **medido** |
| `list_onus(pon)` | CLI, tabela | `show equipment ont status pon 1/1/<slot>/<pon>` → 1 linha por ONT (48 ONTs em 1/1/5/16) | **medido 12/11** (relatório `coleta-tl1-nokia-2026-11-12.md`) |
| `get_onu_optical` | CLI | `show equipment ont optics 1/1/<slot>/<pon>/<ont>` → rx/tx/temp/volt/laser-bias | **medido 12/11** |
| `list_profiles` | CLI | `info configure qos profiles bandwidth flat` / `shaper flat` | **a medir** (CLI sem credencial) |
| ONU nova (NEWONT) | alarme TL1 `NEWONT` (o registro traz a PON) | — | **medido** |
| `show equipment ont status pon … xml` (formato estruturado) | CLI | — | **a medir** (CLI sem credencial) |
| óptica por SNMP | SNMP | OID `637.61.1.35.10.14.1.2` (×0,002 dBm, `32768`=sem leitura) · Rx visto na OLT `.18.1.2` (×0,1, `65534`) | **a medir** |

Continua **proibido**: `::ALL::` em objeto de ONT/card (`RTRV-ONT`, `RTRV-COND-PON`) e a CLI **sem
índice** (`show pon unprovision-onu xml` varre a OLT inteira).

**Medido em 23/12:** `RTRV-COND-PON::PON-1-1-5-16:::NEWONT;` (AID de PON único) **também** deixou o
NE mudo e em `SARB` (recuperou em 5min45s, `RTRV-HDR;` → COMPLD 10:51:55). Ou seja: **não é o `ALL`
que pesa** — `NEWONT` em `COND-PON` é consulta cara por natureza. Proibido também; "ONU nova" só
por alarme.

**Acesso CLI neste NE:** SSH 22 recusa handshake (`no acceptable host key`, algoritmo legado);
CLI disponível por **telnet 23**, conta a confirmar (a de `credenciais_isp.md` §1 foi recusada numa
tentativa). Scripts prontos na pasta de evidência: `cli_olt_telnet_ro.py` (usar) e `cli_olt_ro.py`
(SSH, inútil aqui).

### Consequência para o adaptador A

O piloto deixa de ser "TL1 puro": `Transport` do domínio precisa de **três capacidades**
(TL1 por AID, CLI-XML por PON, SNMP por índice de ONT/PON). A promessa de 16 operações em A
segue limitada ao que for medido; nada é promovido por dedução.

### Leituras pendentes

1. `info configure qos profiles bandwidth flat` e depois `... shaper flat` — **bloqueada**: CLI sem credencial
2. `show equipment ont status pon 1/1/5/16 xml` e `show equipment ont optics 1/1/5/16/<ont> xml` — idem
3. ~~`RTRV-COND-PON::PON-1-1-<slot>-<pon>:::NEWONT;`~~ — **testada em 23/12: NE em `SARB`. Não repetir.**
