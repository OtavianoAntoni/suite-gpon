# ONU: campo × canal (auditoria de 24/12/2026)

Auditoria **offline** (código, evidência em disco, cliente AMS instalado). Nenhuma sessão no AMS nem no NE.
Estado do código: `main` em `62996c8`. A frente do canal NE/CLI mexe em paralelo; a coluna "tela hoje"
vale para essa base.

## Resposta curta

- **A tela do AMS só tem SN, desc1, desc2 e loc id porque o app só pede esses 4** ao servidor
  (`crates/ams-jmx/src/cliente.rs`, `ATRIBUTOS_ONT`). E o `findCustomers` (busca sem OLT) devolveu **só o
  serial** na medição [FIND]; desc1/desc2 vêm da consulta por OLT ou pelo `moid` (esta última com formato
  de resposta ainda não medido ao vivo).
- **RX, TX, down reason:** o canal que o app usa no AMS (SMA) **não tem**. O NE tem, e o comando já foi medido.
- **Operational Status:** o NE tem. O AMS **como produto** também mostra ([ICON]), mas não no SMA; o
  nome do atributo não está no cliente instalado. Candidato a medir.

## Referências

| sigla | onde |
|---|---|
| E | `C:/Users/antonio.neto/dev/suite-gpon-evidence` (pacote local, **não publicar**) |
| [XML] | `E/ams-sumicity-20261223/INDEX.md:188-194` (`status pon … xml`, `optics … xml`) |
| [OPD] | `E/cli-comandos-20261224/raw/cmd-4-operational-data.log` |
| [IF] | `E/cli-comandos-20261224/raw/cmd-2-interface-detail.log` |
| [CFG] | `E/cli-comandos-20261224/raw/cmd-3-info-flat.log` |
| [TL1] | `E/tl1-nokia-cucaragp3-20261222/raw/tl1_login_20261222b.log:88-109` (`RTRV-ONT` de uma ONT) |
| [SMA] | `E/ams-poc-jmx-20261223/poc-sma-attrs.log` (132 atributos) |
| [FIND] | `E/ams-poc-jmx-20261223/poc-find-real.log` |
| [ICON] | cliente AMS, `plugins/com.alcatel.axs.gui.doc.user_9.7.15…/html/ug_icons.html` ("Operational State: Up/Down") |

"status" = `show equipment ont status pon <pon> xml` · "optics" = `show equipment ont optics <aid> xml` ·
"opdata" = `show equipment ont operational-data <aid>` · "if" = `show equipment ont interface <aid> detail` ·
"TL1" = `RTRV-ONT::<aid de uma ONT>::;`. "ligado" = o app usa; "**não ligado**" = medido mas o app não lê.

## Tabela

| campo do operador | NE ao vivo (medido) | AMS/JMX | lab/mock | tela hoje |
|---|---|---|---|---|
| SN | status, TL1 `SERNUM` — ligado (`nokia-cli/src/parse.rs:127`, `tl1/src/replay.rs:187`) | `bponOntSerialNumber` [SMA] — pedido | sim | NE e AMS |
| desc1 / desc2 | status, TL1 `DESC1/2`, [CFG] — ligado (`parse.rs:132`) | `bponOntSubscriberId1/2` (`docs/AMS-JMX-RUST.md:243`) — pedido | sim | NE e AMS |
| modelo hw | TL1 `EQUIPID` — ligado (`replay.rs:189`); "if" `equip-id`, `eqpt-ver-num` [IF] **não ligado** | nada no SMA | `hw` (`mock-ne-nokia/src/lib.rs:329`) | NE "Terminal Type"; vazio na linha vinda do CLI (`nokia-cli/src/transport.rs:379`) |
| modelo/versão sw | TL1 `SWVERACT` — ligado; "if" `sw-ver-act/psv` **não ligado** | nada no SMA | `sw` | NE "Software Version"; vazio na linha do CLI |
| vendor | TL1 `VENDORID`; no CLI é o prefixo do SN (`transport.rs:381`) | nada no SMA | `vendor` | NE |
| MAC da ONT | não existe em nenhum comando medido | `eponOntMacAddress` [SMA] (só EPON) — **não pedido** | `mac` | NE "não informado"; AMS mostra se vier |
| **Rx / Tx** | **optics** — ligado, `get_onu_optical` (`parse.rs:151-152`) [XML]; TL1: verbos recusados (`E/tl1-…/INDEX.md:78`) | nada no SMA nem nos jars vistos; PM é candidato | `rx`, `tx` | NE, seção de óptica sob demanda (`+page.svelte:1849`); ao vivo por telnet ainda só provado com fixture (`docs/V1-OPERACIONAL-A.md:111`) |
| temperatura / tensão / laser bias | optics — ligado (`parse.rs:153-155`) [XML] | idem | sim (`lib.rs:365-370`) | NE, mesma seção |
| Rx na OLT | optics `olt-rx-sig-level` — ligado; **status também traz** `olt-rx-sig-level(dbm)` para a PON inteira e o app **descarta** (`parse.rs:130`; `transport.rs:365-390`) | nada no SMA | `olt_rx` | NE só na óptica de uma ONU; na lista da PON, não |
| **Operational / Running Status** | status `oper-status` — ligado (`transport.rs:366-372`); TL1 `IS-NR`/`OOS` | nada no SMA; AMS mostra [ICON] — candidato | `estado` | NE "Running Status"; AMS: frase de "não tem nesta consulta" |
| admin state | status `admin-status` (`parse.rs:128`), [CFG] `admin-state` — só entra no cálculo do estado, **sem campo** | nada no SMA | não há campo | **não mostra** |
| **Down reason** | **opdata** `down-reason` — ligado (`app/src/ne.rs:698-703`) [OPD] | nada no SMA nem nos jars vistos | `motivo` | NE "Motivo da queda" / "Down reason" |
| last restart reason | opdata — ligado [OPD] | nada | não verificado | NE, em "Dados operacionais" (sob demanda) |
| distância | status `ont-olt-distance(km)`; opdata (valor cru) — ligado | nada no SMA | `dist` | NE |
| última queda / último up | **não existe em nenhum canal medido** (opdata não traz data/hora [OPD]; `RTRV-ALM-ALL` só dá alarme ativo) | não existe em nenhum canal medido | `queda`, `up` (só no mock) | NE "não informado" |
| perfis aplicados na ONU | **não existe em nenhum canal medido** (há catálogo de perfis; [IF] e [CFG] não mostram o vínculo) | idem | — | nota "Fase 2" |
| VLAN / GEM / T-CONT | **não existe em nenhum canal medido** ([IF] só dá capacidade `num-tconts`) | idem | — | não mostra |
| modo de autenticação | é da PON (`AUTHTYPE` em `RTRV-PON`, `ne.rs:493`); não ligado ao vivo | nada no SMA | ver `ne.rs:1062` | botão "consultar" (ao vivo: não suportado) |
| IP de gerência | não existe em nenhum comando medido ([CFG] só tem a flag `voip-allowed iphost`) | `gponOntIpHostIpAddress`, `eponOntMngIpAddr` [SMA] — **não pedido** (objeto `ontIpHost`, não `ont`) | não verificado | AMS mostra se vier |
| logical auth id | TL1 `LOID` [TL1] **não ligado** | `bponOntLogicalAuthID` [SMA] — **não pedido** | — | AMS mostra se vier |
| subscriber loc id | TL1 `SUBSLOCID`, [CFG] `subslocid` **não ligado** | `bponOntSubscriberLocId` — pedido | — | AMS |
| nº de MACs aprendidos | não medido (`show vlan bridge-port-fdb` aparece na ajuda, `E/cli-help-20261224/INDEX.md:35`) | `extendUserPortFdbUserAddress` [SMA] (endereços, em objetos de VLAN port) — **não pedido** | — | nota "Fase 2" |

