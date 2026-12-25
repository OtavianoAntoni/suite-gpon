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
| `crates/mock-ne-nokia/` (era `mock-ne-huawei`) | 2 perfis Huawei (MML) | **feito 23/12**: 3 perfis — `nokia-7360` (piloto A) + `ma5800`/`ma5600t` (módulo C); o mock deixou de se chamar "huawei" |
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
CLI disponível por **telnet 23**, conta a confirmar (a do cofre local §1 foi recusada numa
tentativa). Scripts prontos na pasta de evidência: `cli_olt_telnet_ro.py` (usar) e `cli_olt_ro.py`
(SSH, inútil aqui).

### Consequência para o adaptador A

O piloto deixa de ser "TL1 puro": `Transport` do domínio precisa de **três capacidades**
(TL1 por AID, CLI-XML por PON, SNMP por índice de ONT/PON). A promessa de 16 operações em A
segue limitada ao que for medido; nada é promovido por dedução.

### Leituras — medidas em 23/12 num 7360 FX-8 de campo (telnet 23, conta de campo de perfil SUPERUSER)

Evidência (local, fora do repo): `suite-gpon-evidence/ams-<cliente>-20261223/raw/cli_*.log`. Conta
de campo do CLI + senha do cofre local (não versionada); as demais tentativas foram recusadas.
Cada login CLI gera **alarme major** no AMS (`Successful Management login … Type: CLI`) → **não**
fazer loop de login. Login errado impõe **cool-down de ~4 min** (antes disso a OLT reseta a conexão
quando recebe o usuário). SSH 22 deste NE morre em `no acceptable host key` (paramiko 5); o CLI é
telnet 23.

| Leitura | Comando | Resultado medido |
|---|---|---|
| slots | `show equipment slot` | FX-8 com 8 `fglt-b` em `lt:1/1/1..8`, `acu:1/1 ngfc-e`, `nt-a fant-f`; `slot count: 13` |
| `list_onus` | `show equipment ont status pon 1/1/1/1` | **11 ONTs**, `pon count: 11`; colunas `pon/ont/sernum/status/admin/oper/olt-rx-sig/distance/desc1/desc2/hostname`; sernum `ALCL:`/`ZTEG:`/`HWTC:`; OID com buracos (5,6,8,9,16,18,19,125..128) |
| `get_onu_optical` | `show equipment ont optics 1/1/1/1/5` | `rx -24.560 · tx 2.380 · temp 63.898 · volt 3.24 · laser-bias 13098.0 · olt-rx -28.5`; `optics count: 1` |
| `list_profiles` (up) | `info configure qos profiles bandwidth flat` | **21 perfis** `HSI_*_UP` (1M..1G), `VOIP_*`, `IPTV_10M_UP`, `INT6_1G_UP` — `committed-info-rate / assured-info-rate / excessive-info-rate / delay-tolerant / dbru` |
| `list_profiles` (down) | `info configure qos profiles shaper flat` | **11 perfis** `HSI_*_DOWN` (300M..1G), `excess-info-rate` + `type singletokenbucketgpon` |

As variantes **`xml`** também respondem e são o melhor formato para o adaptador (medido no mesmo NE):
- `show equipment ont status pon 1/1/1/1 xml` → `runtime-data` com 11 `<instance>`, cada uma com
  `res-id pon`, `res-id ont`, e `info` `sernum`, `admin-status`, `oper-status`,
  `olt-rx-sig-level(dbm)`, `ont-olt-distance(km)`, `desc1`, `desc2`, `hostname` (descritores completos,
  sem truncar como na tabela).
- `show equipment ont optics 1/1/1/1/5 xml` → `<instance>` com `rx-signal-level`, `tx-signal-level`,
  `ont-temperature`, `ont-voltage`, `laser-bias-curr`, `olt-rx-sig-level`.
- Cabeçalho: `<?xml ...?><runtime-data xmlns:xsi=… xsi:noNamespaceSchemaLocation="file:cli_show_output.xsd">`.

Continua pendente só a óptica por SNMP (OID do § acima).

Ainda de pé: ~~`RTRV-COND-PON::PON-1-1-<slot>-<pon>:::NEWONT;`~~ — **testada em 23/12: NE em `SARB`. Não repetir.**

---

## 2026-12-23 — o piloto A vira código (fixture `nokia-7360`, mock renomeado, coluna A promovida pela medição)

**Gatilho:** a coleta de 23/12/2026 (evidência local `suite-gpon-evidence/ams-<cliente>-20261223/`) trouxe
comando nomeado e medido para a maioria das operações de A — TL1 por AID, CLI/XML por PON e NBI
`getManagedElement`. Com isso a condição do item "Ponto de código a virar" (fixture de A) passou.

### O que mudou no código

| Onde | Antes | Agora |
|---|---|---|
| `crates/domain/src/phase1.rs` → `PHASE1_MODULE` | `Module::C` | **`Module::A`** |
| `crates/mock-ne-huawei/` | 2 perfis Huawei | **`crates/mock-ne-nokia/`**, 3 perfis: `nokia-7360` (A) + `ma5800`/`ma5600t` (C) |
| `fixtures/nokia-7360/` | — | `dados.txt` + `catalogo_mml.txt` montados da coleta de 23/12 **anonimizada** (IPs, NE, seriais, descritores); formatos e números reais: 13 slots, PON 1/1/1/1 com 11 ONTs e índices com buracos, 21 perfis up + 11 shaper |
| `ModeloNe::modulo()` | fixo `Module::C` no loader | módulo vem do perfil (`nokia-7360` → A; MA5x → C) |
| `src-tauri/src/ne.rs` → `modulo` das DTOs | literal `"C"` | `ne.transporte.module().tag()` |
| `EscopoFase1Dto.esperado_em_c` | evidência em C | **`esperado_no_piloto`** (evidência em A) |
| `ui` | badge "via C", `m === 'C'`, demo `'C'` | badge "via A", `m === 'A'`, demo `'A'` |

### Coluna A promovida — só onde há comando medido

Distribuição de A: **10/9/2/12 → 15/14/1/3** (E/P/?/—). Mudanças:

| Operação | Antes | Agora | Medição que sustenta |
|---|---|---|---|
| `get_olt_info` | — | **E** | NBI `getManagedElement` (200) e CLI `show equipment slot` |
| `list_onus` | — | **E** | CLI `show equipment ont status pon 1/1/1/1 xml` (11 `<instance>`) |
| `get_onu` | — | **E** | TL1 `RTRV-ONT::ONT-…::;` (22/12, fixture) |
| `get_onu_optical` | — | **E** | CLI `show equipment ont optics 1/1/1/1/5 xml` |
| `list_profiles` | P | **E** | CLI `info configure qos profiles bandwidth flat` / `shaper flat` |
| `list_olts` | — | P | sem listagem pronta (NBI `getAllManagedElements` → NPE); caminho medido é GUI + `getManagedElement` por NE |
| `find_onu_by_sn` | — | P | SN aparece no XML por PON; busca no OLT exige varrer PONs |
| `get_onu_auth_mode` | ? | P | `AUTHTYPE` é da PON (`RTRV-PON`), não da ONT |
| `authorize_onu`, `deauthorize_onu`, `reset_onu` | — | P | comandos do playbook documentados, **não executados** |

Seguem `—` em A: `create_profile/delete_profile/apply_profile`, `remove_service`, `cancel_task`.
Na Fase 1 (16): **8 E + 8 P**, zero `—`/`?`.

