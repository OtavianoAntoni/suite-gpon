# suite-gpon

Suíte unificada de gestão de rede GPON/FTTH — substitui 4 clientes legados (A = Nokia/ALU 5520 AMS,
B = ZTE NetNumen U31, C = **Huawei U2000**, D = FiberHome UNM2000) por **um** app desktop.

- **Stack:** Rust (edition 2021+) + Tauri 2.x · UI em SvelteKit + Svelte 5 + **Bits UI** (headless)
- **Alvo:** Windows primário, Linux secundário · binário < 20 MB · RAM ociosa < 150 MB
- **Restrições de ouro:** nenhum runtime dos legados · nenhuma credencial em arquivo (cofre `keyring`)
  · UI **sem animação** (o build quebra se aparecer) · testes **100% mock** (Fases 0–1 sem hardware)
- **Spec:** documento interno do projeto, **não versionado aqui**. O teste `crates/domain/tests/spec_sync.rs`
  a lê pelo ambiente (`GPON_SPEC`) e, quando ela não existe, avisa e passa.

## Abrir o app (Windows)

Duplo-clique em **`scripts/suite-gpon.cmd`**: compila a interface e o app se algo mudou (a primeira vez
demora) e abre `target\release\suite-gpon.exe`. Precisa de Node, Rust e, sem MSVC, das ferramentas
descritas em `docs/DECISOES.md` ("a casca linka no GNU").

Na tela, a área **AMS** cadastra o servidor Nokia 5520, lista as OLTs e busca ONT por serial ou
alias dentro da OLT escolhida.

## Estrutura

```
crates/
  domain/              modelo canônico — Rust puro, sem Tauri, sem I/O, sem dependência
    src/entities.rs      18 entidades, com a evidência de disco de cada uma
    src/ops.rs           as 33 operações canônicas + nível de evidência por módulo (E/P/?/—)
    src/phase1.rs        escopo da Fase 1: 12 leituras + 4 escritas, módulo piloto A (Nokia)
    tests/spec_sync.rs   reabre a spec e compara tabela por tabela com o código
  transport/           contrato de execução — Rust puro, sem dependência
    src/lib.rs           trait Transport (async, futuro boxeado, std-only)
    src/cmd.rs           os 16 comandos canônicos da Fase 1, com payloads tipados
    src/result.rs        resultados tipados (Olt, Onu, PonPort, Alarm, WriteAck...)
    src/error.rs         TransportError: NaoSuportado/NaoEncontrado/FalhaDoNe/Rede/RespostaInvalida
    src/testing.rs       InMemoryTransport — o "NE" das Fases 0/1, com os perfis de fixture
    src/analise.rs       agrupar_massiva() + parser RFC3339 próprio (agrupa quedas por janela)
    tests/list_olts_in_memory.rs
    tests/busca_ordem_volume.rs   busca por SN/ALIAS, ordem por queda, lista vazia, 1024 ONUs
  mock-ne-nokia/       o "NE" das Fases 0/1 — fixtures por perfil (nokia-7360 piloto A; ma5800/ma5600t módulo C)
    fixtures/ma5800/     dados.txt + catalogo_mml.txt (dicionário MML desta família)
    fixtures/ma5600t/    dados.txt + catalogo_mml.txt
    src/lib.rs           carrega a fixture no InMemoryTransport e valida campo a campo
    src/bin/             CLI: --model ma5800|ma5600t [--catalogo]
    tests/por_perfil.rs  os 16 comandos rodando DUAS vezes (um teste por op × perfil)
tl1/                 codec TL1 (GR-833) + ReplayTransport + sessão TL1 VIVA (telnet 1023)
  src/sessao.rs        TelnetTl1: login por usuário/senha, prompt T/N, ACT-USER, R1 em recusar_varredura
  src/transport.rs     Tl1Transport: GetOnu (RTRV-ONT) e ListAlarms (RTRV-ALM-ALL) na sessão viva
nokia-cli/           adaptador A por CLI (telnet 23): parsers do xml/tabelas, sessão e CliTransport
  src/parse.rs         show equipment ont status|optics xml, show equipment slot, qos profiles flat
  src/sessao.rs        login por prompt, paging, R1 em código (::ALL::/wildcard recusados)
  src/transport.rs     CliTransport: ListOnus (por PON), ListPonPorts (slots × 16), ListOlts, GetOltInfo, ListProfiles
  src/adaptador.rs     AdaptadorA: um canal por operação (CLI lista; TL1 get_onu/list_alarms)
  fixtures/            saídas reais de 23/12/2026, anonimizadas
app/                 núcleo de aplicação (sem Tauri) — é o que roda em teste local
  src/ne.rs            fontes (mock e ao vivo), DTOs e as funções *_de sobre CanonicalCmd
  src/ao_vivo.rs       cadastro da fonte real: login telnet 23/1023, segredo no cofre, config sem segredo
  src/ams.rs           fonte no servidor AMS: sessão única, lista de OLTs, busca de ONT por OLT
ams-jmx/             cliente Rust da porta 9999 do AMS (docs/AMS-JMX-RUST.md)
  src/guarda.rs        trava das escritas: prévia → token de uso único → execução + auditoria
cofre/               contrato do cofre de credenciais — sem dependência (Segredo não vaza em log)
src-tauri/           casca desktop: só `#[tauri::command]` + capabilities mínimas
  src/comandos.rs      tradução Tauri → gpon-app (nenhuma regra mora aqui)
  src/cofre_sistema.rs cofre real via `keyring` (Credential Manager / Secret Service / Keychain)
