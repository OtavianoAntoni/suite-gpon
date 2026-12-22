# Regras de execução

Regras que valem para **toda sessão** que trabalha neste repositório — para o agente e para
qualquer script/ferramenta escrita por ele. Estão também no `AGENTS.md` (raiz) e na raiz do
workspace do projeto.

---

## R1 — Proibido comando de busca extensiva ou de alto consumo

**Decisão do dono (22/12/2026).** É proibido executar comando de busca extensiva, varredura ampla,
ou qualquer comando com risco de alto consumo de recursos — em equipamento de rede (OLT/NE/AMS),
no disco, na rede ou no build.

**Por que existe (medido, não teórico).** `RTRV-ONT::ALL::;` numa OLT Nokia 7360 deixou o NE em
`SARB` (*All Resources Busy*) por **~10 minutos** (18:41→18:50 em 22/12/2026), derrubando as
sessões de leitura seguintes. Um comando de leitura "inocente" travou recurso de equipamento em
produção.

### Proibido sem autorização prévia e explícita do dono

| Onde | Exemplos proibidos | O que fazer em vez disso |
|---|---|---|
| TL1 / CLI no NE | `RTRV-ONT::ALL::;`, `RTRV-COND-PON::ALL:::NEWONT;`, AID com `*` ou incompleto, `::ALL::` em objeto de ONT/card, varredura de várias OLTs, loop de login no inventário | apontar para **um AID completo** (`ONT-1-1-5-16-5`, `PON-1-1-5-16`); um comando por sessão; um alvo por vez |
| Rede | `nmap`/ping sweep de faixa, varredura de portas em massa, `for` sobre lista de IPs | testar **um host e uma porta**; para medir em outro, perguntar antes |
| Disco | `grep -r` / `find` em `~`, `C:`, `Documents` sem `maxdepth`/filtro; varrer centenas de jazigos/arquivos de uma vez | `search_files`/ripgrep com filtro e limite; diretório específico; `maxdepth` |
| Build | paralelismo alto (`-j` > 4), builds repetidos sem necessidade | `-j 1`, escopo por crate (`-p`) |

### Limites

1. **Alarme é exceção medida, não licença geral**: `RTRV-ALM-ALL::ALL:::MN,,NSA;` respondeu em
   segundos com saída curta — custo baixo e medido. É aceitável.
2. **Parar no primeiro sinal de custo**: resposta que não veio no tempo normal, `SARB`
   (*All Resources Busy*), lentidão ou saída gigante → encerrar a sessão, **não repetir**, esperar
   o NE liberar (confirmar com `RTRV-HDR;`) e registrar no `INDEX.md` da evidência.
3. **Nunca repetir um comando que pendurou** tentando variação de sintaxe. Se a sintaxe não
   apareceu, registrar como aberto e pedir o catálogo/documento ao AMS ou ao fabricante.
4. **Antes de qualquer varredura**: existe versão pontual (alvo único) equivalente? Se existir, é
   essa. Se não existir, a varredura só acontece com autorização do dono, dada antes — e entra no
   relatório (o que rodou, onde, por quê).
5. **Escrita em equipamento** segue prévia → token de uso único → auditoria (ver `README.md`).

---

## R2 — Consultar na web antes de executar qualquer comando

**Decisão do dono (22/12/2026).** Antes de executar **todo e qualquer comando** — terminal, script,
comando em equipamento (TL1/CLI), ferramenta externa, build — consulte a web (documentação /
referência) para **prever o que esperar** dele: o que faz, o que altera, tempo e volume de saída,
erros possíveis.

**Se a web não der dica nem pista do comando** (comando proprietário, release específica, sintaxe
rara): **não rode — pergunte ao dono** se deve, dizendo o que se sabe, o que se espera e o risco.

### Como se aplica

1. **Previsão escrita antes de rodar**: "espero X; se sair Y, paro". O relatório mostra a previsão
   e a saída real; divergência → parar e investigar antes de seguir.
2. **A consulta faz parte do trabalho.** Foi rodar comando atrás de comando numa OLT viva sem
   referência que produziu o `SARB` de 22/12 (ver R1).
3. **Sem pista = pergunta ao dono.** Não se inventa sintaxe nem se tenta "por analogia" em
   equipamento de produção.
4. **Nenhuma exceção** foi autorizada pelo dono até o momento. Quem achar que um comando dispensa
   consulta devolve a decisão ao dono.
5. **Soma-se à R1**: consultar na web não autoriza varredura — as duas regras valem juntas.

---

## Gate desta regra

O gate é o teste `crates/domain/tests/regra_de_execucao.rs` (roda em `cargo test`, portanto no CI
e no `scripts/verificar.sh`). Ele falha se:

- `docs/REGRAS-EXECUCAO.md` sumir ou perder a frase da regra;
- algum `.rs` do workspace (fora de `#[cfg(test)]`, que é onde a recusa é provada) voltar a conter
  um comando proibido:
  `RTRV-ONT::ALL`, `RTRV-COND-PON::ALL`, `RTRV-ONT-ALL`, `RTRV-ONTCARD::ALL`,
  `RTRV-PON::ALL` (a exceção `RTRV-ALM-ALL` é permitida e está testada);
- a regra **R2** (consultar na web antes de executar) sumir de `docs/REGRAS-EXECUCAO.md` ou do
  `AGENTS.md` — R2 é conduta de sessão, não dá para provar por teste de código; o gate cobra a
  permanência do texto nos dois lugares que são injetados/lidos em toda sessão.

Prova do gate (feita em 22/12/2026): com um arquivo contendo `RTRV-ONT::ALL::;` o teste falha
apontando arquivo e linha; removido o arquivo, passa.

## Histórico

| Data | Mudança |
|---|---|
| 22/12/2026 | R1 criada após `RTRV-ONT::ALL::` deixar a OLT em `SARB` por ~10 min |
| 22/12/2026 | R2 criada: consultar a web antes de executar qualquer comando; sem pista, perguntar ao dono |