**Trava reescrita:** `ops::tests::em_a_nenhuma_operacao_de_onu_olt_tem_evidencia_direta` virou
`em_a_evidencia_e_medida_e_tem_comando_nomeado` — exige E nas 5 operações medidas, P nas 3 escritas
e `—` nas 3 sem evidência. Promover sem medição nova volta a falhar.

### Nota de build local (GNU, sem MSVC)

> Superada em 23/12/2026: ver "a casca linka no GNU", no fim deste arquivo.

No host sem MSVC (toolchain `x86_64-pc-windows-gnu` + shim de `gcc` para o `windres`), o link da
casca Tauri morre em `ld: error: export ordinal too large` (skill `windows-rust-sem-admin`, item 8).
Localmente valem `cargo check -p suite-gpon` e `cargo test` dos crates std-only; o `cargo test
--workspace` completo fecha no CI (runner com MSVC).

---

## 2026-12-23 (2) — adaptador A por CLI no ar (`gpon-nokia-cli`) e o modelo de credencial

### Acesso ao AMS e ao NE — como a suíte autentica

O "selecionar o servidor" na tela do AMS é escolha de **site** (par nome→IP em `siteConfig.xml` /
`addresscache`: `<site-nome>` → `<ip-do-servidor>`). No produto isso vira a tabela de **fontes**:
`fonte = site AMS` + `host`. Daí saem dois caminhos de execução, e eles não se confundem:

| Caminho | Onde autentica | Credencial | Observação medida |
|---|---|---|---|
| **via serviço** (NBI) | `https://<host-do-ams>:8443/ams/services/<Mgr>` (SOAP, HTTP Basic) | **usuário AMS do analista** + papel `AMS NBI - View` | consome **sessão** no AMS; rajada derruba com `Max number of sessions exceeded` (medido 23/12); inatividade expira em 480 min (padrão) |
| **direto no NE** | telnet 23 (CLI) / telnet 1023 (TL1) na OLT | conta de campo do NE (`isadmin` no CLI; `SUPERUSER` no TL1) | é o caminho da Fase 1; cada **login CLI gera alarme major** no AMS (`Successful Management login … Type: CLI`) → reusar sessão, não abrir uma por comando; login errado impõe cool-down ~4 min |

**Superuser**: é **papel** de usuário no AMS, não senha mestre. Usuário com papel superuser não é
barrado pelo limite de sessões concorrentes (admin guide §11.x) — é o que evita o
`Max number of sessions exceeded` quando o analista consulta muito. Não confundir com a conta
`SUPERUSER` do TL1 da OLT (outra coisa, outro sistema).

**Credencial no produto** (regra, sem exceção): senha **nunca** em arquivo/argv/repo — cofre do SO
(`keyring`, crate `gpon-cofre`), uma entrada por fonte/usuário; o DTO expõe só `credencial_ref`
(`cofre://…`). O login é do **analista** (usuário dele), não de conta compartilhada; o `superuser`
do AMS é decisão de administração do cliente, não algo que a suíte conceda.

### O adaptador (crate `crates/nokia-cli/`)

| Peça | O que faz |
|---|---|
| `parse.rs` | `show equipment ont status pon … xml` (11 ONTs, índices com buraco), `… optics … xml`, `show equipment slot`, `info configure qos profiles bandwidth|shaper flat`; decodifica entidades XML (`&quot;` nas descrições) |
| `sessao.rs` | `TelnetCli`: login dirigido por prompt, paging, IAC; **R1 em código** (`comando_permitido` recusa `::ALL::`, `*`, `show pon unprovision-onu`) |
| `transport.rs` | `CliTransport` (Module::A): `ListOnus` **por PON**, `GetOltInfo`, `ListProfiles`, `ListSources`; sem PON → `NaoSuportado` (não varre); `BuscarOnu`/`ExportInventory` → `NaoSuportado` (sem comando único medido) |
| `fixtures/` | saídas reais de 23/12/2026 **anonimizadas** (seriais, descritores) |

### Verificação

- **Offline**: 13 testes (`cargo test -p gpon-nokia-cli`) — parser, R1, paging/telnet (IAC), transporte com sessão roteirizada.
- **Ao vivo (1 OLT, 1 sessão, 4 comandos)**: `cargo run -p gpon-nokia-cli -- --host <olt> --usuario isadmin 1/1/1/1`
  → `login ok` · `slots: 13` · `PON 1/1/1/1: 11 ONTs` (distâncias 1500–2900 m) · `perfis bandwidth: 21` · `shaper: 11`.
  Senha lida do ambiente (`NOKIA_CLI_SENHA`), nunca em argv/log.

---

## 2026-12-23 (3) — v1 operacional: leitura ao vivo no 7360; escritas e massiva fora

**Decisão do dono (23/12/2026):** a primeira versão da ferramenta sai **funcional com Nokia** em
**leitura ao vivo** (árvore, PON, ONUs, alarmes, detalhe da ONU). As 4 escritas ficam desligadas no
NE real e a **análise de massiva por hora de queda sai da v1** (o NE não informa hora de queda; a
fonte fica para depois). Os outros NEs (B/C/D) só depois. Spec curta: `docs/V1-OPERACIONAL-A.md`.

### O que entrou no código

| Onde | O que |
|---|---|
| `crates/app/` (novo) | Núcleo de aplicação sem Tauri: `ne` (fontes, DTOs, `*_de`), `ao_vivo` (cadastro/sessões), `guarda` (trava de escrita). Veio de `src-tauri/src/{ne,guarda}.rs` — agora `cargo test -p gpon-app` roda local, sem MSVC |
| `crates/tl1/src/sessao.rs` | `TelnetTl1`: telnet 1023, login usuário/senha, **`T`** ao prompt T/N (a linha abaixo, "Medido ao vivo", corrige o `N` desta célula), `ACT-USER`, R1 em `recusar_varredura` |
| `crates/tl1/src/transport.rs` | `Tl1Transport`: `get_onu` (RTRV-ONT) e `list_alarms` (RTRV-ALM-ALL) na sessão viva |
| `crates/nokia-cli/src/adaptador.rs` | `AdaptadorA`: CLI (telnet 23) para listar; TL1 (1023) para `get_onu`/`list_alarms`; resto `NaoSuportado` |
| `crates/nokia-cli/src/transport.rs` | `ListPonPorts` (tabela de slots × 16 PON), `ListOlts` (NE cadastrado), `ListOnus` com `rack/subrack` do `PonRef`, `connect_timeout` de 8 s |
| `src-tauri/` | Só `#[tauri::command]` (`comandos.rs`) + cofre do SO; `adicionar_fonte_ao_vivo`, `reconectar_fonte_ao_vivo`, `avisos_fontes` |
| `ui/` | Formulário "fonte ao vivo" na árvore; em fonte ao vivo esconde massiva, export CSV, autorizar e as ações de escrita; busca desabilitada com o motivo; uptime/contagem só quando o NE informa |

### Travas da v1 (não são lembrete, são código)

- `previa_escrita_de` **recusa** fonte ao vivo ("escrita está desligada nesta versão").
- `massiva_de` **recusa** fonte ao vivo ("massiva por hora de queda não é suportada no NE ao vivo").
- `list_onus` sem PON continua `NaoSuportado` (não varre PONs); `comando_permitido` e
  `recusar_varredura` continuam barrando `::ALL::`/`*` antes do socket.
- Fonte salva que não autentica no start **não** perde o cadastro: entra `conectada=false` com o
  motivo e o botão "reconectar".

### Medido ao vivo (23/12/2026, depois de escrito) — o que a OLT ensinou ao código