ui/                    SvelteKit 3 + Svelte 5 + Bits UI; build estático em ui/build
  src/routes/+page.svelte   árvore Fonte>OLT>PON>ONU, Find by, tela da PON, cadastro de fonte ao vivo
  src/lib/demo.ts      modo demonstração (só fora do Tauri, anunciado na tela)
```

Spec da primeira versão operacional (leitura ao vivo no 7360): `docs/V1-OPERACIONAL-A.md`.

Smoke ao vivo (o mesmo código que a tela usa, sem abrir janela):

```bash
NOKIA_CLI_SENHA=... cargo run -q -p gpon-app --bin ao_vivo_smoke -- --host <olt> --usuario isadmin [--pon 1/1/1/1]
NOKIA_TL1_SENHA=... cargo run -q -p gpon-tl1 --bin tl1_ao_vivo -- --host <olt> --aid ONT-1-1-5-16-5
```

## Rodar

```bash
cargo test --workspace -j 4            # tudo (o CI roda isto; a casca Tauri precisa de MSVC p/ linkar)
cargo test -p gpon-domain --offline    # caminho rápido (sem compilar o Tauri)
cargo test -p gpon-app -p gpon-tl1 -p gpon-nokia-cli --offline   # o que a v1 ao vivo usa por baixo
bash scripts/verificar.sh              # gate completo: testes + lint de UI + build + régua da spec
```

Nesta máquina (toolchain GNU, sem MSVC) rodam 193 testes dos crates std-only — domínio 23,
transporte 30, TL1 32, Nokia CLI 17, cofre 7, mock 58, app 26; a casca (`suite-gpon`, 11 testes)
só é verificada com `cargo check -p suite-gpon --tests` local e `cargo test` no CI.

Parede de recursos: numa máquina com pouca RAM/poucos núcleos, **use `-j 4`**. Um build paralelo
(`-j 12`) já derrubou uma máquina de desenvolvimento; o build do Tauri é a parte pesada.

### Abrir a janela (as duas formas certas)

Um `cargo build`/`cargo run` **puro** produz binário em **modo dev**: o Tauri então NÃO embute o
frontend e aponta a janela para `devUrl` (http://127.0.0.1:1420). Se o Vite não estiver rodando, a
janela abre com `Could not connect to 127.0.0.1: Connection refused` — não é bug do app, é o binário
de desenvolvimento sem o servidor de desenvolvimento.

Desenvolvimento (Vite + janela, com hot reload) — da RAIZ do repo:

```bash
node ui/node_modules/@tauri-apps/cli/tauri.js dev
```

Binário autônomo (frontend embutido, não precisa de servidor):

```bash
node ui/node_modules/@tauri-apps/cli/tauri.js build --debug   # mais rápido, binário grande
node ui/node_modules/@tauri-apps/cli/tauri.js build           # release (mede a meta de tamanho)
./target/release/suite-gpon
```

Os ícones (`src-tauri/icons/`) foram gerados por `tauri icon` a partir de `icons/icon.png`
(PNG flat, sem gradiente — coerente com a decisão de UI).

Para apontar a spec de outro lugar:

```bash
GPON_SPEC=/caminho/para/SPEC.md cargo test -p gpon-domain
```

## Estado (Fase 0, ordem da §7)

| # | Passo | Estado |
|---|---|---|
| 1 | Esqueleto Tauri 2.x + SvelteKit/Svelte 5 + Bits UI, tema e tokens | **pronto** — UI builda, tema claro/escuro persistido, casca Rust compila |
| 2 | Core de domínio + trait `Transport` + manifesto de capacidades | **pronto** — domínio e `Transport` testados; manifesto em `crates/domain/capabilities.toml` (§3.1) com loader std-only e 7 testes (cobertura = 30 operações utilizáveis em A; evidência obrigatória; toda escrita declarada `experimental`; parser recusa chave/nível inválido) |
| 3 | `mock-ne-nokia` com 3 perfis (`nokia-7360` piloto A, `ma5800`, `ma5600t`) | **pronto** — fixtures por perfil (nokia-7360 montada de coleta real de 23/12/2026), catálogo por perfil, 48 testes (16 operações × 3 perfis) + busca por critério, ordem por hora de queda, volume de 1024 ONUs e fixture inválida |
| 4 | As 12 leituras da §7.1 ligadas na UI | **pronto** — fontes, conectividade (com a ressalva P3: mede o AMS, não a OLT), OLTs, detalhe da OLT, PONs, ONUs, busca, detalhe da ONU, perfis (`bandwidth`/`line`), alarmes, modo de autenticação e export de inventário; a análise de massiva funciona no mock e está desligada no NE ao vivo (v1 é leitura); o export é recusado no NE ao vivo pelo núcleo (R1) |
| 5 | Matriz de capacidades (§3.3) | **pronto** — `Ctrl+Shift+C`; coluna por módulo conectado, coluna de evidência vinda do manifesto do núcleo (`manifesto_capacidades`), selo experimental nas escritas, operação `—` não aparece como disponível |
| 6 | Badge "via {módulo}" (§3.4) + painel F1 (§5.1) | **pronto** — badge derivada do DTO da fonte (módulo · rótulo · glifo de evidência da operação), sem literal; painel F1 com a tecla F1 e "Ajuda > O que mudou", 5 blocos, `Esc` fecha e devolve o foco. Itens do F1 ainda ausentes: seletor de módulo, export CSV/A4, impressão e o checkbox P1 (§4.1 não tem linha observada) |

Escritas seguras (cofre real, prévia obrigatória, token de uso único de 120 s, auditoria JSONL)
seguem prontas — não são passo da §7, entram junto do passo 5 do escopo original.

O `tests/spec_sync.rs` compara o código com a **SPEC** (colunas B/C/D da §1.3 e a §7.2) e com a
**errata viva** `docs/DECISOES.md` (coluna A e módulo piloto). A SPEC v0.6.2 não está no repo
público (tem dado interno na §2): ela é lida de fora, por `GPON_SPEC` (default
`~/dev/suite-gpon-evidence/SPEC-suite-gpon-rust-tauri.md`); sem ela as checagens que dependem dela
avisam e pulam, e `GPON_SPEC_OBRIGATORIA=1` transforma a ausência em falha.

### O mock, por linha de comando

```bash
cargo run -q -p mock-ne-nokia --                          # lista os perfis
cargo run -q -p mock-ne-nokia -- --model nokia-7360        # resumo + self-test do piloto A
cargo run -q -p mock-ne-nokia -- --model ma5800 --catalogo   # + dicionário da família
cargo run -q -p mock-ne-nokia -- --model xyz              # erro de perfil desconhecido (exit 2)
```

As fixtures são texto simples (`tipo|campo=valor|...`, uma linha por registro). O que muda entre
famílias é o **dicionário MML** e os números do equipamento — o transporte e o contrato são os mesmos.
Os nomes MML são **placeholder de fixture**; os reais entram com a coleta de campo (Fase 2).

## v1 operacional (Nokia 7360, leitura ao vivo)

A tela tem **"＋ fonte ao vivo (Nokia)"** na árvore: id, host, OLT, usuário/senha do CLI (telnet 23)
e, opcionalmente, do TL1 (telnet 1023). O login é feito uma vez (cada login CLI gera alarme no AMS)
e o segredo vai para o cofre do Windows — o arquivo `fontes_ao_vivo.json` guarda só host/usuário/id.
No NE real, a v1 é **leitura**: massiva por hora de queda, export CSV, busca global e as 4 escritas
aparecem desligadas (o núcleo também recusa). Detalhes, canal por operação e limites honestos:
`docs/V1-OPERACIONAL-A.md`.

## CI e qualidade

`.github/workflows/ci.yml` roda dois jobs: `cargo test --workspace -j 4` e o build da UI — que roda
antes o lint anti-animação (`ui/scripts/no-animation.mjs`): se alguém animar a interface, **o build
falha** e nada é empacotado. O mesmo gate está em `scripts/verificar.sh` para rodar localmente.

## Por que os crates de domínio e transporte não têm dependências

É proposital: `cargo test` roda **offline** e sem hardware, e o núcleo não conhece transporte, banco
nem Tauri. A camada de rede real (telnet/SSH/SNMP) entra atrás do trait `Transport` — já está
implementada no `gpon-nokia-cli` (telnet 23/1023) e no `gpon-tl1`; o que segue sem dependência é o
contrato (`gpon-domain`, `gpon-transport`) e o núcleo de aplicação (`gpon-app`), e é por isso que
`cargo test` desses crates continua rodando sem hardware.

## A tela que resolve o trabalho chato

Selecionar a ONU do cliente → a PON dela → a suíte lista **todas as ONUs da PON ordenadas pela hora da
queda**, agrupa por janela (5 min por padrão, ajustável) e destaca o maior grupo como **possível
massiva**, com export CSV para abrir chamado. É a operação que hoje custa clicar em cada cliente para
comparar horários.

Fora do app (navegador), a UI entra em **modo demonstração** e avisa na tela; dentro do app, todo dado vem
do Rust por `CanonicalCmd`.

## Escrita: por que ela é chata de errar (e como a suíte trava)

Nenhuma operação que muda equipamento sai de um clique só. O fluxo é sempre:

1. **prévia** — a suíte mostra exatamente o que vai acontecer ("reiniciar a ONU SN — cliente (id) na
   PON 0/1") e devolve um token de uso único, válido por 120 s, que carrega *o pedido*;
2. **confirmação** — executa o que foi mostrado. Se a tela mudar depois da prévia, não muda o alvo;
3. **auditoria** — sucesso, falha e tentativa com token inválido viram linha em
   `auditoria.jsonl`, no diretório de dados do app.

A credencial nunca fica em arquivo: o que o app guarda é uma referência (`cofre://lab-1`) e o segredo
mora no cofre do sistema (Windows Credential Manager, Secret Service, Keychain). Se o cofre não estiver
disponível, a suíte **recusa** em vez de cair para texto — cair para texto é o que os legados faziam.

## Idioma da documentação

Documentação, mensagens de interface e comentários de tela são em **português do Brasil**.

README que vem de ferramenta é traduzido **ao entrar no repo** — foi o caso do `ui/README.md`, que era
o boilerplate em inglês do `sv create`. Se aparecer texto em inglês em documentação ou em tela, trate
como pendência e traduza na hora; não deixe "para depois".

O que **não** se traduz: identificadores de código — nomes de tipo, de crate, de comando Tauri e de
campo (`CanonicalCmd`, `Transport`, `get_onu_optical`, `WriteAck`). Eles são o contrato entre as
camadas e o que a spec e os testes conferem; renomear por estética quebra os dois.