## O AMS tem dado operacional? O que foi olhado

| onde | resultado |
|---|---|
| [SMA], 132 atributos | nenhum de potência óptica, estado operacional, motivo de queda ou histórico |
| `axs-sma-api.jar` (48 classes; `SmaService`, `CustomerDataVO`) | só atributo de cadastro (`findCustomers`, `getSmaAttributes`); nada operacional |
| `axs-bidm-api.jar`, `axs-mobject-api.jar`, `axs-mobject-remote-api.jar`, `axs-bulk-mobject-api.jar` | nenhuma classe de ONT óptica, estado ou queda; `StatusValue` é só um valor genérico |
| busca de texto nas classes de `mobject-api`, `bidm-api`, `sma-api`, `performance-api`, `guimetadata` | **0** ocorrências de `operationalState`, `operStatus`, `rxSignal`, `rxPower`, `opticalPower`, `signalLevel`, `downReason`, `lastDown` |
| plugins do cliente | **não há** plug-in de NE (`nemodel.iSAM`): os nomes de atributo da ONT ficam no servidor |
| manual do cliente (`doc.user`, HTML) | "Operational State: Up/Down" [ICON]; `ug_ne_pm_counters.html` cita "operational state" como *traceable attribute* monitorável; busca por óptica/down reason sem resultado |

Ausência no cliente **não prova** ausência no servidor.

### Candidatos a medir (nada implementado; cada um precisa de ok do dono — R2)

Em ordem de custo previsto. Previsão sem pista na web para o formato de resposta: tratar como desconhecido.

| # | chamada | jar | o que responderia | alvo |
|---|---|---|---|---|
| 1 | `PMService.getPmInfo(ONT)` / `fetchCurrentPMAttributes(ONT)` (MBean `application.performance:service=PMService,type=vaddapp`) | `axs-performance-api.jar` | quais contadores/atributos existem para ONT (há óptica?) | só metadado |
| 2 | `BidmQueryService.queryByMObjectId(ONT, id, false, false)` **sem** lista de atributos | `axs-bidm-api.jar` | que atributos o AMS tem de uma ONT (estado operacional?) | 1 ONT |
| 3 | `PMService.fetchNECurrentData(ONT, id)` | `axs-performance-api.jar` | valores atuais; pelo nome, lê do NE | 1 ONT, **toca o NE** |

`PollingService.startPolling` (`axs-mobject-api.jar`) fica de fora: inicia tarefa no servidor, não é leitura.

## Barato de ligar no canal NE (para a outra frente)

1. `olt-rx-sig-level` e `admin-status` já vêm no `status pon` e são descartados.
2. `sw-ver-act`, `equip-id`, `vendor-id` vêm no `interface <aid> detail` (medido, não ligado).
