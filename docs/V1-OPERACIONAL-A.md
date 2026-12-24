# v1 operacional — leitura ao vivo na OLT Nokia 7360 (módulo A)

Decisão do dono (23/12/2026, registrada em `docs/DECISOES.md`): a primeira versão operacional sai
com **leitura ao vivo** em Nokia; escritas e a análise de massiva por hora de queda ficam para
depois. Os outros NEs (B/C/D) continuam só no mock.

## Escopo

| Entra | Não entra (v1) |
|---|---|
| Cadastro de fonte real pela tela (host, OLT, usuário/senha CLI e TL1) | Escritas (`reset_onu`, `set_onu_description`, `authorize_onu`, `deauthorize_onu`) |
| Árvore NE > Rack > Subrack > Slot > PON > ONU, sob demanda | Análise de massiva por hora de queda (o NE não informa hora de queda) |
| PON: lista de ONUs (`list_onus` por PON), detalhe da ONU (`get_onu`), detalhe da OLT | Busca por ALIAS/descrição no NE (alias vive no AMS), export de inventário |
| Alarmes (`list_alarms`) | `list_services` / `get_performance` / histórico de registro / tarefas / backup (sem comando medido — a tela diz o motivo; ver `docs/MEDICAO-PENDENTE-A.md`) |
| Óptica da ONU (`get_onu_optical`, 24/12) e `get_profile` (mesma fonte de `list_profiles`) | Remoção de fixture embutida (as ao vivo e AMS já podem ser removidas) |
| Teste de login no cadastro + "reconectar" | |
| Remover e editar (recadastrar) fonte ao vivo e servidor AMS (24/12) | |
| Reconexão automática: **uma** tentativa na próxima operação quando a sessão já autenticada cai (nunca após recusa de login) | |

## Entradas

`FonteAoVivoEntrada` (tela → `adicionar_fonte_ao_vivo`):

| Campo | Regra |
|---|---|
| `id` | obrigatório; `[a-z0-9-_.]`, vira minúsculo, máx. 40. Entra na referência do cofre |
| `rotulo`, `host`, `olt_id` | obrigatórios |
| `olt_modelo` | opcional (padrão `7360 ISAM FX`) |
| `cli_usuario`, `cli_senha` | obrigatórios (telnet **23**, CLI — medido 23/12/2026) |
| `tl1_usuario`, `tl1_senha` | opcionais e em par: um sem o outro é recusado. `SUPERUSER` + senha TL1 (telnet **1023**), com `ACT-USER` |

## Fluxo e estados

1. `adicionar_fonte_ao_vivo` autentica **antes** de gravar: `conectar_tcp` com prazo (8 s) → login
   CLI → (se houver) login TL1. No TL1 a porta 1023 é terminal puro: a sequência medida é splash,
   linhas de usuário/senha (descartadas pelo NE), **`T`** (sessão de login TL1) e `ACT-USER`;
   sem o `T` o NE responde `ICNV`. Login recusado = erro, **nada** é gravado no cofre.
2. Autenticado: senha CLI em `cofre://nokia-cli/<id>/cli`, senha TL1 em `…/tl1` (keyring do SO);
   config **sem segredo** em `<dados do app>/fontes_ao_vivo.json`.
3. Sessões ficam abertas no processo e são reusadas (cada login CLI gera alarme major no AMS;
   login errado impõe cool-down ~4 min).
4. No start: `fontes_ao_vivo.json` é relido e cada fonte tenta reconectar.

| Estado | `FonteDto` | Efeito na tela |
|---|---|---|
| conectada | `ao_vivo=true, conectada=true` | leitura liberada |
| sem sessão | `conectada=false, motivo=<texto>` | badge "sem sessão", botão "reconectar", `avisos_fontes` no topo; operações falham com o motivo |

## Operações no NE real (canal e evidência)

