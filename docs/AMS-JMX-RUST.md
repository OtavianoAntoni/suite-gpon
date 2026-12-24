# `crates/ams-jmx` — cliente Rust do servidor 5520 AMS (status e API)

Cliente do protocolo da porta 9999 do AMS, **sem JVM**. É a opção 1 do `docs/DEMANDAS.md`.
Medições do servidor em `docs/AMS-REMOTING-9999.md`; evidência local em
`suite-gpon-evidence/ams-poc-jmx-20261223`, `ams-wire-capture-20261223`, `ams-jmx-m2-golden`.

## API de lib usada pelo app (`cliente`, 23/12/2026)

O app (`gpon-app::ams`) fala com o AMS só por `ams_jmx::cliente::Cliente`: **uma** sessão autenticada,
várias leituras, `CONNECTION_CLOSE` no `Drop`.

| Método | O que manda | Medido ao vivo? |
|---|---|---|
| `Cliente::conectar(host, porta, usuario, senha, certificado)` | STARTTLS → TLS (impressão SHA-256 conferida antes da senha) → PLAIN → canal `jmx` | a sequência sim (sonda) |
| `listar_nes()` | `getNeNamesCache` → `NeAms{ne_id, nome, pap}` | sim (sonda) |
| `buscar_serial(ne_id, serial)` | `queryData`, `bponOntSerialNumber` EQUALS, `m_neIds=[ne_id]`, teto 20 | a operação sim; com os 4 atributos pedidos juntos, não |
| `buscar_alias(ne_id, trecho)` | dois `queryData` LIKE (`bponOntSubscriberId1` e `…2`), sem repetir ONT | `…1` sim; `…2` não |
| `detalhar_ont(moid)` | `queryByMObjectId` no **`basicIdmQueryService`**, forma com lista de atributos | **não** (formato da resposta desconhecido) |

- **Argumento do `queryData` em Rust puro** (`argumentos::argumento_consulta`, `consulta::mensagem_pura`):
  o app não precisa do molde. O teste `oraculo_do_query_data` compara o argumento e os dois `invoke`
  (SMA e IDM) **byte a byte** com o river do cliente. SUID: `BidmQueryArgument`
  `-4759055876370140898`, `QueryOperand` `172369940648410222`, `QueryCondition` 1.
- O plugin de SMA **não tem** `queryByMObjectId` (MBeanInfo do PoC): o `--ont` da sonda precisa de `--idm`.
- Erros: `Erro::Recusado` (não repetir), `Erro::Servidor` (exceção do AMS, a sessão continua);
  E/S ou protocolo derrubam a sessão (`viva() == false`).
- **R1:** a lib não tem método que liste as ONTs de um NE; o gate
  `crates/domain/tests/regra_de_execucao.rs` barra `queryByNeId`.
- **Não medido:** vários `invoke` no mesmo canal; quanto tempo parada a sessão dura; `LIKE` sem
  diferenciar maiúsculas; ONTs `ng2Ont` (o `queryData` pergunta só por `ont`).
- Smoke à mão: `NOKIA_AMS_SENHA=… cargo run -p gpon-app --bin ams_smoke -- --host <ams> --usuario <conta> --ne <neId> --sn <serial>`.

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
- **`--nes` (23/12/2026):** provado ao vivo, `neId` → nome de todos os NEs (seção própria abaixo);
  73 testes (70 lib + 3 sonda).
- **Marco 4 (23/12/2026):** argumentos em Rust puro (sem molde), `ont`+`ng2Ont`, `--alias`/`--nome`
  (com `AMS_AUTORIZA_AMPLO=1`), `--ler-alias <dump>`.
- **Testes:** 52 (51 lib + 1 sonda); `oraculo_do_cliente` compara o `invoke` do Rust **byte a byte** com o do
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

## Marco 6 (23/12/2026) — nome de `desc1`/`desc2`: **ainda não achado**; código **não compilado**

A sessão que escreveu teve `cargo` e `javac` recusados (pedem aprovação).

### Medido ao vivo (antes deste código)

