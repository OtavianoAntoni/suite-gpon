# Demandas abertas do dono

Registro do que o dono pediu e **ainda não foi entregue** — para não virar conversa perdida.
Não é decisão tomada nem escopo fechado: é fila. Quando virar entrega, sai daqui e entra no
`DECISOES.md`/README.

---

## 2026-12-28 — WiFi/SSID do CPE: não está no OLT nem no AMS (capacidade nova, 5º canal)

**Pedido (dono, 28/12/2026):** cliente pede troca de credenciais WiFi (SSID). *"Veja onde está essa
informação para coletar e trabalharmos isso na nossa ferramenta."*

**O que foi medido (offline, 0 sessão em OLT/ONT; 2 sessões JMX de leitura no AMS):**

| Onde | Resultado |
|---|---|
| repo `suite-gpon` (código) | 0 ocorrências de `ssid/wifi/wlan/wireless` |
| AMS MBeans (185 domínios / 1.105 MBeans) | 0 de wifi/wlan; existem 9 `application.hdm:*` (TR-069) |
| AMS SMA (132 atributos / 68 tipos) | 0 de WiFi; existe `gponOntIpHostIpAddress` (objetos `ontIpHost`, `ng2OntIpHost`, `vlanPortIpHost`, `ng2VlanPortIpHost`) |
| AMS objeto `ont` (byid) | 0 de WiFi; dá `ontEquippedType` (modelos vistos: `G-1425G-B`, `G-1426G-A`) e `hdmInfoActivated` (nulo nos dois) |
| filhos da ONT no AMS (`kidsall` ontIpHost/vlanPortIpHost/ontEthPort/ontVeipPort) | **0 objetos** nos dois modelos testados (o `kids`/`kidsall` do AMS não devolveu filho nenhum; o "achado" que aparecia era o cabeçalho do próprio comando no dump) |
| docs do cliente AMS 9.7.15 (7 `toc.xml` + HTML) | 0 de wifi/ssid/wlan |
| DDL do AMS (167 `CREATE TABLE`) | 0 |
| licenças (7) | nenhuma HDM → TR-069 não operante |
| CLI da OLT 7360 (ajuda `?`, 20 consultas de 24/12) | `show equipment ont ?` **sem** família wifi/wlan |
| cofre | CPE só Huawei (`adminEp`) — sem credencial de ONT Nokia |

**Conclusão:** o SSID vive na **ONT (HGU Nokia, G-142x)** e não em canal que o adaptador A fale
(OLT CLI/TL1 + AMS JMX/SMA). Para coletar, é preciso **chegar na ONT**: (a) UI web pelo IP de
gerência — o objeto `ontIpHost` não apareceu no AMS, valor SMA não consultado; (b) HDM/TR-069 —
MBeans existem, **falta licença**; (c) OMCI pelo OLT — nenhum comando medido (`debug-command`,
`oam`, `tools` nunca abertos); (d) LAN do cliente.

**Se virar código:** é capacidade nova de **CPE** (5º canal): transporte HTTP/HTTPS na ONT,
credencial por CPE no cofre (`cofre://cpe/<SN>/senha`), ops `get_cpe_wifi` e (travada na v1)
`set_cpe_wifi`. Desenho em `docs/WIFI-CPE.md` (pré-requisitos, fases, decisões que dependem do dono).

**Aberto:** credencial de admin da ONT (o doc do N2 cita o usuário web `AdminGPON`; `ONTUSER` é por
modelo e não lista o G-1426G-A); mapear a API da web GUI depois de logar.
**Canal medido (28/12):** `http://<ip-fixo-do-cliente>:8080/` responde a web GUI Nokia WiFi da ONT
(SPA `web_whw`, code `2501.23.03.A17a`); 22/23/80/443 em timeout (não há shell/`cfgcli`). O
`cut-through` do AMS é telnet/CLI para o NE (doc do cliente AMS §20.1.1), não para a ONT.

**Nota de campo (sonda `AmsColeta`):** o `run_ams.py` só encerra limpo se o último `cmd-N.txt`
terminar em `quit`; sem isso o Java pendura até o timeout (a resposta já está em `raw/`).