Duas sessões, comandos pontuais (R1): `ao_vivo_smoke` numa OLT por LAN (`show equipment slot` ×2 +
`show equipment ont status pon 1/1/1/1 xml`) e `tl1_ao_vivo` noutra por bastion + túnel local
(`ACT-USER`, `RTRV-ONT` de uma ONT, `RTRV-ALM-ALL`, `LOGOFF;`). Resultado: 13 slots, **128 PONs**,
**11 ONUs**, ONT `online`/`ALCL`, **6 alarmes**; escritas e massiva recusadas como projetado.
Evidência local: `suite-gpon-evidence/v1-ao-vivo-20261223/`.

O que só apareceu no NE de verdade:

| Medição | O que virou código |
|---|---|
| A porta 1023 **não tem login de terminal**: o que se digita é comando TL1. A sequência que autentica é a de 22/12 — duas linhas descartadas (usuário/senha) + **`T`** (escolhe *sessão de login TL1*) → `ACT-USER`. Responder `N`/não mandar `T` → `M 1 DENY ICNV /* No command code entered. */` | `TelnetTl1::conectar` replica a sequência medida (comentário aponta a transcrição) |
| O eco do `ACT-USER` vem em **minúsculas** (`/* act-user */`) | comparação de eco sem caixa (`logar` e `resposta_para`) |
| Um alarme autônomo (`** REPT ALM SECACCESS`, o do próprio login) chegou junto com o comando seguinte e o terminal **engoliu a linha** | `Tl1Transport::conversar` repete a leitura **uma** vez quando não reconhece a resposta (só leitura) |
| Janela de silêncio de 1,5 s cortava antes do prompt T/N; 2,5 s (igual ao script de 22/12) não | `TelnetTl1.quiet = 2500 ms` |
| `M 1 DENY` com `PLNA`/`ICNV` no meio do fluxo é o NE, não o parser: o `T` também entra em sessão de login | idem acima |

### Em aberto (honesto)

- `TelnetTl1` (sessão TL1 viva) **rodou** contra a OLT em 23/12 (ver "Medido ao vivo" acima);
  ficou sem teste ao vivo a janela Tauri contra NE real (cadastro pela tela) e o botão
  "reconectar" depois de sessão caída.
- Contagem de PONs por `fglt-b` = 16 é inferência (LLD 7360 FX v15 + fixture `PON-1-1-5-16`), não
  comando medido.
- O `cargo test --workspace` completo (com a casca Tauri) só fecha no CI (link MSVC); localmente
  valem `cargo test` dos crates std-only e `cargo check -p suite-gpon --tests`.

---

## 2026-12-23 (4) — commit/push automático a cada novidade

**Decisão do dono (23/12/2026):** *"remova essa regra. Quero que atualize o repositório a cada
novidade encontrada."* Cai a regra anterior ("commit/push só com pedido explícito do dono").

Passa a valer: trabalho **verificado** (teste/build rodados) é comitado e empurrado para
`origin/main` na hora, com o CI conferido depois. Continuing: `AGENTS.md` atualizado nos dois
lugares (repo e cópia local). O que **não** muda: nada de segredo no repo (é público), e nada de
comitar estado que não compila.

---

## 2026-12-23 (5) — fonte AMS na tela (porta 9999), só leitura

Canal **novo**, ao lado do telnet (que não mudou): a fonte é o servidor AMS com o usuário do analista.
Isto contraria a SPEC §7 no corte do servidor; a demanda do dono prevalece.

| Regra | Como vale no código (`crates/app/src/ams.rs`) |
|---|---|
| Segredo | `cofre://nokia-ams/<id>/senha`; `fontes_ams.json` sem senha |
| Login | autentica antes de gravar; recusa não grava nada e não se repete (senha salva recusada fica marcada até refazer o cadastro com o mesmo id) |
| Sessão | uma por AMS por execução; no start tenta uma vez; caiu, só volta por "reconectar"; fecha ao reconectar e ao sair |
| Certificado | autoassinado: a impressão SHA-256 do 1º cadastro é fixada; se mudar, a senha não é enviada |
| R1 | busca de ONT só com `neId`; `queryByNeId` barrado pelo gate |

Detalhes e o que não foi medido: `docs/AMS-JMX-RUST.md` ("API de lib") e `docs/DEMANDAS.md`.

---

## 2026-12-23 (6) — nota de build: a casca linka no GNU

Com `src-tauri/Cargo.toml` → `crate-type = ["rlib"]` (só desktop; `cdylib`/`staticlib` são de mobile e
causavam `ld: error: export ordinal too large`) o app compila e abre no `x86_64-pc-windows-gnu`, sem
MSVC. O CI segue com MSVC. **Não voltar o `crate-type`.** Receita (é a do `scripts/suite-gpon.cmd`):

```powershell
$env:PATH = "$env:USERPROFILE\tools\rc-preproc;$env:USERPROFILE\tools\mingw-binutils\mingw64\bin;" + $env:PATH
npm --prefix ui run build
cargo build --release -p suite-gpon --features tauri/custom-protocol -j 1
.\target\release\suite-gpon.exe
```

- `rc-preproc`: shim de `gcc -E` para o `windres` do ícone; `mingw-binutils`: `dlltool`.
- Sem `tauri/custom-protocol` o exe procura a `devUrl` (`127.0.0.1:1420`); build `debug` não serve.
- `-j 1`: com `-j 4` o `rustc` morre com `STATUS_STACK_BUFFER_OVERRUN` numa máquina de 8 GB.

---

## 2026-12-24 — v1: remover/recadastrar fonte e reconexão automática **com freio**

Primeiro dos seis furos do relatório de lacunas do adaptador A que dava para fechar **sem rede**.

| O que | Onde | Como está agora |
|---|---|---|
| remover fonte ao vivo | `Aplicacao::remover_fonte_ao_vivo(id)` | fecha as sessões, tira a config de `fontes_ao_vivo.json` e apaga `cofre://nokia-cli/<id>/cli` e `…/tl1`; falhou cofre ou disco, **nada** muda (dá para repetir) |
| remover fonte AMS | `Aplicacao::remover_fonte_ams(id)` | idem para `fontes_ams.json`, `cofre://nokia-ams/<id>/senha` e a impressão do certificado |
| editar = recadastrar | `adicionar_fonte_ao_vivo` / `adicionar_fonte_ams` com id existente | **substitui** config, segredo e sessão (autentica antes; sem duplicar; segredo antigo sai do cofre) |
| reconexão automática | `Aplicacao::ne(fonte)` → `religar_se_caiu` (ao vivo); `na_sessao` (AMS) | **uma** tentativa na próxima operação, só quando a sessão **já autenticada** caiu. Recusa de login (start, cadastro, "reconectar" ou a própria tentativa) **nunca** arma outra — protege o cool-down ~4 min do NE e o bloqueio do AMS |
| queda x recusa | `CliVigiada` / `Tl1Vigiada` | recusa da R1 não é queda; erro de I/O (ou resposta vazia) é queda e arma a reconexão |

**Fora de propósito:** keep-alive periódico (mandaria comando ao NE sem medição — R1/R2) e `LOGOFF;`
ao remover a fonte (o TL1 fecha sem `LOGOFF` até haver medição).

**Prova:** `cargo test -p gpon-app` 40 → **50** testes (`sessao_que_cai_reconecta_uma_vez_na_proxima_operacao`,
`reconexao_que_falha_nao_se_repete`, `login_recusado_no_start_nao_tenta_sozinho`,
`vigia_marca_queda_de_entrada_e_saida_e_ignora_recusa_da_r1`, `remover_fonte_tira_config_segredos_e_sessao`,
`remocao_recusada_pelo_cofre_nao_muda_nada`, `recadastrar_o_mesmo_id_substitui_config_e_segredos`) e
`gpon-cofre` 7. Tudo com sessão falsa — **NE/AMS reais não exercitados**.