| Operação | Canal | Comando | Evidência |
|---|---|---|---|
| `list_sources` | — | cadastro da fonte | — |
| `list_olts` | — | devolve o NE cadastrado (não existe listagem no NE) | `P` |
| `get_olt_info` | CLI 23 | `show equipment slot` | medido 23/12 |
| `list_pon_ports` | CLI 23 | `show equipment slot` (`lt:r/s/slot` `fglt-b` disponível × 16 PON) | LLD 7360 FX v15 `configure pon interface 1/1/w/[1...16]` + fixture `PON-1-1-5-16` |
| `list_onus` | CLI 23 | `show equipment ont status pon <r>/<sr>/<slot>/<pon> xml` | medido 23/12 (11 ONTs em 1/1/1/1; buracos de OID) |
| `get_onu` | TL1 1023 | `RTRV-ONT::ONT-r-s-slot-pon-ont::;` (exige `ACT-USER`) | medido 22/12, fixture `rtrv_ont.txt` |
| `list_alarms` | TL1 1023 | `RTRV-ALM-ALL::ALL:::MN,,NSA;` (exceção medida da R1) | medido 22/12, fixture `rtrv_alm_all.txt` |
| `list_profiles` | CLI 23 | `info configure qos profiles bandwidth|shaper flat` | medido 23/12 |
| `get_profile` | CLI 23 | mesma fonte, filtrada pelo nome exato (24/12; sem comando novo) | fixture + teste `get_profile_acha_pelo_nome_exato_ou_diz_que_nao_achou` |
| `get_onu_optical` | CLI 23 | `show equipment ont optics <rack>/<shelf>/<slot>/<pon>/<ont> xml` | medido 23/12; ligado em 24/12 (contrato, transporte, app, tela); XML sem `instance` = `FalhaDoNe` |
| `find_onu_by_sn` (critério SN) | CLI 23 | `show equipment ont index sn:<FABR:serial>` **+** `show equipment ont status pon <pon> xml` do AID achado (2 comandos, 1 PON) | medido 24/12; `index count : N`; alias/vlan seguem `NaoSuportado` |
| dados operacionais da ONT | CLI 23 | `show equipment ont operational-data <AID>` (`down-reason`, `last-restart-reason`, distância crua, flags) | medido 24/12; preenche `motivo_queda` |
| `export_inventory`, `get_onu_auth_mode` | — | `NaoSuportado` | export exigiria varrer PONs (R1) / `AUTHTYPE` é da PON |
| 4 escritas | — | `NaoSuportado` + recusa explícita | playbook documentado, nunca executado |

Id da ONU no adaptador A ao vivo: `ont-<rack>-<shelf>-<slot>-<pon>-<ont>` (o mesmo do CLI; o TL1
traduz para `ONT-…` na hora do comando).

## Limites honestos (o que o NE não informa / não foi medido)

- **Hora de queda, hora de retorno e motivo** ficam `null` no NE ao vivo: o XML por PON não traz
  isso. A tela escreve "não informado" e a massiva está desligada.
- **Serial, uptime e temperatura** da OLT ficam `null`: `show equipment slot` não os traz.
- **Contagem de ONUs por PON** (`PonDto.onus`) é `0` = "não informado"; a tela esconde a contagem
  no NE ao vivo (contar exigiria uma consulta por PON — R1).
- **`connect_timeout` de 8 s**: host fora do ar não trava a janela no start.
- **`GET / PON ports`**: 16 portas por `fglt-b` é inferência de documento (LLD) + fixture; nenhum
  comando do NE lista PONs.

## R1 (regra de execução) no adaptador ao vivo

- `comando_permitido` (CLI) e `recusar_varredura` (TL1) recusam `::ALL::`, `*` e
  `show pon unprovision-onu` antes de qualquer byte ir ao socket.
- `list_onus` sem PON é `NaoSuportado` (não varre PONs).
- `list_pon_ports` deriva da tabela de slots: **um comando**, sem laço por PON.

## Prova — offline e ao vivo

**Offline (nesta máquina):**

- `cargo test -p gpon-tl1` — sessão/transporte TL1 sobre as transcrições reais (32 testes).
- `cargo test -p gpon-nokia-cli` — `ListPonPorts`, `AdaptadorA` (CLI × TL1 por operação) (17).
- `cargo test -p gpon-app` — escrita/massiva recusadas no NE ao vivo, fonte sem sessão, cofre,
  trava de escrita (26).
- `npm run build` + `npm run check` na UI (lint anti-animação, filtros, svelte-check).

**Ao vivo (23/12/2026, R1: comandos pontuais; evidência local `suite-gpon-evidence/v1-ao-vivo-20261223/`):**

| Bin | Alvo | Resultado |
|---|---|---|
| `cargo run -p gpon-app --bin ao_vivo_smoke -- --host <olt> --usuario isadmin` (`NOKIA_CLI_SENHA` do cofre) | OLT 7360 na LAN, telnet 23 | 1 sessão: `get_olt_info` slots=13 (serial/uptime `null`), `list_pon_ports` **128**, `list_onus 1/1/1/1` **11 ONU(s)**, travas de escrita/massiva recusadas; 9,8 s |
| `cargo run -p gpon-tl1 --bin tl1_ao_vivo -- --host <ip> --aid ONT-1-1-5-16-5` (`NOKIA_TL1_SENHA`) via bastion + túnel local | OLT 7360 de campo (1023) | `ACT-USER` COMPLD; `RTRV-ONT` → `ont-1-1-5-16-5` pon 1/1/5/16 `online` `ALCL`; `RTRV-ALM-ALL` → **6 alarmes**; `LOGOFF;`; 35 s |

O que o NE real ensinou (virou código): login TL1 exige `T` + `ACT-USER` (senão `ICNV`), eco
`act-user` em minúsculas, alarme autônomo pode engolir a linha do comando (o transporte repete a
leitura **uma** vez), janela de silêncio de 2,5 s.

**Não testado ao vivo:** a janela Tauri (cadastro pela tela) contra NE real, o "reconectar" e a reconexão
automática após sessão caída, a óptica por telnet (contrato/parser/app/tela provados só com fixture; não se sabe o
que o NE devolve para ONT offline), e remover/editar fonte; no NE que só tem CLI a porta 1023 estava filtrada
(timeout, como em 22/12).
