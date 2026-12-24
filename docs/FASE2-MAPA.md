# Mapa da Fase 2 — o que dá para fazer offline, o que exige rede, o que depende de decisão

Levantado em 23/12/2026 (coordenador Claude + leitura do código). Regra de leitura: **errata >
SPEC**; o que a errata não tocou continua valendo da SPEC.

## 1. O que a SPEC manda

| Fonte | Texto (resumo fiel) |
|---|---|
| §7 "Fase 2 — paridade" | "**B (ZTE)** e **A (AMS)** por ordem de uso em campo; **D (FiberHome)** por último, somente leitura + experimental. […] Entregável: cobertura das 33 canônicas nos **níveis declarados**, com A e D declarando honestamente o que **não** tem evidência" |
| §7 (P2) | D exige **Slice/IDL em arquivo** OU **captura ICE autorizada**; sem isso "não entra na Fase 2" |
| §7.3 (porta de entrada) | (a) `ReplayTransport` com fixtures reais anonimizadas; (b) checklist das 16 operações contra 1 OLT real; (c) latência p95 das listagens (512 ONUs) |
| §7.3 (critérios) | binário < 20 MB · RAM ociosa < 150 MB · 33 operações nos módulos elegíveis (`capabilities_coverage_test.rs`) · 100% dos testes sem hardware · 512 ONUs < 3 s (p95) · zero processo dos legados · contraste AA + atalho em 100% das operações · badge "via {módulo}" em 100% das telas de resultado |

**O que a errata mudou** (`docs/DECISOES.md`): o piloto é **A** (não C); o canal é por operação
(TL1 por AID, CLI-XML por PON, SNMP); a coluna A foi remedida em 23/12 (15/14/1/3); a v1
operacional é **leitura ao vivo**, com escritas e massiva desligadas. **A errata não redefiniu a
Fase 2** — a §7.3 continua sendo a régua.

## 2. As 17 operações restantes

`33 − 16 (Fase 1) = 17`. A lista da §7.1 tem **16 nomes** porque omite a nº 25
(`create_profile/delete_profile/apply_profile`) e escreve a nº 30 como `backup_ne`, `restore_ne`
separadas — são 17 operações canônicas de fato.

| # | id canônico | Evidência em A | Contrato (`cmd.rs`) | Resultado tipado | Offline agora | Exige rede |
|---|---|---|---|---|---|---|
| 9 | `get_onu_optical` | **E** (CLI `show equipment ont optics … xml`) | **não** | **não** | parser `parse_optics_xml` + fixture `optics.xml` já existem; falta comando, tipo e braço no `CliTransport` | — |
| 11 | `list_onu_register_history` | `?` | não | não | comando + `NaoSuportado` honesto | medir comando |
| 13 | `get_profile` | `P` | não | não | comando (mesma fonte de `list_profiles`) | — |
| 14 | `list_services` | `P` | não | não | comando + `NaoSuportado` | medir comando |
| 16 | `ack_alarm/clear_alarm` | `P` (escrita, não executada) | não | `WriteAck` já existe | comando + recusa na trava | playbook |
| 17 | `get_performance` | `P` | não | não | comando + `NaoSuportado` | medir comando |
| 18 | `list_tasks/get_task` | **E** | não | não | comando + tipo | medir no NE |
| 20 | `download_backup` | **E** | não | não | comando + tipo | medir no NE |
| 25 | `create/delete/apply_profile` | **—** | não | não | só mensagem acionável (§3.1.3) | — |
| 26 | `add_service` | `P` (escrita) | não | não | comando + recusa na trava | playbook |
| 27 | `remove_service` | **—** | não | não | só mensagem acionável | — |
| 28 | `upgrade_ont_firmware` | **E** (escrita) | não | não | comando + recusa | playbook |
| 29 | `batch_upgrade` | `P` (escrita) | não | não | comando + recusa | playbook |
| 30 | `backup_ne/restore_ne` | **E** (escrita) | não | não | comando + recusa | playbook |
| 31 | `discover_ne` | **E** | não | não | comando + tipo | — |
| 32 | `set_source_credentials` | **E** (local, cofre) | não | não | comando + cofre | — |
| 33 | `cancel_task` | **—** | não | não | só mensagem acionável | — |

Hoje `CanonicalCmd` tem **16** variantes (exatamente a Fase 1) e `CanonicalResult` tem **12** —
não existe variante para óptica, histórico de registro, serviços, performance, tarefas nem backup.

