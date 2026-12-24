# Medição no módulo A — o que a própria OLT confirmou (24/12/2026) e o que falta

Substitui a versão anterior (que só tinha indício de terceiro). Duas leituras ao vivo em 24/12, **autorizadas
pelo dono**: a ajuda `?` do CLI (1 login, 1 sessão, 20 consultas de ajuda, nada executado) e as licenças do
AMS por JMX (2 sessões de leitura).

## 1. O que a ajuda `?` do NE confirmou (evidência direta, não indício)

Alvo `CLND-01` (7360 FX), telnet 23, conta `isadmin`; 1 login girou 1 alarme major `Successful Management login`.
Transcrição: `suite-gpon-evidence/cli-help-20261224/raw/help_20261224-105239.log`.

| Família | O que o NE mostrou |
|---|---|
| **Busca por serial** | `show equipment ont index sn:<...> : search ONT AID by SN` — **existe** (`[no] detail`, `[no] xml`, `\|`) |
| Serviço da ONT | `show equipment ont interface <AID> [detail] [xml]`; `show interface port uni:<AID> …`; `show equipment ont ethernet`, `phy-layer`, `tc-layer` (PM GEM: `olt-side`, `ont-side`, `olt-side-on-demand`), `xg-tc-layer`, `mcast-tc-layer`, `fec-tc-layer` |
| Configuração da ONT | `info configure equipment ont interface <AID> [detail\|hierarchical\|flat\|xml]`; `info configure equipment ont ?` → `interface slot sw-ctrl loop gis pm-collect` |
| Histórico/queda | `show equipment ont operational-data <AID>`, `ranging-status`, `optics-history` |
| Óptica | `show equipment ont optics <AID>` (já medido) + `optics-history` |
| Software/tarefas/backup | `show software-mngt ?` → `database descriptor-files oswp sw-load-valid upgrade-plan upgrade-status swp upload-download upload-download-dir upload-download-info version ls-migration oam-save-protected …`; `admin software-mngt database ?` → `download downloadv6 upload uploadv6`; `show software-mngt database ?` → `first second third oswp-number`; `show software-mngt upload-download [detail] [xml]` |
| VLAN/PM | `show vlan ?` → `global residential-bridge cross-connect … fdb-board bridge-port-fdb …`; `show trouble-shooting ?` → `statistics pbitstatistics pbit pon color`; `show qos ?` → `bandwidth-profile statistics tc-to-qmap profile-usage resource-usage interface-bandwidth …` |
| Grupos raiz | `environment configure show admin debug-command remote-debug tcpdump ping traceroute [no] debug monitor tools mtrace mrinfo mstat oam clear`, `logout`, `tree`, `help`, `info`, `exit`, `back` |

**Alerta da R1 (registrado pela própria sessão):** nas consultas de `interface`, `operational-data` e `index` a
ajuda lista `<CR> : execute command` logo depois do prefixo — o CLI **aceita** o comando sem AID/serial. Isso é
exatamente o que a R1 proíbe: sempre com AID completo (`1/1/5/16/5`) ou `sn:<serial>` completo.

**Não apareceu** (nos níveis consultados): nenhum nome de `tcont`/`gemport` — a ajuda usa vocabulário
"GEM-based"/`tc-layer`; `qos profiles`, `qos interface`, `qos bandwidth-profile` e `qos tc-to-qmap` não foram
abertos.

## 2. O que foi executado (24/12, autorizado) e o que ainda falta

**Executado e medido** (1 login, 1 sessão, 76 s, sem `SARB`; AID `1/1/1/1/9`, serial com prefixo `ALCL:`):

| Comando | Saída |
|---|---|
| `show equipment ont index sn:ALCL:<serial>` | tabela `ont-search-string \| ont-idx`, `index count : 1` → **busca por SN no NE funciona** (implementada: §DECISOES 24/12 (4)) |
| `show equipment ont interface <AID> detail` | inventário da ONT (`eqpt-ver-num`, `sw-ver-act/psv`, `num-tconts 32`, `num-trf-sched`, `num-prio-queues`, `sernum`, `act-ont-type hgu`); **sem VLAN/GEM/perfil** |
| `info configure equipment ont interface <AID> flat` | nó de config (`desc1`/`desc2` = nome do cliente, `admin-state`, `sernum`, `fec-up`, `planned-us-rate`); sem VLAN/GEM/T-CONT |
| `show equipment ont operational-data <AID>` | `down-reason = dying-gasp`, `last-restart-reason`, `ont-olt distance = 1.8` (unidade não provada), flags; **sem data/hora** |
| `show software-mngt upload-download` | **um registro de estado** (`download-success`, `upload-fail` / `authentication-failed`, `disk-space`/`free-space` sem unidade) — não é lista de tarefas |

**Ainda falta medir** (cada um precisa de autorização nova):