**Aberto (honesto):** queda no meio de uma resposta só aparece na operação seguinte; CLI e TL1
reconectam juntos (cada login CLI gera alarme major no AMS); operação recusada pela trava (export/massiva)
ainda gasta a tentativa antes de recusar.

---

## 2026-12-24 (2) — óptica da ONU e `get_profile` ligados no adaptador A (frente 1)

Do relatório de lacunas do adaptador A: os dois itens que **só dependiam de código + fixture**.

| Operação | Evidência em A | Como ficou |
|---|---|---|
| `get_onu_optical` | **E** (medido 23/12) | `CanonicalCmd::GetOnuOptical { onu }` → `CanonicalResult::Optical(OpticaOnu)`. Um comando por ONU: `show equipment ont optics <rack>/<shelf>/<slot>/<pon>/<ont> xml`, passando pelo gate R1. XML sem `instance` (ONT offline) = `FalhaDoNe` com mensagem honesta, não número inventado. Campos do tipo = exatamente os medidos (`rx_dbm`, `tx_dbm`, `temperatura_c`, `tensao_v`, `laser_bias`, `olt_rx_dbm`), todos `Option`. |
| `get_profile` | `P` | `CanonicalCmd::GetProfile { source, kind, nome }` → `CanonicalResult::Profile(Profile)`. **Sem comando novo**: usa o mesmo `info configure qos profiles bandwidth\|shaper flat` já medido e filtra pelo nome exato; não achou → `NaoEncontrado`. |
| recusa acionável | — | `app::ne::motivo_nao_suportado(op)` diz por que o módulo A não atende (sem comando medido / escrita nunca executada / TL1 sem sessão / AUTHTYPE é da PON…) e aponta `docs/FASE2-MAPA.md`. `falha()` agora é usado em **todos** os caminhos de transporte do app (list_olts, pons, detalhe_olt, list_onus, export, massiva, busca, perfis, auth mode, detalhe da ONU, óptica). |

- Contrato: `CanonicalResult` perdeu `Eq` (a óptica tem `f32`). Id de ONU aceita `ont-` e `ONT-`; rack/shelf vêm do
  próprio id (1/1 no NE medido), não fixos.
- Mock: fixtures do `nokia-7360` respondem as duas operações (só a ONT medida, `ont-1-1-1-1-5`, tem óptica);
  `por_perfil` cobre os 3 perfis (6+58 testes).
- Tauri: `optica_onu(fonte, onu)`, `perfil(fonte, kind, nome)`.

**Prova:** `gpon-transport` 30 → **33** · `gpon-nokia-cli` 17 → **22** · `gpon-app` 40 → 42 (+10 da frente 2 = **52**)
· `mock-ne-nokia` 6+52 → 6+**58** · `cargo check -p suite-gpon --tests` ok (com `tools/rc-preproc` no PATH).

**Aberto:** a óptica **nunca** passou por telnet de verdade — não se sabe o que o NE devolve para ONT offline
(texto em vez de XML cairia em `RespostaInvalida`, a mensagem aparece ao operador). `list_services`,
`get_performance`, histórico de registro, tarefas, backup e `ack/clear_alarm` seguem sem comando medido: agora a
tela diz o motivo, mas o comando só sai de documento oficial (pesquisa R2 de 24/12 achou apenas indício de
terceiro; ver relatório).

---

## 2026-12-24 (3) — ajuda `?` do NE (autorizada) e licenças do AMS: OAD é trial vencida

**Duas leituras ao vivo, autorizadas pelo dono** (nada executado nos comandos, nada escrito).

### Ajuda do CLI (`?`) — 1 login, 1 sessão, 20 consultas, na OLT 7360 `CLND-01`

- **`show equipment ont index sn:<...> : search ONT AID by SN`** existe — a busca de ONT por serial **no NE**
  deixou de ser boato: é comando único, sem varredura (a resposta da ajuda está na transcrição local
  `suite-gpon-evidence/cli-help-20261224/`).
- Confirmadas as famílias para: `show equipment ont interface <AID> [detail|xml]` (+ `info configure equipment
  ont interface <AID> flat`), `show equipment ont operational-data <AID>`, `show equipment ont tc-layer`
  (`olt-side`/`ont-side`/`olt-side-on-demand`), `show software-mngt upload-download|database|upgrade-status`,
  `admin software-mngt database upload|download`, `show vlan …`, `show trouble-shooting statistics …`,
  `show qos … bandwidth-profile|tc-to-qmap`.
- **Armadilha da R1 registrada:** a ajuda mostra `<CR> : execute command` depois de `interface`, `operational-data`
  e `index` — o CLI aceita o comando **sem** AID/serial. É exatamente o que a R1 proíbe; o código só pode mandar
  com AID completo ou `sn:<serial>` completo.
- Nenhum nome `tcont`/`gemport` nos níveis consultados (o NE fala "GEM-based"/`tc-layer`).
- Nada foi executado: **formato de saída, custo e argumentos depois do AID seguem não medidos** — cada comando real
  pede autorização nova (lista em `docs/MEDICAO-PENDENTE-A.md` §2).

### Licenças do AMS (JMX, leitura) — `licenseService.findAllLicenses(false)` → 7 licenças

- **OAD: TRIAL, `oad.Subscribers=3000`, vencida em 13/03/2025** (produto 5529 OAD 9.7.10 está implantado, licença
  não vale). O contador de uso marcava 103.591.
- **IDM: comercial, sem validade**; `hasLicenseForNeRelease("iSAM.6.2")` = true. CORE, APC, iSAM.5.7, iSAM.6.2 e
  ISAM Features: comerciais.
- O `( )` vazio na árvore de licenças (CORE/OAD) é descrição vazia, **não** falta de licença; o ícone vermelho do
  OAD estava certo.
- Consequência: **alarme pelo AMS/OAD não é caminho disponível** hoje; alarme segue no TL1 (`RTRV-ALM-ALL`).

Evidência local: `suite-gpon-evidence/cli-help-20261224/INDEX.md`,
`suite-gpon-evidence/ams-licencas-20261224/INDEX.md`.

---

## 2026-12-24 (4) — busca de ONT por serial **no NE** e dados operacionais da ONT

Depois de medir os comandos reais (autorizados pelo dono em 24/12; 1 login, 1 sessão, 76 s, sem `SARB`),
o que a medição provou virou código.

| O que | Como ficou |
|---|---|
| `find_onu_by_sn` (critério SN) | `show equipment ont index sn:<FABR:serial>` (tabela `ont-search-string \| ont-idx`, `index count : N`). O NE exige o **prefixo do fabricante** (`ALCL:`); serial só com 8 hex ganha `ALCL:` uma vez, forma inválida/vazia não chega ao socket. Com o AID achado, a ONU é lida pela listagem já medida da **PON desse AID** — 2 comandos, 1 PON e 1 AID completos, sem varredura. `Alias`/`Vlan` no NE seguem `NaoSuportado` (alias/descrição mora no AMS) |
| resultado parcial | se a PON não trouxer o AID, devolve `CanonicalResult::OnuParcial { onu, aviso }` em vez de inventar dado |
| dados operacionais | `CanonicalCmd::GetOnuOperationalData` → `CanonicalResult::Operational` com os campos que o NE imprime: `loss-of-signal/of-ack/of-gem`, `ont-disabled`, `ont-inactive`, `dying-gasp`, `ont-olt distance`, `tod-sync`, `last-restart-reason`, `down-reason`. `OnuDto.motivo_queda` passa a ser preenchido (`dying-gasp`) |
| tela | bloco de dados operacionais no detalhe da ONU; **busca por SN habilitada** em fonte ao vivo (antes desabilitada); alias continua explicando que vem do AMS |
| fixtures | `ont_index_sn.txt` e `ont_operational_data.txt` com serial **sintético**, sem nome de cliente e com as linhas de alarme/evento sintéticas (o NE mistura essas linhas na saída — o parser as descarta) |