- `smaCustomGroupQueryPlugin.queryData` por `bponOntSerialNumber` com `neId` 81 → **1 resultado**.
- `BidmDataVO`: `attributes` (`AttributeDataVO{name, type, value}`), `friendlyName`
  (`<NE>:R1.S1.LT4.PON1.ONT122`), `id` (`MObjectId`), `m_neId`, `m_parentId`, `m_inParentId`, `type`.
- `--atributo description` → sucesso com 0 resultados (não distingue atributo inexistente de falta de
  casamento). `getAttributesByObjectType` (SMA) devolve `null`; o `basicIdmQueryService` não tem
  essa operação. `findObjectsByType` segue com `NullPointerException` (abandonado).

### Numeração: o `MObjectId` usa espaços internos

| Na OLT / no inventário | No `MObjectId` |
|---|---|
| `neId` 81 (também em `BidmDataVO.m_neId`) | `elementNr` 149 — **não** é o `neId` |
| LT 4 | `slotNr` 6 — **não** é o número da LT |
| PON 1, ONT 122 | `portNr` 1, `ontNr` 122 |

O caminho legível sai do `friendlyName`: `R1.S1.LT4.PON1.ONT122` = `1/1/4/1/122` na OLT. `m_neIds` da
consulta recebe o `neId`.

### Na sonda

| Comando | O que faz |
|---|---|
| `--desc <serial> --ne <neId>` | sem `--atributo`: busca pelo serial e pede `m_attributeNames` **vazio** |
| `… --nomes-nulos` | o mesmo com `m_attributeNames` `null` |
| `… --candidatos` | o mesmo pedindo os nomes supostos (`consulta::CANDIDATOS_ALIAS`) numa chamada |
| `--ont <moid> [--ver …]` | `queryByMObjectId(ont, id, false, false[, nomes])`: uma ONT, sem molde |
| `--desc <texto> --atributo <nome> [--op like\|contains]` | busca de alias |

`--idm` vale para `--desc` e `--ont`. Cada resultado sai com `friendlyName`, `moid` (do campo `id`),
`neId` e os atributos. `CONTAINS` é suposição (se não existir, o servidor recusa o enum); `%`/`*`
só passam com `--op like`, porque o curinga do servidor não foi medido.

`queryByNeId` ficou de fora: não tem teto e devolveria todas as ONTs do NE (R1).

**Hipótese (não provada):** `desc1`/`desc2` = `bponOntSubscriberId1`/`bponOntSubscriberId2`, que são
atributos SMA de `ont` neste AMS, no mesmo grupo do serial.

### Medir ao vivo, nesta ordem (ONT com `desc1`/`desc2` conhecidos)

1. `--desc <serial> --ne 81` — quais atributos voltam. Só o esperado → `--nomes-nulos`.
2. `--desc <serial> --ne 81 --candidatos` — **o nome só está provado se o valor bater com o `desc1`/
   `desc2` da OLT**; nome que volta com `null` não prova nada. Exceção por nome desconhecido →
   um `--ver <nome>` por chamada.
3. `--ont <moid do passo 1> --idm` — o que o outro serviço devolve.
4. `--desc <designador> --atributo <nome> --ne 81`; depois `--op like` / `contains`
   (`AMS_AUTORIZA_AMPLO=1`, autorização do dono).

## Marco 5 (23/12/2026) — busca por descrição

**Medição do dono** (`show equipment ont status pon`): o alias da ONT mora em `desc1` (PPPoE ou
Designador Atrix) e `desc2` (nome do cliente). É atributo do modelo, não SMA. **Os nomes desses
atributos no modelo do AMS ainda não foram achados**; a sonda passa a listá-los.

| Comando | O que faz | Estado |
|---|---|---|
| `--tipos-ont [--filtro t]` | `getObjectTypesByNeModel("iSAM","6.2")` | Rust puro, não medido |
| `--atributos-ont [--tipo s] [--filtro desc]` | `getAttributesByObjectType` | Rust puro, não medido |
| `--nes [neId\|trecho]` | `getNeNamesCache()`, `neId` → nome | **medido ao vivo** (ver abaixo) |
| `--desc <texto> --atributo <nome> [--ne <neId>]` | `queryData(BidmQueryArgument)` | precisa do molde |