| Operação | Comando candidato (a confirmar com `?` antes) | O que falta saber |
|---|---|---|
| `list_services` | `info configure bridge port <AID>` (formato do AID confirmado pela ajuda; `info configure qos interface ont ?` **travou 15 s** em 2 rodadas — não repetir) | onde VLAN/GEM/T-CONT/perfil aplicado aparecem para uma ONU |
| `list_onu_register_history` | — | o NE **não** informa data/hora de queda (`operational-data` só dá o motivo) ⇒ massiva por hora de queda continua bloqueada por fonte de dado |
| `download_backup` | `admin software-mngt database upload` (ação) | é escrita e depende de servidor FTP/SFTP configurado; fora da v1 |

### 2.1 Rodada 2 (24/12, autorizada: 1 login, 1 sessão, 43 s, 5 comandos, sem `SARB`)

Evidência local: `suite-gpon-evidence/cli-servico-pm2-20261224/` (raw + INDEX) e nota
`dev/claude-coordenador/notas/medicao-cli-servico-pm2-20261224.md`.

| Comando | O que veio | Veredito |
|---|---|---|
| `show equipment ont tc-layer ont-side current-interval 1/1/1/1/9` | tabela `current-interval`, `count : 1`: `lost frags-down`, `lost frags-up`, `receive frags`, `transmit frags`, `receive-blocks`, `transmit-blocks`, `bad headers` | **`get_performance` medido** (só intervalo corrente; **sem** duração/início/hora) |
| `show software-mngt upgrade-status` | 591 bytes, colunas `phase/slot/planned-type/upgrade-action/protected-ports/upgrade-state`, `upgrade-status count : 0` | existe; **nenhuma linha preenchida vista** (tarefa real nunca observada) |
| `show software-mngt oswp 1` / `oswp 2` | `index, name, availability, act-status, commit status`: 1 = `OSWPAA62.611` enabled/not-active/committed; 2 = `L6GPAA62.746` enabled/**active/un-committed** | é **versão de software**, não lista de tarefas; o pacote ativo está `un-committed` |
| `info configure qos interface ont ?` | nada em 15 s (só eco; o CLI redesenhou `ont:?`) | **travou** — 2ª vez. Não repetir |

Rodada 1 (só ajudas, 8 de 9 responderam): confirmou `show equipment ont tc-layer ont-side
current-interval <AID>` (aceita o AID), `show software-mngt upgrade-status` (sem AID),
`oswp` 1..2, `info configure qos interface` (tipos `ont`, `pon`, `uni:ng2`, `vlan`…),
`info configure bridge` → `port`. Evidência: `suite-gpon-evidence/cli-servico-pm-20261224/`.

`admin software-mngt database upload` é **ação/escrita** — continua fora (depende de servidor FTP/SFTP
configurado e de decisão do dono; ver playbook).

## 3. Licenças do AMS: OAD **não** está licenciado (2 sessões JMX, 24/12)

`application.security:service=licenseService` → `findAllLicenses(false)` devolveu 7 licenças:

| Licença | Estado |
|---|---|
| ISAM Features | comercial, sem validade (10G=242, 20G=192, 40G=8) |
| iSAM.5.7 · iSAM.6.2 | comercial |
| CORE | comercial (ont=200000, gui=42, oss_client=500) |
| APC | comercial, permanente, nb_subscr_lines=155050 |
| IDM | **comercial, sem validade** (`Subscribers=155050`); `hasLicenseForNeRelease("iSAM.6.2")` = true |
| **OAD** | **TRIAL**, `oad.Subscribers=3000`, release 9.7, **vencida em 13/03/2025** |

- O **produto** 5529 OAD está implantado (9.7.10 — `application.oss-alarm-disp:service=info`), mas a **licença é
  trial vencida**. O contador `oad.Subscribers` do AMS marcava 103.591, acima dos 3.000 da trial (inferência: é uso).
- O `( )` vazio na árvore de licenças (CORE e OAD) é **descrição vazia**, não ausência de licença; o ícone
  vermelho do OAD é que estava certo.
- Consequência prática: **alarme pelo canal AMS/OAD não é caminho disponível** hoje (salvo licença nova). Alarmes
  seguem pelo TL1 (`RTRV-ALM-ALL::ALL:::MN,,NSA;` — exceção medida da R1), que já funciona.
- IDM licenciado ⇒ inventário por fora é possível em tese, mas nenhum manager de inventário de ONT apareceu em
  fonte pública nem no NBI local; não é item desta rodada.

Evidência (local): `suite-gpon-evidence/ams-licencas-20261224/INDEX.md` (+ `saida.log`, `saida-lic.log`, chaves
de licença redigidas).

## 4. O que a pesquisa web (R2) tinha achado antes

Nada em manual oficial Nokia; só indício de terceiro (netcamp.ch, fóruns, GitHub `signalhunter`). Onde a ajuda do
NE confirmou a família de comando (busca por SN, interface/detail, operational-data, software-mngt, vlan/trouble-shooting),
**vale a ajuda do NE** — o indício fica só como pista de nome quando a ajuda não abriu aquele nível.