**O que a medição NÃO deu:** `operational-data` não traz data/hora (só o motivo) → a massiva por hora de queda
segue bloqueada; a **unidade** de `ont-olt distance` (valor `1.8`) não foi provada — aparece cru; `tc-layer`
(contadores PM) não foi executado (a posição do AID exige `current-interval`/`previous-interval` antes);
`show software-mngt upload-download` é um registro de estado (e mostrou `upload-fail` /
`authentication-failed`), não lista de tarefas; `interface detail` e `info configure … flat` não trazem
VLAN/GEM/T-CONT (serviço da ONT fica nos nós de bridge/qos, não medidos).

**Prova:** `gpon-nokia-cli` 22 → **32**, `gpon-transport` 33 → **34**, `gpon-app` 52 → **53**, `mock-ne-nokia`
6+58, `npm run check` 0/0, `npm run build` ok, `cargo check -p suite-gpon --tests` ok.

---

## 2026-12-24 (5) — busca por serial em **todo o servidor AMS** (sem escolher OLT)

Pedido do dono: *"o usuário não precisa saber em qual OLT o SN está"*. Antes, `buscar_ont_ams` recusava
qualquer busca sem OLT. Agora:

| Onde | Como ficou |
|---|---|
| `ams-jmx` | `Cliente::buscar_serial_servidor(serial)` — `SmaService.findCustomers` com `EQUAL bponOntSerialNumber` e **sem** `neIds` (caminho medido ao vivo em 23/12/2026: 1 ONT, ~6 s). Reusa `busca::mensagem`/`busca::achados` (o mesmo que o `ams-probe --find` já usava); **não** usa `queryData` sem `neIds` (varredura, custo não medido — R1). `Ocorrencia` → `Achado`: o `elementNr` do moid entra como atributo próprio (id interno do NE no AMS, **não** é o `neId`) |
| `gpon-app` | `buscar_ont_ams(fonte, ne_id: None, "serial", valor)` → busca no servidor; **alias sem OLT continua recusado** com motivo (o `LIKE` por `bponOntSubscriberId1/2` só foi medido com `neIds=[n]`). `BuscaAmsDto.ne_id` e `.olt` passaram a `Option` — na busca do servidor `olt = None` e cada item traz o que o AMS deu |
| tela | a busca por **serial** funciona no servidor AMS sem OLT (título "em todo o servidor"); resultado ganha a coluna **OLT** quando a busca é ampla (`friendlyName` → nome do NE; sem ele, `NE elementNr N`); alias continua pedindo a OLT e explica |

**Prova:** `ams-jmx` 73 → **76** (`busca_no_servidor_usa_find_customers_e_recusa_serial_ruim_antes_do_fio`),
`gpon-app` 53 (`busca_serial_no_servidor_nao_exige_olt_e_alias_exige`, que também confere que a busca ampla
**não** lista NEs antes: `login a`, `servidor TESTE0000001`), `npm run check` 0/0, `npm run build` ok,
`cargo check -p suite-gpon --tests` ok.

**Aberto / não testado:** a busca ampla não foi exercitada contra o AMS real por este código (o caminho é o
medido em 23/12, mas quem rodou foi o PoC); o `friendlyName` no retorno do `findCustomers` não foi observado —
por isso a tela cai no `elementNr` quando ele não vier; `elementNr` → `neId`/nome do NE segue sem mapeamento.

---

## 2026-12-24 (6) — busca por serial em todo o servidor AMS: **provada ao vivo** (1 sessão)

Com o caminho real do app (`ams_smoke`, cofre em memória, 1 login, 1 sessão, fechada no fim), contra o AMS
9.7 da rede (host interno):

```
login ok
listar_olts: 57 NE(s)
buscar_ont (serial) em todo o servidor: 1 resultado(s)
    moid: /elementNr=149/rackNr=1/subrackNr=1/slotNr=6/portNr=1/ontNr=122
    serial: <serial>   elementNr: 149
detalhe_ont:
    alias1: <designador do cliente>   locId: WILDCARD
```

- **Funciona**: serial → 1 ONT, sem escolher OLT, via `findCustomers` sem `neIds` (~segundos).
- O `findCustomers` **não** devolve `friendlyName` — por isso a tela mostra `NE interno <elementNr> (nome a
  mapear)`; o mapeamento `elementNr` → nome/`neId` do NE **continua aberto**.
- Achado de passagem: o **detalhe por moid funciona** (devolveu `alias1`/`locId`), o que estava registrado como
  "formato não medido" em `docs/DEMANDAS.md` — atualizar lá quando a próxima rodada tocar do canal AMS.
- `ams_smoke --sn <serial>` sem `--ne` passa a exercitar exatamente esse caminho (antes só buscava dentro de um NE).

---

## 2026-12-24 (7) — nome da OLT na busca ampla (`elementNr` → NE) e listagem por Lab consertada

### `elementNr` → NE (2 sessões JMX de leitura, autorizadas)

O `elementNr` do `moid` **é o id do agente**, não do NE (no jar do cliente, `Agent.getMObjectId()` monta
`/elementNr=<id>`; `Ne.getMObjectId()` monta `/neNr=<neId>`).

| MBean | Leitura |
|---|---|
| `application.nemgr:service=neListService` | `findAgentParent(<elementNr>)` → `/neNr=<neId>` |
| `findNeInformation(<neId>)` | agente principal do NE (o 150 é o IHUB do mesmo NE) |
| `getNeNamesCache` | `<neId>` → nome |

- **Provado ao vivo** com o caminho real do app: `ams_smoke --sn <serial>` sem `--ne` → 1 ONT,
  `OLT: <NE> (neId 81)`.
- Código: `ams-jmx::Cliente::ne_do_agente` (`findAgentParent` → `neNr`), campo `olt` no DTO com cache por
  sessão, coluna OLT da busca ampla mostrando o nome; sem resposta do AMS a busca continua valendo.
- Testes: `ams-jmx` 76 → **79**, `gpon-app` 53 → **56**.

### Listagem por Lab — defeito grave na tela

Os três labs (`lab-nokia-7360`, `lab-ma5800`, `lab-ma5600t`) têm a PON **`1/1/1/1`** e a tela guardava as ONUs
só por `rack/slot/porta`, sem a fonte: abrir a mesma PON num lab Huawei mostrava as 11 ONUs do Nokia.

| Correção | Prova |
|---|---|
| cache de ONUs/PONs/árvore passa a incluir a **fonte** (e a consulta de OLT/PON usa o lab certo) | `pon_de_mesmo_caminho_nao_mistura_labs` + `filtros.test.mjs` |
| trocar de lab limpa PON/ONU/busca/alarmes do anterior | `svelte-check` + build |
| perfis oferecidos conforme o módulo (C: line, dba, onu_type) | `filtros.test.mjs` |
| `mac` no detalhe da ONU (`OnuDto.mac`) | `cada_lab_lista_da_fonte_ao_detalhe_da_onu` |
| indicador A/B/C/D do topo (marcava sempre A); "+N ONU(s)" na árvore; tecnologia/admin/split no cabeçalho da PON; vendor e "não informado"; PON vazia sem o aviso de hora de queda | `svelte-check` + build |
| teste de conexão do módulo C dizia medir o "servidor AMS" | `test_connectivity_traz_a_ressalva_p3_do_modulo_a` |