`--idm` troca `smaCustomGroupQueryPlugin` por `basicIdmQueryService` (mesmas operações). O primeiro
é um plugin de SMA: se não listar/achar atributo do modelo, o segundo é o caminho.

### `--nes` medido (23/12/2026)

`getNeNamesCache()`: `SUCESSO`, resposta de cerca de 1,5 kB, com todos os NEs de uma vez.

```text
com.alcatel.axs.app.queries.NeNameCache
  m_cache: java.util.TreeMap<Long papId,
             java.util.LinkedHashMap<Long neId, String neName>>
```

A lista do Rust confere par a par (`neId`, nome) com o `toString()` lido pelo PoC Java. Pegadinhas:

- São dois níveis de mapa: a chave de fora é o **PAP**, não o NE. `ne.rs` só lê esse layout; outra
  classe na raiz dá lista vazia e a árvore da resposta.
- `neId` ≠ `elementNr`: nenhum NE da lista tem `neId` 149, o `elementNr` da ONT de teste (cujo
  `neId` é 81). `--ne <elementNr>` compara com o `neId`, então **só acerta quando os dois
  coincidem** — use `--nes <neId>`.
- O filtro é local (número = `neId` exato; texto = trecho do nome): a chamada sempre traz tudo.
- O corpo gravado com `AMS_DUMP` tem os nomes reais dos NEs: fica fora do repositório.
  `--ler-nes <dump>` decodifica sem conectar (sem filtro).

### Molde do `queryData`

Os SUID foram lidos do molde e o argumento hoje é montado em **Rust puro** (seção "API de lib"); o
molde ficou só como oráculo. `oraculo/OraculoQueryData.java` imprime as classes e grava
`queryData-molde.bin` e `queryData-invoke.bin` (mais `queryData-idm-invoke.bin` e
`queryByMObjectId-invoke.bin`, ainda não gerados) em `suite-gpon-evidence/ams-jmx-m2-golden`; a sonda
lê o molde de `AMS_MOLDE_CONSULTA` e troca atributo, valor, operador, `m_attributeNames`,
`m_neIds` e `m_maxRetrievalResults`. O teste `oraculo_do_query_data` compara byte a byte (sem os
arquivos, passa sem verificar nada).

Forma da condição (campos medidos com `javap -p`):

- `QueryCondition.m_firstOperand` = `QueryOperand` com o atributo em `m_attributeName`;
- `m_condition` = `QueryConditionOperator.EQUALS` (`--op`: `LIKE`, `BEGIN_WITH`, `CONTAINS`; só
  `EQUALS` medida);
- `m_value` = o texto procurado;
- `m_secondOperand`, `m_query`, `m_expectedType` e o resto do operando: nulos.

**Não medido:** como o cliente monta a condição (`javap -c`) e se o servidor aceita os nulos. O
oráculo aceita `condicao.<campo>=` e `operando.<campo>=` para ajustar sem mexer no código.

`--desc` por trecho ou sem `--ne` exige `AMS_AUTORIZA_AMPLO=1` (R1).

### NPE do `findObjectsByType`

A pilha gravada é `QueryServiceImpl.findObjectsByType` → `NeListMOUtil.getNeId`: o servidor não
resolve o NE a partir de `/elementNr=149`. Causa (número ou forma do id) **não** determinada;
`--nes` diz qual número é o NE. O `--alias` não foi alterado.

### VLAN

Sem atributo medido. `--atributos-ont --tipo gponL2VlanPortAssoc` (ou `l2VlanPortAssoc`,
`ng2GponL2VlanPortAssoc`) lista o que existe; só depois dá para dizer se há busca por id de VLAN.

## Marco 4 (23/12/2026)

Escrito numa sessão sem `cargo`, `java` nem `javap`; depois verificado (52 testes; `--find` sem
molde provado ao vivo). O "43 testes" acima é do marco 3.

- `argumentos.rs`: critérios, `MObjectType` e `MObjectId` em Rust puro. `--find` não exige mais
  `AMS_MOLDE` (que fica só para comparação); `AMS_MOLDE_IDS` saiu, no lugar `--gui --ne <N>`.
