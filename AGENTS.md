# AGENTS.md — Suíte GPON

Regras que valem para **toda sessão** neste repositório (agente e scripts escritos por ele).
Documento da regra + gate: `docs/REGRAS-EXECUCAO.md`.

## R1 — Proibido comando de busca extensiva ou de alto consumo (dono, 22/12/2026)

Proibido executar comando de busca extensiva, varredura ampla, ou qualquer comando com risco de
alto consumo de recursos — em OLT/NE/AMS, no disco, na rede ou no build.

Motivo medido: `RTRV-ONT::ALL::;` numa OLT Nokia 7360 deixou o NE em `SARB` (*All Resources Busy*)
por ~10 minutos (18:41→18:50, 22/12/2026), derrubando as sessões seguintes.

| Onde | Proibido sem autorização prévia do dono | Em vez disso |
|---|---|---|
| TL1 / CLI no NE | `RTRV-ONT::ALL::;`, `RTRV-COND-PON::ALL:::NEWONT;`, AID com `*`/incompleto, `::ALL::` em ONT/card, varrer várias OLTs, loop de login no inventário | um AID completo (`ONT-1-1-5-16-5`, `PON-1-1-5-16`), um comando por sessão, um alvo por vez |
| Rede | `nmap`/ping sweep, varredura de portas em massa, `for` sobre lista de IPs | um host e uma porta |
| Disco | `grep -r`/`find` em `~`/`C:`/`Documents` sem `maxdepth`/filtro, varrer centenas de arquivos | `search_files`/ripgrep com filtro e limite |
| Build | `-j` > 4, builds repetidos sem necessidade | `-j 1`, escopo por crate (`-p`) |

Limites: (1) `RTRV-ALM-ALL::ALL:::MN,,NSA;` é exceção medida (resposta curta, custo baixo);
(2) ao ver `SARB`, lentidão ou saída gigante — encerrar a sessão, **não repetir**, esperar o NE
liberar (confirmar com `RTRV-HDR;`) e registrar no INDEX da evidência; (3) nunca repetir comando
que pendurou variando sintaxe — registrar como aberto e pedir catálogo/documento ao AMS ou ao
fabricante; (4) se não houver versão pontual, a varredura só com autorização do dono, dada antes.

Gate: `crates/domain/tests/regra_de_execucao.rs` (roda em `cargo test`; falha se o documento sumir
ou se algum `.rs`/`.ts` voltar a conter um dos comandos proibidos).

## R2 — Consultar na web antes de executar qualquer comando (dono, 22/12/2026)

Antes de executar **todo e qualquer comando** (terminal, script, TL1/CLI em equipamento, ferramenta
externa, build), consulte a web para **prever o resultado** (o que faz, o que altera, tempo, volume
de saída, erros possíveis). Escreva a previsão antes e compare com a saída real; divergência →
parar e investigar.

**Se a web não der dica nem pista do comando** (proprietário, release específica, sintaxe rara):
não rode — **pergunte ao dono**, dizendo o que se sabe, o que se espera e o risco.

Sem exceção autorizada até o momento. Soma-se à R1: consultar não autoriza varredura.

## Mapa do projeto

- Substitui 4 clientes legados: A = Nokia/ALU 5520 AMS · B = ZTE U31 · C = Huawei U2000 ·
  D = FiberHome UNM2000. Stack Rust + Tauri 2 + SvelteKit/Svelte 5.
- Decisões que sobrepõem a SPEC: `docs/DECISOES.md` (errata > SPEC; medição não muda por decisão).
- Piloto do adaptador = **A (Nokia, TL1 + CLI-XML)**; a UI espelha o AMS. O código já é A: fixture
  `nokia-7360` no `mock-ne-nokia` e `PHASE1_MODULE = Module::A` (23/12/2026).
- **v1 operacional = leitura ao vivo no 7360** (CLI telnet 23 + TL1 telnet 1023), cadastro de fonte
  pela tela com segredo no cofre; escritas e massiva por hora de queda **desligadas** no NE real.
  Spec curta e limites honestos em `docs/V1-OPERACIONAL-A.md`.
- Restrições de ouro: sem runtime dos legados · sem credencial em arquivo (cofre) · UI sem
  animação (o build quebra) · Fases 0–1 com testes 100% mock.
- Estilo de trabalho do dono: respostas curtas em pt-BR com comando + saída real; sem roteiro de
  terminal para ele (ele quer launcher/artefato pronto).
- **Commit/push: automático a cada novidade** (decisão do dono, 23/12/2026 — a regra anterior, de
  só comitar com pedido explícito, foi revogada). Comitar, empurrar para `origin/main` e conferir o
  CI; não deixar trabalho verificado parado no disco.