**Aberto:** a tela não foi vista rodando depois do conserto (falta abrir o app e passar pelos três labs na mesma
PON); óptica e dados operacionais no módulo C não existem na fixture e a tela mostra erro em vez de "não
informado" (deixado assim, de propósito); modo de autenticação do módulo C é deduzido pelo mock (fixture não tem
o campo).

---

## 2026-12-24 (8) — três critérios da §7.3 fechados offline: replay do CLI, selo+paleta, p95 e cobertura

Três frentes delegadas em paralelo (worktrees, nada em NE/AMS). Merge feito pelo coordenador,
testes re-rodados na `main`.

| Frente | Entrega | Prova |
|---|---|---|
| replay do canal CLI | `crates/nokia-cli/src/replay.rs` (`ReplaySessao` implementa `SessaoCli`, o mesmo ponto do telnet 23): o `CliTransport` e o `AdaptadorA` rodam inteiros com as fixtures, com o gate R1 valendo. Comando casa por **igualdade exata**; sem fixture = erro, não resposta vazia. Comentário no arquivo lista comando → fixture | `gpon-nokia-cli` 32 → **44** (12 de integração, `tests/replay.rs`) |
| UI: selo de origem | `ui/scripts/badge.test.mjs` roda **dentro do build** (`test:selo`) e falha se algum bloco de resultado renderizar dado de módulo sem `origem(...)`; 5 blocos que estavam sem selo foram corrigidos | build: *selo de origem: 63 blocos em 5 arquivos* |
| UI: paleta `Ctrl+K` | `ui/src/lib/Paleta.svelte` + `paleta.ts`: as 33 operações canônicas (30 no manifesto), módulo e nível, busca, teclado e `Esc`; a mensagem que dizia "a paleta Ctrl+K ainda não existe" aponta para ela. `paleta.test.mjs` falha se uma operação do manifesto ficar sem entrada | `npm run check` 0/0 · `npm run build` ok · testes de `ui/scripts` 2 → **4 arquivos** |
| critério numérico §7.3(c) | `crates/transport/tests/p95_listagem_512.rs`: listagem de 512 ONUs no `InMemoryTransport`, 200 iterações + 10 de aquecimento, percentil *nearest-rank* | **release: p95 ≈ 2 ms** (SN 1,741 · última queda 2,044; p50 ~1,4–1,6 ms) contra meta de 3 s. Debug: 6,8 ms (SN) |
| cobertura das 33 | `crates/transport/tests/cobertura_33.rs`: imprime a tabela 33 × classificação e falha se aparecer operação sem classe | 14 com variante · 4 escritas travadas pela guarda · 13 `NaoSuportado` **com motivo** · **2 sem classificação**: `discover_ne`, `set_source_credentials` (declaradas em `LACUNAS_CONHECIDAS`; o app cadastra fonte fora do `CanonicalCmd`) |

- `export_inventory` era recusado no NE ao vivo **sem texto de motivo** — ganhou braço em
  `app::ne::motivo_nao_suportado` (varredura de PONs, R1; o caminho previsto é o AMS).
- São **19** variantes de `CanonicalCmd` cobrindo 18 operações (a contagem anterior de 18 estava errada;
  `GetOnu` usa `GetOnu + GetOnuOperationalData`).
- Contagens na `main` depois do merge: `gpon-app` 56 · `gpon-transport` **37** · `gpon-nokia-cli` **44**
  · `gpon-domain` 32 · `tl1` 32 · `cofre` 7 · `mock-ne-nokia` 6+58 · `npm run check` 0/0 · build ok
  (18 arquivos, nenhuma animação) · `cargo check -p suite-gpon --tests` ok.

**Aberto (honesto):** o p95 é **em memória** — não cobre NE, CLI/XML, IPC do Tauri nem tela; o p95 de
campo (512 ONUs sem varredura) continua pendente. A paleta e os selos novos não foram vistos na janela
(no modo demo a paleta abre sem lista, como a matriz, porque as operações vêm do núcleo). A auditoria do
selo é estática: cobre `<table>`, `<dl>`, `{#each}` e leituras de `.dto`, e não pega um dado solto num
`<div>`. O replay usa fixtures sintéticas: nas fixtures o índice `sn:` devolve ONU de serial diferente do
listado na PON (no NE real só ocorreria se a ONT mudasse entre os dois comandos). `test_connectivity`,
`get_onu_auth_mode`, `export_inventory` e as 4 escritas **têm variante e ainda assim são recusados** pelo
adaptador A — "ter variante" não é "o A atende".

---

## 2026-12-24 (9) — ONU completa: dados do NE, auditoria do AMS, contadores TC, sessão do AMS

Quatro frentes delegadas (worktrees; nada escrito em equipamento) e quatro medições autorizadas.

| Entrega | O que é | Prova |
|---|---|---|
| **dados da ONU no NE** | parsers de `show equipment ont interface <AID> detail` e `info configure equipment ont interface <AID> flat`; `OnuDto` ganha `ficha` (27 campos: vendor, eqpt-ver-num, sw-ver-act/psv, act-ont-type, admin-state, actual-us-rate, planned-us-rate, num-tconts, template, cfgfile1/2, fec-up, subsloc-id…); abrir a ONU **carrega óptica e dados operacionais sozinho** (1 AID por abertura) e mostra **Operational Status / Down reason / RX / TX** no topo | `gpon-nokia-cli` 44, `gpon-app` 59 |
| **auditoria campo × canal** | `docs/ONU-CAMPOS.md`: para cada campo, o que o NE dá, o que o AMS dá e o que a tela mostra. **O AMS não tem RX/TX/down reason** (os 132 atributos SMA são cadastro); o painel do AMS passou a pedir IP de gerência, MAC (EPON) e logical auth ID e agrupa o resto por família | `ams-jmx` 80, `gpon-app` 59 |
| **`get_performance`** | `CanonicalCmd::GetPerformance` → `show equipment ont tc-layer ont-side current-interval <AID>` (só o **intervalo corrente**; o NE não informa duração/início) → bloco "Contadores TC" no detalhe da ONU | `gpon-nokia-cli` 50, `transport` 37, `gpon-app` 59, `mock` 60 |
| **sessão do AMS** | login automático sem beco sem saída (motivo antigo não bloqueia), recusa por **limite de sessões** não marca a senha como recusada, uma sessão por servidor reusada na troca, fechamento limpo ao sair, mensagem com o texto que o AMS devolveu | `ams-jmx` 81, `gpon-app` 64 |
| **medições (autorizadas)** | `get_performance` medido; `upgrade-status` existe mas veio `count : 0`; `oswp 1/2` = pacotes de software (o **ativo, índice 2, está `un-committed`**); FDB da ONU: `show vlan bridge-port-fdb 1/1/1/1/9/14/1` (campos `port | vlan-id | mac | fdb-id | status | vmac`, sem idade); `info configure bridge port <AID>/<uni>` = vlan-id/pvid/l2fwder-vlan/tag/max-unicast-mac. **`info configure qos interface ont ?` travou 2×** — não repetir | `suite-gpon-evidence/cli-servico-pm*`, `cli-fdb-20261224`, `cli-bridge-port-20261224` |

**Decisões do dono (24/12):** medições autorizadas (feitas em parte); **hora de queda fora do escopo**
(massiva fica desligada); **sem escrita e sem Fase 2** — foco em amadurecer o Nokia AMS; verificação
visual na janela depois.