- `--find` pergunta por `ont` **e** `ng2Ont`. Ao vivo só foi provado `ont` sozinho.
  `hashCode` = `31*domínio.hashCode() + serviço.hashCode()` (bate com o oráculo de `ont`).
- `--alias <texto> --ne <N> [--tipo …]`: `QueryService.findObjectsByType`, um NE e um tipo por vez,
  exige `AMS_AUTORIZA_AMPLO=1` (R1). Não medido: qual texto o servidor compara e o formato da
  resposta.

### VLAN

- **SMA não serve:** dos atributos deste AMS, os de "vlan" são só `vlanMACAddressPseudo` (MAC); não há
  VLAN de serviço. Logo `findCustomers` não busca por VLAN.
- **`QueryService` não tem critério de VLAN:** as classes `*Criteria` de `axs-queries-api.jar` são
  `NeCriteria`, `SlotCriteria`, `ShelveCriteria`, `AppliqueCriteria`, `BoardCriteria`.
- **Candidato (não medido):** a VLAN aparece como objeto de associação porta↔VLAN
  (`gponL2VlanPortAssoc`, `ng2GponL2VlanPortAssoc`, `l2VlanPortAssoc`). Se o nome desse objeto
  trouxer o id da VLAN, `--alias <vlan> --ne <N> --tipo gponL2VlanPortAssoc` devolve o `MObjectId`
  com a ONT. Atenção: o trecho mínimo é de 3 caracteres.
- **Outro caminho (não explorado):** `basicIdmQueryService.queryData(BidmQueryArgument)`, consulta de
  inventário por atributo; custo alto provável (R1) e argumento ainda não mapeado.

## Aberto / próximos passos

- Gerar os arquivos novos do `OraculoRiver` (dois tipos e `findObjectsByType`) e rodar os testes.
  Se `oraculo_dos_dois_tipos` falhar no segundo `m_domain`, o Java compartilha o texto do domínio:
  ajustar `argumentos::criterios`.
- `elementNr` do `MObjectId` ≠ `neId` do inventário NBI (149 × 81): mapeamento em aberto.
- **Integração na suíte: feita** (23/12/2026) — fonte AMS na tela, busca de ONT por serial/alias
  dentro de uma OLT, origem marcada como "AMS". A busca por `find_onu_by_sn` no NE ao vivo continua
  `NaoSuportado` (varredura de PONs, R1). Falta a prova ao vivo pela tela.

## ALIAS / descrição da ONT (descoberto ao vivo em 23/12/2026)

Na OLT (`show equipment ont status pon`) o ALIAS mora em `desc1`/`desc2`. No AMS, via
`smaCustomGroupQueryPlugin.queryData`, os atributos correspondentes são:

| campo na OLT | atributo SMA no AMS | exemplo medido |
|---|---|---|
| `desc1` (PPPoE ou Designador Atrix) | **`bponOntSubscriberId1`** | `<designador>-CLIENTE-EXEMPLO` |
| `desc2` (nome do cliente) | **`bponOntSubscriberId2`** | `None` (não preenchido nesta ONT) |
| — | `bponOntSubscriberLocId` | `WILDCARD` |

Todos os outros candidatos (`desc1`, `desc2`, `ontDesc1`, `bponOntDesc1`, `bponOntDescription1/2`,
`description`, `description1/2`) voltaram `IdmNotExistedAttribute` — não existem.

Busca por ALIAS (medida, uma chamada, `neIds=[81]`):
```
--desc CLIENTE-EXEMPLO --atributo bponOntSubscriberId1 --ne 81 --op like
→ 1 resultado: <NE>:R1.S1.LT4.PON1.ONT122  moid=/elementNr=149/rackNr=1/subrackNr=1/slotNr=6/portNr=1/ontNr=122
```
Notas: `friendlyName` é o caminho amigável (`LT4` = slot 4 real); `elementNr`/`slotNr` do `MObjectId`
são espaços internos (`elementNr=149` ≠ `neId=81`; `slotNr=6` ≠ `LT4`). `queryData` aceita nome de
atributo SMA; `m_attributeNames` vazio devolve o objeto **sem** atributos; `getAttributesByObjectType`
devolve `null` neste AMS.