**R2:** nesta rodada não havia web disponível (`web_search`/`web_extract` sem backend; buscadores
bloqueiam `curl` com anti-bot) → a medição só foi feita depois de autorizada pelo dono.

---

## 2026-12-24 — Fechamento de ARP com a rede local (MACs aprendidos na ONU)

**Pedido (dono, 24/12/2026):** *"Também deve voltar o fechamento de ARP com rede local (equipamento
da rede interna que conecta à nossa ONU) `show vlan bridge-port-fdb | match exact:` + posição onu."*

**Estado:** fila. O comando existe no NE — a ajuda `?` de 24/12 lista
`show vlan bridge-port-fdb + show fdb entries for a specific bridge port` (e `fdb-board`,
`port-event`, `port-curr-15min-stats`), mas a **sub-ajuda dele (argumentos e filtro) não foi lida**
(`suite-gpon-evidence/cli-help-20261224/raw/help_20261224-105239.log:289`). O `|` como filtro já
apareceu em outras ajudas (`ont index`), a forma `match exact:<posição>` é a que o dono cita e
precisa ser confirmada pela ajuda antes de executar (R2).

**Medição feita (24/12, autorizada; 1 login, 3 ajudas + 2 leituras, `logout` enviado, sem `SARB`) —**
evidência `suite-gpon-evidence/cli-fdb-20261224/`, nota
`dev/claude-coordenador/notas/medicao-cli-fdb-20261224.md`:

- **Comando que funciona:** `show vlan bridge-port-fdb 1/1/1/1/9/14/1` — rack/shelf/slot/pon/ont/**
slot-uni/porta**. O filtro `| match exact:1/1/1/1/9/14/1` funciona mas é redundante (corta cabeçalho
  e `count`).
- **Campos (sem `detail`):** `port | vlan-id | mac | fdb-id | status | vmac`; rodapé
  `bridge-port-fdb count : N`. Para essa ONT: N = 1, 809 B, 3,4 s. Não há coluna de idade.
- **Limite medido:** a ONT é `act-ont-type hgu` (roteando, `plnd-var RTR`), então `/14/1` é a porta
  virtual (VEIP) e o MAC visto é o **da WAN da própria ONT/roteador** — não os aparelhos da LAN do
  cliente. Para ver o equipamento atrás da ONU seria preciso ONT em **bridge** (`/1/N` por porta
  eth) — não testado. `detail`/`xml` também não testados.
- **O que falta para implementar:** saber o **índice do bridge port** de cada ONU (hoje só se
  descobriu por inferência do tipo `hgu`); é a mesma lacuna de `list_services` — próximo candidato
  medido pela ajuda: `info configure bridge port <AID>`.
- Desvio de R2 registrado: a web não tem doc do comando; a sintaxe veio da ajuda do próprio NE.

**Canal alternativo (AMS):** entre os 132 atributos SMA há os de FDB —
`extendUserPortFdbUserAddress` nos objetos `gponL2VlanPortVlanCurrentMac`,
`ng2GponL2VlanPortVlanCurrentMac`, `ethernetL2VlanPortVlanCurrentMac`,
`l2VlanPortVlanCurrentMac` (`ams-poc-jmx-20261223/poc-sma-attrs.log`). Ou seja: pode existir o
mesmo dado pelo AMS (`queryData` por `neIds` nesses object types), o que evitaria sessão CLI. Nada
medido ainda.

---

## 2026-12-24 — OLTs que só se acessa pelo bastion (segunda rede tem AMS próprio)

**Pedido (dono, 24/12/2026):** *"Algumas OLT eu acesso diretamente pelo bastion; vê se elas têm um
servidor de gerência tipo o do AMS. Ou sugere um workaround pra elas também serem listadas e
aparecerem no SuiteGPON."*

**Apurei (read-only, 24/12/2026; evidência local fora do repo):** a segunda rede **tem** o seu
próprio Nokia **5520 AMS**, em outro endereço (não é o AMS já cadastrado): a OLT medida aponta os
traps SNMP para ele (`show trap manager` no CLI), e o servidor responde com a assinatura de portas do
5520 (8443/8080/4447/9999 abertas, 443/80 fechadas) e certificado `CN=5520 AMS, O=Nokia`. Esse AMS
**só é alcançável pelo bastion** (da estação: timeout) e **não há logon dele no cofre**. As OLTs
Nokia dessa rede são 112 no inventário do bastion UNO (`/etc/hosts` com nome, IP, município,
fabricante e rede). Login CLI (`suporte`) e TL1 (1023) direto no NE funcionam.

**Caminho recomendado (aguarda logon do dono):** cadastrar esse AMS como **fonte AMS** — o canal já
existe no app (JMX 9999) e lista *todos* os NEs do servidor, como faz com os 57 do AMS atual; o
campo de porta já é configurável, então basta um túnel pelo bastion (`127.0.0.1:9999 → AMS:9999`)
entregue como launcher de duplo-clique.

**RESOLVIDO no teste (24/12, 15:42–15:52; autorizado pelo dono, read-only, em degraus):**

- o AMS da segunda rede é Nokia 5520 (cert `CN=5520 AMS, O=Nokia`) e fala o mesmo protocolo do
  outro (STARTTLS + SASL PLAIN na 9999);
- **a conta de AMS do analista (a do servidor já cadastrado) autentica nele**: `getNeNamesCache`
  devolveu **65 NEs**;
- o caminho real do app (`ams_smoke` → `adicionar_fonte_ams` + `olts_ams_de`) lista as **65 OLTs**
  pelo túnel pelo bastion (`127.0.0.1:19999`), em 6,4 s — **sem mudança de código**;
- entregue launcher de duplo-clique (sobe o túnel e abre o app), local fora do repo
  (`dev/suite-gpon-ops/`), porque contém endereço interno e credencial do bastion vem do cofre.
- **depois (dono, 24/12):** com a **VPN da segunda rede** o AMS é alcançado direto — o túnel e o
  launcher foram **retirados** (guardados só como evidência, fora do repo). No app: cadastrar a fonte
  AMS com o endereço do próprio AMS e porta 9999, com a VPN ligada. Com a VPN desligada não há rota
  (medido: timeout em `:9999` e `route print` sem rota para a faixa).

**Aberto:** (1) o AMS conhece 65 NEs e o inventário do bastion tem 112 OLTs Nokia nessa rede — as 47
restantes não investigadas; (2) traps lidos em 1 OLT só; (3) versão/licenças desse AMS não medidas;
(4) cada login CLI gera alarme major na própria OLT.

---

## 2026-12-23 — Acesso pela AMS, não por telnet no NE

**Entregue (23/12/2026, só leitura; `docs/DECISOES.md` "fonte AMS"):** cadastro do servidor AMS pela
tela (autentica antes de gravar, senha no cofre), lista de OLTs (todos os NEs do AMS) e busca de ONT
por **serial** ou **alias/descrição** dentro da OLT escolhida, com caminho LT/PON/ONT, `moid` e
atributos. Testado com AMS de mentira; **falta a prova ao vivo pela tela**.

**Aberto:**

- consulta e **manipulação** das GPONs pelo AMS (nenhuma escrita; árvore PON > ONU e alarmes seguem
  só no canal telnet);
- ~~formato da resposta do detalhe por `moid` (`queryByMObjectId`) não medido~~ → **medido em 24/12**
  (`DECISOES.md` 2026-12-24 (6)): o detalhe por moid funciona e devolve `alias1`/`locId`;
- ONTs `ng2Ont` ficam de fora da busca; alias 2 e vários pedidos na mesma sessão não medidos;
- nome do PAP (a tela mostra o número); remover/editar fonte AMS pela tela;
- "Max number of sessions exceeded" não medido na porta 9999 (se vier como recusa de login, a fonte
  fica marcada como senha recusada até refazer o cadastro).

**Pedido (dono, 23/12/2026):** *"Atualmente pra se conectar à GPON só com hostname ou ip +
credenciais telnet, isso não é prático. Preciso acessar OLT como no AMS — loga com meu usuário no
servidor `<host-do-ams>` e de lá consulto e manipulo as GPONs."*

**Estado hoje:** a v1 operacional pede **host + credenciais telnet do NE** (CLI 23, TL1 1023) por
fonte (`docs/V1-OPERACIONAL-A.md`).

**O que a demanda implica (arquitetura, não só tela):**

- fonte passa a ser o **servidor AMS** (endereço + usuário do analista), não o NE;
- o caminho de execução passa a ser o do AMS (serviço/NBI/JMX — ver
  `suite-gpon-evidence/ams-busca-sn-20261223/INDEX.md`), possivelmente com um adaptador novo —
  `docs/DECISOES.md` (2026-12-23 §2) já distingue "via serviço (NBI)" e "direto no NE"; a SPEC §7
  corta o servidor do meio, portanto **esta demanda contraria a §7 no ponto do corte** — decisão do
  dono prevalece, mas precisa virar errata quando for atacada;
- credencial continua no cofre (`gpon-cofre`), nunca em arquivo/repo (repo é público: sem IP real).

**Ordem:** registrada como **posterior** — o dono disse que pode ficar para depois se atrapalhar a
ordem (Fase 0 → Fase 2).

---

## 2026-12-23 — Busca por SN é essencial (precisa de workaround)

**Entregue pelo canal AMS (23/12/2026):** busca por serial dentro de uma OLT escolhida (entrada acima).
**Aberto:** busca sem escolher a OLT (R1: exige autorização e medição de custo) e a prova ao vivo pela tela.

**Pedido (dono, 23/12/2026):** *"Busca por SN é essencial e deve haver um workaround. Se o próprio
AMS faz, não consegue descobrir como o mecanismo funciona e recriá-lo? (AMS aberto caso queira
consultar)."*

**Estado hoje:** `find_onu_by_sn` = `NaoSuportado` no adaptador A ao vivo; a UI mostra busca
desabilitada com o motivo. No NE real, `RTRV-ONT` exige AID completo e o `::ALL::` derruba o NE
(`SARB`) — não há comando de "ache esta ONU pelo serial".

**O que já apurei (evidência em `suite-gpon-evidence/ams-busca-sn-20261223/INDEX.md`):**

- o "Find" do AMS **roda no servidor** (serviço JMX `QueryService` + `NeListService`), com
  atributos de busca configurados **no servidor** — não é comando ao NE;
- os dois WSDLs NBI capturados (`ManagedElementMgr`, `InventoryRetrievalMgrExtns`) **não** têm
  busca por serial;
- conclusão provisória: recriar a busca exige falar com o **servidor AMS** — o que converge com a
  demanda acima.

**Rodada 2 — servidor AMS investigado (23/12/2026, read-only):**

- o usuário do analista **tem acesso ao NBI**: `GET /ams/services` responde **200** com credencial
  (o 401 anterior era sem credencial). `/ams/services` não é índice navegável — nomes vêm da doc do
  cliente; dois nomes fora da doc deram 404;
- a doc NBI do cliente lista só managers de NE/provisionamento/ação
  (`InventoryRetrievalMgrExtns`, `ManagedElementMgr(Extns)`, `EquipmentProvisioningMgr`,
  `ActionExecutorMgr`, `TopologicalLinkControlMgr`, `UserManagementMgr`) — **nenhum** de busca de
  ONT/assinante por serial;
- o **Find** da GUI (botão direito em *Group Network*) filtra por **Serial number / ONT Serial
  Number** sobre os atributos de assinante (SMA), base no servidor (MySQL); exige a função
  **"Find - Run"**; o resultado só tem "Copy All" (Table View/Object Details salvam CSV/XML);
- recriar fora do Eclipse pede um PoC Java: o cliente traz JDK 1.8 e `wildfly-client-all.jar`, fala
  `remote://<host>:4447` com `securityDomain=axs` e chamada **EJB remota** (JMX puro provavelmente
  não basta) — não provado;
- travas: limite de sessões por usuário (já estourado antes), NBI não aparece em
  *Administration → Sessions*, inatividade 480 min, "Maximum Login Failures" existe; o console
  WildFly (9990) está exposto na rede — **achado de segurança a reportar**, não usado;
- **pergunta aberta ao dono:** para buscar SN direto na OLT o candidato é
  `show equipment ont index sn:...`, mas não há fonte pública que confirme (R2 proíbe por analogia).
  Falta o **CLI Command Guide** do R6.x ou autorização para ler a ajuda (`show equipment ont index ?`)
  em **uma** OLT — o login gera alarme major no AMS.

**Rodada 3 — PoC JMX da porta 9999 (23/12/2026, read-only): funcionou**

- o cliente fala `service:jmx:remote://<host>:9999` (constantes de `RemoteJMXDispatcher`),
  `JMXConnectorFactory.connect(url, null)` — credencial pelo Subject/JAAS (Elytron), não pelo env;
- PoC em `tools/poc-jmx-ams/` (JDK 1.8 e `wildfly-client-all.jar` do próprio cliente AMS): **autenticou
  com o usuário do analista**, 185 domínios e **1102 MBeans** do AMS visíveis;
- o caminho da busca por serial é `application.sma:service=SmaService` → `findCustomers(...)`; existem
  `getSmaGroups()` (5 grupos, com **ONT** id 21) e `getSmaAttributes()` (132 atributos, com
  **`bponOntSerialNumber`**, `ontSerialNumberPseudo`, `bponPonDiscovOntSerialNum`);
- o cliente (`gui.queries.CustomerQueryRunner`) chama
  `application.queries:service=queryService,type=vaddapp` → `QueryService.findCustomers(List, Collection)`;
- `findCustomers(EQUAL bponOntSerialNumber, <serial da coleta>)` → **0**: inconclusivo (a ONT pode não
  estar na base SMA; ou o critério precisa da coleção de NEs, como o cliente monta);
- **PROVADO (23/12/2026, serial real do dono):** `SmaService.findCustomers(EQUAL bponOntSerialNumber, <sn>)`
  devolve **1 ONT** — MObjectId `elementNr=<ne>/rackNr=1/subrackNr=1/slotNr=<slot>/portNr=<pon>/ontNr=<ont>`
  — e o próprio atributo `bponOntSerialNumber`; ~6 s no PoC (dono relata ~40 s pela GUI).
  Ou seja: **a busca por SN existe no AMS e é alcançável com o usuário do analista**;
- **Opção 3 (MySQL direto) — viabilidade (23/12/2026):** o **DDL do AMS está dentro do cliente**
  (`axs-application-server.jar` → `core_createSchema.sql`, 167 `CREATE TABLE`): tabelas
  `SmaAttribute` (id, attributeName, objectType, unicityCheck…), `SmaAttributeData`
  (attributeId, objectId, value, neId — PK `objectId`+`attributeId`, índice só em `neId`),
  `SmaGroup`, `SmaNe` e `Ne` (id, name, aliasName…, sem IP). Consulta candidata: join
  `SmaAttributeData` × `SmaAttribute` filtrando `attributeName='bponOntSerialNumber'` e `value=<sn>`
  (+ `Ne.name` por `neId`). **Achado que trava:** **não há índice em `value`** → varredura completa de
  `SmaAttributeData`; exige `EXPLAIN` antes e, se for `ALL`, índice/view/réplica (decisão do DBA) ou o
  caminho JMX. O MySQL **não responde** na porta 3306 a partir da estação (timeout) — precisa de rota
  ou execução no servidor. `elementNr` do `MObjectId` não bateu com `neId` do inventário NBI (149 × 81
  do NE informado): mapeamento em aberto;
- **não testado:** operador `LIKE`/`CONTAINS` (custo desconhecido — R1) e o overload com neIds;
  escrita não se testa. Mapear `elementNr` → nome/IP do NE precisa de outra leitura (não feita).

**Opção 1 (protocolo em Rust) — marco 1 provado ao vivo (23/12/2026):**

- `crates/ams-jmx` implementa o protocolo (quadro `[u32][opcode][payload]`, `CAPABILITIES`,
  `STARTTLS`, TLS, SASL `PLAIN`, canal `jmx`, `INVOKE`); 21 testes unitários, sem rede.
- sonda (`cargo run -p ams-jmx --bin ams-probe`, credencial do cofre, uma tentativa):
  `1 TCP ok` · `2 STARTTLS ok` · `3 TLS ok` (certificado fixado por SHA-256) ·
  `4 mecanismos SASL: ["PLAIN"]` · `5 SASL PLAIN ok` · `CONECTOU` ·
  `getSmaGroups: SUCESSO, 1211 bytes de resposta`.
- protocolo decodificado em `docs/AMS-REMOTING-9999.md` (o servidor fala primeiro; TLS só depois do
  STARTTLS; SASL PLAIN em bytes crus).
- **marco 2 provado ao vivo (23/12/2026):** decodificador river (`SmaGroupVO`, 5 grupos no golden),
  escrita do river com caches e `findCustomers` em Rust — teste `oraculo_do_cliente` compara o
  `invoke` byte a byte com o do cliente Java; sonda `--find <sn>`: `1 resultado(s)` com
  `bponOntSerialNumber` e `MObjectId` (`slotNr=6`, `ontNr=122`, igual ao PoC Java). 32 testes ok.
- **marco 3 (23/12/2026):** `moid` canônico (`/elementNr=149/…/ontNr=122`), N resultados/atributos,
  `--op like|contains|begin_with` (amplo só com `AMS_AUTORIZA_AMPLO=1`), `--gui` com
  `QueryService.findCustomers(List, Collection)`, `--ler <dump>` offline; 43 testes.
- **marco 4 (23/12/2026):** argumentos montados **em Rust puro** (sem molde); `findCustomers` consulta
  `service=ont` **e** `service=ng2Ont`; ao vivo: `SUCESSO`, mesmo `moid` (`/elementNr=149/…/ontNr=122`).
  `--alias <texto> --ne <N>` chama `QueryService.findObjectsByType`, mas o servidor devolve
  `MBeanException` (`NullPointerException` em `NeListMOUtil` via `QueryServiceImpl`) com
  `ne=/elementNr=149` — **caminho em aberto**. `--ler-alias <dump>` decodifica offline. 51 testes.
- **ALIAS (desc1/desc2) — 23/12/2026:** descoberto ao vivo pelos candidatos: no AMS o `desc1`
  (PPPoE/Designador Atrix) é **`bponOntSubscriberId1`** e o `desc2` (nome do cliente) é
  **`bponOntSubscriberId2`**; os demais nomes supostos dão `IdmNotExistedAttribute`. Busca medida:
  `queryData` com `bponOntSubscriberId1` + `LIKE` + `neIds=[81]` → 1 ONT (`friendlyName
  <NE>:R1.S1.LT4.PON1.ONT122`). `--alias`/`findObjectsByType` segue com NPE (`NeListMOUtil.getNeId`).
- **VLAN:** SMA não tem VLAN de serviço da ONT (os `*Vlan*` são MAC/FDB); há objetos
  `gponL2VlanPortAssoc`/`l2VlanPortAssoc` e templates `iSAM.6.2.vlan`; hipótese a testar:
  `--alias <vlan> --ne <N> --tipo gponL2VlanPortAssoc`. Não confirmado.
- **lista de NEs — 23/12/2026 (fechado):** `neNameQueryService.getNeNamesCache()` medido ao vivo pelo
  Rust (`--nes [neId|trecho]`): `NeNameCache.m_cache` = mapa por PAP → mapa `neId` → nome; confere
  par a par com o PoC Java. 73 testes.
- **aberto:** aposentar o molde (argumentos em Rust puro); furo: molde só consulta `service=ont`
  (ONTs em `ng2Ont` não seriam achadas); `elementNr` → `neId` segue sem mapeamento (`--ne` compara o
  `elementNr` com o `neId` e só acerta se coincidirem); `LIKE`/`CONTAINS` não medidos ao vivo;
- **antigo (resolvido no marco 2):** ler o river e desserializar a resposta (`SmaGroupVO`), codificar argumentos de
  `findCustomers` (`MObjectType`, `CustomerCriteria`, `CustomerOperator`), mensagens em vários quadros.

Evidência local: `suite-gpon-evidence/ams-poc-jmx-20261223/INDEX.md`,
`suite-gpon-evidence/ams-busca-sn-20261223/INDEX.md` +
`ams-<cliente>-20261223/raw/nbi_services_index.html`.