> **Atualização 24/12/2026 (parcial):** os itens 8 e 9 desta seção estão **feitos** — `GetOnuOptical` e
> `GetProfile` existem no contrato, no `CliTransport`, no mock, em `gpon-app` e como comando Tauri
> (`optica_onu`, `perfil`); `CanonicalResult` foi a 14 variantes (ganhou `Optical(OpticaOnu)` e
> `Profile(Profile)`) e perdeu `Eq` por causa do `f32`. As recusas do módulo A agora levam motivo
> (`app::ne::motivo_nao_suportado`) em todos os caminhos de transporte. O resto da tabela continua
> como está: `list_services`, `get_performance`, histórico, tarefas, backup e escritas seguem
> `NaoSuportado` — a pesquisa web R2 de 24/12 só achou **indício de terceiro** para elas, sem manual
> oficial da release R6.x. Detalhe em `docs/DECISOES.md` (2026-12-24 (2)).

## 3. Trabalho **offline** (dá para fazer sem tocar em NE) — detalhado

### 3.1 Contrato e tipos (`crates/transport`)
1. **17 comandos canônicos** novos em `cmd.rs`, com payloads tipados, e o teste de escopo (o
   `toda_operacao_do_escopo_da_fase_1_tem_comando_canonico` ganha equivalente para a Fase 2:
   `toda_operacao_das_17_tem_comando_canonico`). Sem isso a §7.3 "cobertura das 33" não existe.
2. **Resultados tipados** em `result.rs`: `Optical(OpticaOnu)`, `RegisterHistory(Vec<EventoRegistro>)`,
   `Services(Vec<Servico>)`, `Performance(Vec<Contador>)`, `Tasks(Vec<Tarefa>)`,
   `Backup(ArquivoBackup)` — mais `WriteAck` (já existe) para as escritas.
3. `CanonicalResult::tipo()` e os testes de contrato acompanham (um teste por variante nova).
4. Regra de honestidade a manter: **campo sem evidência em nenhum módulo não existe no tipo**
   (§6/§9 da SPEC; é o que o `result.rs` já documenta).

### 3.2 Mock em memória (`crates/transport/src/testing.rs` + `mock-ne-nokia`)
5. `InMemoryTransport` responde as 17 quando o módulo declara evidência (senão `NaoSuportado`), com
   dados das fixtures: histórico de registro, tarefas, arquivo de backup, serviços da ONU.
6. Fixtures do `nokia-7360` (`dados.txt`) precisam das linhas novas — e o que for **invenção do
   mock** tem de continuar dito como tal (nada de número inventado passando por medido).
7. Testes `por_perfil.rs` (hoje 52) crescem para cobrir as 33 × 3 perfis.

### 3.3 Adaptador A — o que já tem evidência e só falta ligar
8. **`get_onu_optical`** é o caso mais barato e o mais pedido em campo (§7.2): `parse_optics_xml`
   existe (`crates/nokia-cli/src/parse.rs:141`), a fixture `optics.xml` e a evidência de 23/12
   (rx/tx/temp/volt/laser-bias) também; falta a variante no contrato, o braço no
   `CliTransport::executar` (`transport.rs:139-209` hoje só cobre ListOnus/GetOltInfo/ListProfiles/
   ListSources/ListPonPorts/ListOlts) e o tipo de contrato para o `OnuOptica` local virar DTO.
9. **`get_profile`**: mesma fonte de `list_profiles` (`info configure qos profiles … flat`) — o
   parser já devolve os campos; falta o comando pontual.
10. **`set_source_credentials`**: é local (cofre) — dá para fechar sem NE, mas depende de o dono
    querer gestão de credencial pela tela.
11. O resto (`list_onu_register_history`, `list_services`, `get_performance`, `list_tasks`,
    `download_backup`, escritas) fica **`NaoSuportado` com mensagem acionável** até haver comando
    medido — o que é entrega legítima: a UI diz por quê em vez de mentir.

### 3.4 `ReplayTransport` cobrindo as fixtures CLI
12. Hoje `crates/tl1/src/replay.rs:65-87` só atende `GetOnu` e `ListAlarms` (as fixtures TL1). Falta
    um replay do lado CLI (`slots.txt`, `ont_status_pon.xml`, `optics.xml`, `qos_bandwidth.txt`,
    `qos_shaper.txt` já existem) para exercitar o `AdaptadorA` de ponta a ponta sem fio — é o item
    (a) da §7.3 e o que permite teste de integração sem OLT.

### 3.5 Carga e latência (critério §7.3c)
13. Existe teste de volume com **1024 ONUs** (`crates/transport/tests/busca_ordem_volume.rs:192`)
    que valida paginação/ordem, mas **não mede tempo**. Falta um bench que meça **p95 de
    listagem de 512 ONUs** contra o mock e imprima o número (meta < 3 s). Precisa de cuidado para
    não virar teste instável em CI (medir e reportar; assert com margem).

### 3.6 Cobertura do manifesto (`capabilities_coverage_test.rs`)
14. Para A já existe (testes em `crates/domain/src/capabilities.rs`: 30 ops utilizáveis = manifesto).
    Para a paridade falta o mesmo para **B, C e D**: cada um com seu `capabilities.toml`; B e C não
    têm manifesto ainda, e D só entra com IDL (decisão do dono).

