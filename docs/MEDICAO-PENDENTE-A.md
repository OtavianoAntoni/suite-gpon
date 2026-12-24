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

## 2. O que ainda precisa de **uma execução real** (não é ajuda; pede autorização nova)

A ajuda dá o nome; **não** dá o formato da saída, o custo nem os argumentos depois do AID. Um comando por
família, um AID completo, uma sessão por vez:

| Operação | Comando a executar (uma vez, 1 alvo) | Risco |
|---|---|---|
| `find_onu_by_sn` | `show equipment ont index sn:<serial de uma ONT conhecida>` | baixo; confirmar se devolve 1 AID |
| `list_services` | `show equipment ont interface 1/1/1/1/5 detail` (ou `xml`) | baixo (saída média; medir tamanho) |
| `list_services` (config) | `info configure equipment ont interface 1/1/1/1/5 flat` | baixo |
| `get_performance` | `show equipment ont tc-layer ont-side 1/1/1/1/5` (nome exato a confirmar com `?` depois do AID) | baixo |
| `list_tasks` / `download_backup` (leitura) | `show software-mngt upload-download`, `show software-mngt upgrade-status`, `show software-mngt database first` | médio: escopo provável NE inteiro — medir tamanho da saída |
| `list_onu_register_history` | `show equipment ont operational-data 1/1/1/1/5` | baixo |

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