**Aberto:** abrir a ONU agora dispara 4–5 comandos (~20 s) — é o preço de mostrar tudo; Operational
Status vem da listagem da PON (o "ler de novo" não o atualiza); `list_services` (VLAN/GEM/T-CONT/perfil)
ainda sem comando medido; o **índice UNI** de uma ONT não é informado por comando conhecido (o `/14/1`
foi inferido pelo tipo `hgu`) — por isso o FDB ainda não vira tela; `test_connectivity`,
`get_onu_auth_mode` e `export_inventory` têm variante e o adaptador A recusa; a mensagem de recusa do
AMS por limite de sessões **não foi vista ao vivo** (só o tratamento no código).

---

## 2026-12-24 (10) — navegação PON > ONU com o servidor AMS real

O dono: *"hoje só dá pra ver o cliente se eu souber o SN dele, não dá pra consultar nem navegar
pela PON"*. A árvore PON/ONU só existia no canal ao vivo/mock; o canal AMS não tinha "listar as
ONTs de um NE".

### O que foi medido (AMS 10.99.1.86, 1 login, leitura, neId 81 = `IGGR-01`)

| Consulta | Resultado |
|---|---|
| `queryData` de ONT com `LIKE %` | **0 linhas** em 72 ms — o `%` é literal (não é curinga) |
| `queryData` de ONT **sem condição**, `neIds=[81]`, teto 4096 | 4096 linhas (teto), 1,28 MB, 1,95 s |
| idem, teto **16384** | **4328 ONTs (lista completa, `no_teto: false`), 1,35 MB, 1,66 s**, 112 PONs (LT1–LT7 × 16) |
| campos por ONT | `moid`, `serial`, `alias1` (4245), `alias2` (4230), `locId` — todos com 4328 |
| `moid` → posição | **PON = `portNr`**, **LT = `slotNr` − 2** (confirmado: slot 3→LT1 … slot 9→LT7) |
| FDB pelo AMS (`gponL2VlanPortVlanCurrentMac` + `extendUserPortFdbUserAddress`, `neIds=[81]`) | **6559 linhas, 3,43 MB, 3,9 s** — mas o `moid` é `/elementNr=149/…/slotNr=3/portNr=1/ontVlanNr=0/macAddress=X`: **não tem `ontNr`** e nenhuma linha amarra à ONT (`ONTs distintas 0`). O FDB do AMS é **por PON/VLAN**, não por ONU |

### O que entrou no código

| Onde | Como ficou |
|---|---|
| `crates/ams-jmx/src/lista.rs` | `Cliente::listar_onts_do_ne(ne_id)` (`queryData` sem condição), teto `MAX_LINHAS_NE = 16384`; lista marcada como **parcial** quando enche o teto pedido **ou** quando o AMS corta pelo `m_limit` do `m_pagingInfo` |
| `crates/app` + `src-tauri` | `listar_onts_ams(fonte, ne_id)` (comando Tauri) |
| `ui` (`PainelAms.svelte`, `ams.svelte.ts`, `ipc.ts`) | botão explícito **"carregar ONUs da OLT"** (consulta de ~1,4 MB — não carrega sozinho); navegação **LT → PON → ONUs** com SN, alias 1, alias 2, locId; clique abre o detalhe da ONT; aviso de **lista parcial**; distingue "PON sem ONU" de "PON não carregada" |
| sonda | `ams_smoke --listar-onts --ne <id>` (roda o caminho real do app fora da janela) |

**Prova:** `ams-jmx` 86+3 → **87+3** · `gpon-app` 65 → **70** · `cargo check -p suite-gpon --tests` ok
· `npm run check` 0/0 · `npm run build` ok (73 blocos com selo).

**Aberto (honesto):** `LT = slotNr − 2` foi medido **só neste chassi** (a tela avisa que a LT foi
calculada); o FDB do AMS é por PON/VLAN e **não** diz de qual ONU é o MAC — só o CLI dá MAC por ONT
(`show vlan bridge-port-fdb <AID>/<slot>/<porta>`, exige o índice UNI, que o NE não informa por
comando conhecido); `ng2Ont` fica fora da listagem; o `m_pagingInfo` traz `m_limit` e um cursor
(`m_pageInfo`) que não foi usado (não precisou: 4328 < 16384); abrir uma OLT grande custa ~2,5 s e
~4,8 MB de tráfego AMS; a tela ainda não foi vista rodando (item E do dono).

## 2026-12-25 — inventário AMS na árvore do laboratório (o botão sai)

O dono: *“o inventário com as OLTs reais ainda não está exibindo corretamente… como o inventário de
laboratório; PON não deve precisar apertar um botão para listar os equipamentos”*.

### O que mudou

| Onde | Como ficou |
|---|---|
| `ui/src/lib/ams-arvore.ts` (novo) | função pura `hierarquiaAms(lista)` → `Rack > Subrack > Slot(LT) > PON > ONU` + `semPosicao`; `caminhoPonAms` (`1/1/lt/pon`). `rack`/`subrack` nulos (o `friendlyName` nem sempre vem) viram **1**: o 5520 é 1/1 e o `moid` medido traz `rackNr=1/subrackNr=1` |
| `ui/src/lib/ams.svelte.ts` | `ams.pon`, `ams.ont` (a escolha mora no estado do servidor, não no painel), `escolherOlt(o)` **já carrega as ONUs** (`garantirOnus`), `selecionarPon`, `selecionarOnt`. Sem `$effect` disparando consulta: a carga é gesto (clique na OLT). Recarregar a mesma OLT mantém a PON aberta |
| `ui/src/routes/+page.svelte` | árvore do servidor AMS agora desce `OLT > Rack > Subrack > Slot > PON > ONU` (8 ONUs + “+N na tabela”, igual ao laboratório); clique na PON seleciona, clique na ONU abre o detalhe |
| `ui/src/lib/PainelAms.svelte` | saem o grid `LT > PON` e o botão “carregar ONUs da OLT”; fica a **tela da PON** escolhida (`PON 1/1/1/2 · NOF-01`, tabela ONT/SN/alias 1/alias 2/locId/moid, clique abre o detalhe pelo `moid`) + busca por serial. “PON sem ONU” e “PON não carregada” continuam distintas |
| `ui/scripts/ams-arvore.test.mjs` (novo) | 8 casos em node puro (importa o `.ts` com `--experimental-strip-types`), no `npm run build` como `test:ams` |

**Tarefa dividida com o Claude** (worktree do mesmo repo): o estado + a função pura + o teste ficaram
com ele; a árvore no `+page.svelte` e a tela da PON no `PainelAms` ficaram com o Hermes. Contrato
fechado antes de despachar; ele não tocou nos arquivos do orquestrador.

### Prova

- `npm run check` → **0 errors / 0 warnings**; `npm run test:ams` → 8 casos; `npm run build` ok
  (auditoria do selo: 0 problemas — `{@render origem}` dentro do snippet da tabela e do bloco de OLT).
- **Visto rodando** (app release, servidor Sumicity real, leitura, nenhuma escrita):
  árvore `Sumicity > NOF-01 (neId 1) > Rack 1 > Subrack 1 > Slot 1 > PON 1..16` com contagem por PON,
  ONUs carregadas **sem botão** (3865 ONUs), PON 2 aberta com 20 registros (ONT 6 = ALCL…60A,
  `isa_731760`), clique na ONU → ficha “lido pelo moid” (serial, alias 1, alias 2, loc id).
  Os números batem com o print do dono (Slot 1 = LT1: PON 1=9, PON 2=20; Slot 2: PON 1=42, PON 2=76).