### 3.7 Acessibilidade, atalhos e badge
15. Critério "100% das operações canônicas com atalho": hoje só existem `Ctrl+Shift+C` (matriz) e
    `Esc`; a paleta `Ctrl+K` **não existe** (a própria mensagem do F1 diz isso). Falta inventário de
    atalhos + teste estático.
16. Critério "badge em 100% das telas de resultado": a badge foi derivada do DTO nesta rodada, mas
    falta **auditoria** (teste) que falhe se alguma tabela/resultado exibir dado de módulo sem badge.
17. Contraste AA: não há auditoria automatizada; é o único critério que pede ferramenta externa
    (Playwright/WebDriver) ou revisão manual assistida.

### 3.8 Documentação e fluxo
18. `docs/V1-OPERACIONAL-A.md` e `README.md` têm afirmações superadas (contagem de perfis na
    tela, "rede só na Fase 2", login TL1 com `N` × `T`). Corrigir é offline e evita contradição.

> **Atualização 24/12/2026 (fim do dia):** os itens **12** (`crates/nokia-cli/src/replay.rs` — replay
> do canal CLI, `gpon-nokia-cli` 32 → 44), **13** (`p95_listagem_512.rs` — release p95 ≈ 2 ms; meta
> 3 s), **15/16** (paleta `Ctrl+K` com as 33 operações + auditoria do selo dentro do build, testes em
> `ui/scripts`) e **a tabela das 33** (`crates/transport/tests/cobertura_33.rs`) estão **feitos** —
> ver `docs/DECISOES.md` 2026-12-24 (8). Fica aberto: p95 de campo, ver a paleta na janela, 2 operações
> ainda sem classificação (`discover_ne`, `set_source_credentials`) e o item 14 (manifestos de B e C).

## 4. O que **exige rede** (autorização do dono, R1 e R2 sempre)

1. Checklist das 16 operações contra OLT real — as **4 escritas nunca foram executadas**.
2. p95 em campo (512 ONUs) sem varredura.
3. Óptica por SNMP (OID `637.61.1.35.10.14.1.2` a medir) — única linha "a medir" da tabela de canais.
4. Medir os comandos das operações ainda sem comando nomeado (histórico de registro, serviços,
   performance, tarefas, backup).
5. Janela Tauri contra NE real (cadastro pela tela) e botão "reconectar" — nunca exercitados.
6. Módulo B (ZTE): não há fixture nem adaptador; precisa de um NE/CLI de referência.
7. D (FiberHome): só com IDL em arquivo **ou** captura ICE autorizada.

## 5. O que **exige decisão do dono**

1. Fase 2 par com **B**, com **C**, ou ambos — e em que ordem (A já é o piloto).
2. OLT do checklist: Nokia no lugar do Huawei que a §7.3 escreveu (a SPEC é anterior à errata).
3. Quando ligar as escritas (hoje desligadas por fonte ao vivo, em código).
4. D: caminho (a) IDL em arquivo ou (b) captura ICE.
5. Validar as metas numéricas da §7.3 (a própria SPEC diz "proposta numérica — validar").
6. Fonte da hora de queda para a massiva (o NE não informa; a v1 deixou a análise fora).

## 6. Contradições registradas (para não serem resolvidas por engano)

| # | Onde | Contradição |
|---|---|---|
| 1 | `spec_sync.rs:169` × `phase1.rs:13` | teste exigia módulo C; código diz A — **corrigido nesta rodada** (errata como régua) |
| 2 | SPEC:714/723 × `DECISOES.md` | §7.3 fala em "1 OLT Huawei" e "16 em C"; o piloto é A |
| 3 | SPEC:626 × SPEC:188 × `ops.rs:312` | operações sem evidência em A: 9 × 12 × 3 (a medição de 23/12 diz 3) |
| 4 | SPEC:664-667 | lista 17 restantes com 16 nomes (omite a nº 25, separa a nº 30) |
| 5 | `README.md:122` × SPEC:599 | passo 5: matriz de capacidades × escritas seguras — **corrigido nesta rodada** |
| 6 | `README.md:121` × `V1-OPERACIONAL-A.md:57` | perfis "ligados na UI" × "sem tela na v1" — **resolvido nesta rodada** (tela entrou) |
| 7 | `README.md:156-157` × `:138-143` | "rede só na Fase 2" × leitura ao vivo já implementada |
| 8 | `DECISOES.md:290` × `:318` | login TL1 descrito com `N` × precisa de `T` (o código envia `T`) |
| 9 | `DECISOES.md:100` × `:130` | óptica "por SNMP" × "CLI medido" |
