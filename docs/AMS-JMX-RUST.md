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

## Marco 5 (23/12/2026) — busca por descrição: escrito, **ainda não compilado nem testado**

A sessão que escreveu teve `cargo` e `javap` recusados (pedem aprovação).

**Medição do dono** (`show equipment ont status pon`): o alias da ONT mora em `desc1` (PPPoE ou
Designador Atrix) e `desc2` (nome do cliente). É atributo do modelo, não SMA. **Os nomes desses
atributos no modelo do AMS ainda não foram achados**; a sonda passa a listá-los.

| Comando | O que faz | Estado |
|---|---|---|
| `--tipos-ont [--filtro t]` | `getObjectTypesByNeModel("iSAM","6.2")` | Rust puro, não medido |
| `--atributos-ont [--tipo s] [--filtro desc]` | `getAttributesByObjectType` | Rust puro, não medido |
| `--nes [número\|trecho]` | `getNeNamesCache()`, número → nome | formato não medido |
| `--desc <texto> --atributo <nome> [--ne <neId>]` | `queryData(BidmQueryArgument)` | precisa do molde |

`--idm` troca `smaCustomGroupQueryPlugin` por `basicIdmQueryService` (mesmas operações). O primeiro
é um plugin de SMA: se não listar/achar atributo do modelo, o segundo é o caminho.

### Molde do `queryData`

Nem todos os SUID de `com.alcatel.axs.management.query` foram medidos, então o argumento **não** é
montado em Rust puro. `oraculo/OraculoQueryData.java` imprime as classes e grava
`queryData-molde.bin` e `queryData-invoke.bin` em `suite-gpon-evidence/ams-jmx-m2-golden`; a sonda
lê o molde de `AMS_MOLDE_CONSULTA` e troca atributo, valor, operador, `m_attributeNames`,
`m_neIds` e `m_maxRetrievalResults`. O teste `oraculo_do_query_data` compara byte a byte (sem os
arquivos, passa sem verificar nada).

Forma da condição (campos medidos com `javap -p`):

- `QueryCondition.m_firstOperand` = `QueryOperand` com o atributo em `m_attributeName`;
- `m_condition` = `QueryConditionOperator.EQUALS` (`--op`: `LIKE`, `BEGIN_WITH`; `contains` é
  recusado até a constante ser confirmada);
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
- **Integração na suíte (decisão do dono):** hoje `find_onu_by_sn` responde `NaoSuportado` (varredura
  de PONs, R1). Com este crate, a busca pode ir **pelo AMS** — mas isso exige a suíte pedir
  host/usuário/senha do AMS (mesmo padrão de fonte do NE) e a UI deixar claro que a resposta vem do
  inventário do AMS, não do NE.