### Aberto (honesto)

- O AMS **não tem** estado operacional (online/offline, last down/up, motivo) nessa consulta: a
  tabela da PON do AMS mostra o **cadastro** (SN, alias 1/2, locId, moid), não as colunas do NE.
- O rótulo da árvore é `Slot N` com N = `LT` (`slotNr − 2`), não o slot físico; `rack`/`subrack`
  viram 1 quando o `friendlyName` não vem.
- Não visto na tela: PON `sem ONU`, PON `não carregada` e nó “sem LT/PON” (cobertos só pelos testes
  de unidade/fixtures); a tabela rola na horizontal para chegar a `locId`/`moid`.
- O aviso `fonte AMS 'mob' sem sessão: credencial ausente no cofre` é de **fonte ao vivo** (NE), não
  do servidor NM — o servidor Sumicity conectou e leu normalmente.

## 2026-12-25 (2) — SN na barra do topo consulta todas as OLTs

O dono: *“o certo é o usuário não saber qual OLT e consultar em todas até retornar seu equipamento
na OLT correta”*. Antes a barra exigia uma fonte escolhida e só olhava nela.

### O que mudou

| Onde | Como ficou |
|---|---|
| `crates/app/src/ne.rs` | `busca_em_todas_de`: fontes **em sequência**, na ordem do cadastro, **para na primeira** que devolver a ONU. `busca_de` (uma fonte) segue, pelo mesmo `buscar_no_ne` |
| fixtures de laboratório | **dado de laboratório não compete com OLT real**: com ao menos uma fonte ao vivo cadastrada (mesmo sem sessão), só as ao vivo são percorridas e contadas; sem nenhuma ao vivo (demo/lab), todas |
| R1 | por fonte, só o que a busca de uma fonte já gasta (1 `ont index`; + 1 PON do AID onde achar). Fonte sem sessão **não** abre login, nem a reconexão automática pendente |
| resultado | `achada_em` (rótulo, host, id), `consultadas`, `nao_consultadas` com motivo. Sem sessão, recusa e erro **não** contam como “não achou” |
| critério | só SN; alias/VLAN continuam na fonte escolhida (e recusados no NE ao vivo) |
| `src-tauri` / `ui` | comando `buscar_onu_em_todas` (`async`, fora da thread da janela); coluna “OLT / fonte”; clicar seleciona a fonte onde achou; um clique/Enter repetido não abre segunda volta |

### Prova

Só com mock/replay (`cargo test`, `scripts/verificar.sh`, `npm run check`): contagem de comandos por
OLT (1 / 2 / 0 quando a segunda acha) e nenhum login com sessão caída. Com uma fonte ao vivo mais as
fixtures, só a ao vivo aparece em `consultadas`/`nao_consultadas`, mesmo para um SN que a fixture tem
(`busca_geral_com_olt_ao_vivo_ignora_as_fixtures`).

### Aberto

- **Não provado em NE real** nem visto na tela.
- Sessão caída aparece como não consultada; quem reconecta é o operador (ou a próxima operação na
  própria fonte).
- Não há cancelar nem progresso por OLT: com muitas OLTs ou NE mudo a resposta demora.
- O formato do NE para serial **inexistente** (`index count : 0`) é o que o parser aceita; não há
  transcrição medida desse caso. Se o NE responder de outro jeito, a OLT sai como não consultada.

---

## 2026-12-25 (3) — a barra do topo é o único campo de busca e consulta o AMS

O dono buscou um SN na barra do topo (`0 resultado(s)`) e achou o mesmo SN no campo de dentro do
painel do servidor AMS: a barra não consultava o AMS. Decisão dele (25/12): **um só campo de busca**,
o do topo, consultando o servidor AMS e as fontes NE.

### O que mudou

| Onde | Como ficou |
|---|---|
| `crates/app/src/busca.rs` (novo) | `busca_geral_de`: SN no **servidor AMS** escolhido (`ne_id = None`); achou, **nenhum comando em NE**; senão, as fontes NE em sequência (`busca_nas_fontes`). Contabilidade única de consultadas / não consultadas |
| AMS sem sessão | não consultado, com o motivo do app; vale a regra de 24/12 (**uma** tentativa de login por gesto, nunca com senha recusada) |
| AMS não escolhido | percorre os servidores AMS cadastrados, na ordem, parando no primeiro que acha — ver 2026-12-25 (4) |
| laboratório | com AMS cadastrado **ou** OLT ao vivo, as fixtures ficam de fora |
| SN só com 8 hex | ganha `ALCL` também no AMS (regra que o NE já tinha) |
| posição | o `findCustomers` não manda `friendlyName`: vem do `moid` (`slotNr − 2` = LT), marcada “(pelo moid)”; medido só num chassi |
| tela | tabela única na barra do topo (OLT de origem, SN, alias, caminho/posição, estado). Resultado AMS abre no painel do servidor (carrega a OLT e marca a ONT; fora da lista, detalhe pelo `moid`); resultado NE abre a ONU como antes |
| `PainelAms.svelte` | **saiu** o bloco “buscar ONT em todo o servidor” |
| `src-tauri` | um comando, `buscar_geral`; saíram `buscar_onu`, `buscar_onu_em_todas` e `buscar_ont_ams` (o núcleo segue com `buscar_ont_ams`) |

### ALIAS

Vem do AMS e **exige a OLT escolhida na árvore** (`neIds=[n]`, caminho medido em 24/12). A barra diz
isso no próprio campo. **Não** foi implementada a volta pelas OLTs do servidor: seriam 57 NEs × 2
consultas (alias 1 e alias 2) = até 114 consultas num servidor de produção, o `LIKE` com trecho que
casa nunca teve o custo medido e a R1 proíbe varrer várias OLTs sem autorização. Nenhuma consulta ao
AMS foi feita nesta rodada. Sem servidor NM escolhido, alias continua na fonte de laboratório.
VLAN segue indisponível.

### Aberto

- **Não visto na tela nem provado no AMS/NE real** (só testes com AMS de mentira e replay).
- ALIAS no servidor inteiro: depende de o dono autorizar a medição (uma OLT primeiro, com o tempo
  anotado) ou de achar consulta sem `neIds` documentada.
- Não há cancelar nem progresso durante a busca.

---

## 2026-12-25 (4) — busca por SN sem servidor NM escolhido percorre todos os AMS cadastrados

Visto na tela depois da (3): com o seletor "servidor NM" em branco (estado de quem abre o app), a
busca por SN respondia **"não escolhido no seletor servidor NM"** e não consultava nada — nem o
AMS cadastrado, nem as OLTs. O dono: o operador não deve precisar escolher onde procurar.

| Onde | Como ficou |
|---|---|
| `crates/app/src/busca.rs` → `por_sn` | sem escolha no seletor, percorre os **servidores AMS cadastrados**, na ordem do cadastro, um `findCustomers` por servidor, **parando no primeiro que devolver a ONT**; servidor que não responde entra em `nao_consultadas` com o motivo e os seguintes seguem. Com servidor escolhido, nada mudou (só ele) |
| testes | `sn_sem_servidor_escolhido_percorre_os_ams_cadastrados_na_ordem` (1º acha → 2º nem é consultado; nenhum acha → os dois, na ordem) e o caso do `sn_nao_achado_...` ajustado. `gpon-app` 85 → **86** |

**Aberto:** segue valendo o da (3) — ALIAS exige OLT, nada visto com AMS/NE real nesta rodada, sem
cancelar/progresso durante a busca.
