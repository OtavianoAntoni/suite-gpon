# Codec TL1 (GR-833) + `ReplayTransport` — especificação

Leitura de respostas TL1 de OLT Nokia (módulo **A**, Fase 2a) **sem rede**. Base: transcrições
reais de 22/12/2026 (`suite-gpon-evidence/tl1-nokia-cucaragp3-20261222/`), rede sintetizada em
fase de sessão. Nada aqui inventa comando: cada verbo/sintaxe tem medição (ou é declarado ausente).

## Entradas

| Entrada | Forma |
|---|---|
| texto TL1 | transcrição de sessão (uma ou mais mensagens, podendo trazer ruído de telnet: `IP n`, `<`, `Enter Verb …`, `Would you like a TL1 login(T) or TL1 normal session(N) ? [N]:`) |
| linha de comando | gerada pelos builders (`RTRV-HDR;`, `RTRV-ONT::ONT-1-1-5-16-5::;`, `RTRV-PON::PON-1-1-5-16::;`, `RTRV-ONTCARD::ONTCARD-1-1-5-16-5-1::;`, `RTRV-ALM-ALL::ALL:::MN,,NSA;`, `ACT-USER::UID:CTAG::SENHA;`) |

## Saídas

```text
Mensagem { cabecalho: { sid, data, hora }, corpo }
Corpo = Resposta { ctag, status: Complido | Negado, eco: Option<cmd>, erro: Option<ErroTl1>, registros: Vec<registro> }
      | Autonoma { nivel: char, seq: u32, tipo: String, registros }
ErroTl1 { codigo: String, texto: String }
```

- `registros` = cada `"…"` do corpo (a quebra de linha do NE é colada de volta; `\"` vira `"`).
- `Aid` tipado: `Ont(r,s,slot,pon,ont)`, `Pon(r,s,slot,pon)`, `OntCard(…,card)`,
  `OntL2Uni(…,slot_ont,porta)`; `Display` devolve o AID como o NE escreve (`ONT-1-1-5-16-5`).

## Regras de leitura

1. Mensagem termina em `;`. Em DENY, depois do eco aparece a linha do **código** e o `/* texto */`.
2. O eco do comando vem em `/* <cmd> */` — é por ele que o `ReplayTransport` casa comando ↔ resposta.
3. Autônoma: `** <seq> REPT ALM <objeto>` (também ocorre `A <seq> REPT …`); corpo igual ao de uma
   resposta, sem `ctag`.
4. Ruído de telnet é ignorado; `parse_lote` devolve só as mensagens reconhecidas, na ordem.
5. `RTRV-ALM-ALL::ALL:::MN,,NSA;` é a **exceção** permitida (resposta curta, leve). Os builders
   **recusam** `::ALL::` em `RTRV-ONT`, `RTRV-PON`, `RTRV-ONTCARD` (regra R1) — ver o gate em
   `crates/domain/tests/regra_de_execucao.rs`.

## Códigos → `TransportError`

| Código | Significado medido | Mapeia para |
|---|---|---|
| `ICNC` | command code inválido (verbo/objeto não existe) | `NaoSuportado` |
| `IDNV` | dado inválido (AID/parâmetro) | `RespostaInvalida` |
| `ICNV` | comando inválido (verbo parcial) | `RespostaInvalida` |
| `PLNA` | *Privilege, Login Not Active* | `FalhaDoNe` |
| `SARB` | *Status, All Resources Busy* | `FalhaDoNe` |
| `SROF` | *Status, Requested Operation Failed* | `FalhaDoNe` |
| DENY sem código | senha errada etc. | `FalhaDoNe` |
| `COMPLD` ausente / texto sem mensagem | — | `RespostaInvalida` |

## `ReplayTransport` (implementa `gpon_transport::Transport`)

- Construído com o módulo + texto da transcrição (fixture) → `parse_lote` guarda as mensagens.
- `exec(CanonicalCmd)` gera a linha TL1, casa pelo `eco` e projeta no resultado canônico:
  - `GetOnu { onu }` → `RTRV-ONT::<aid>::;` → `CanonicalResult::Onu` (campos com evidência:
    `SN`, `DESC1`/`DESC2` → nome/descrição, `EQUIPID`, `SWVERACT`, `VENDORID`, `:IS-NR` → estado,
    `OnuId` = AID);
  - `ListAlarms` → `RTRV-ALM-ALL::ALL:::MN,,NSA;` → `CanonicalResult::Alarms` (aid, código de
    severidade, condição, data/hora);
  - demais operações → `NaoSuportado { modulo: "A", operacao }` (não há evidência de comando).
- Sem resposta para o comando → `NaoEncontrado { o_que: "resposta no replay", chave: cmd }`.

## Edge cases

- texto vazio / só ruído → `parse_lote` vazio; `exec` → `NaoEncontrado`.
- `COMPLD` sem registros (`RTRV-HDR;`) → `registros` vazio.
- resposta + autônomas no mesmo texto → ordem preservada.
- AID com `*`, `ALL` ou menos níveis → erro de AID (`RespostaInvalida` no builder).
- registro multi-linha (ONT tem 30+ linhas) → um único registro.
- `\,` e `\"` dentro de aspas → preservados como `,` e `"`.

## Não-objetivos (por falta de evidência, não por esquecimento)

- sessão de rede (telnet 1023, login), TLS, sem senha em log — fica para o adaptador de rede;
- `list_onus`, `list_profiles`, `get_onu_optical`: nenhum comando confirmado (`ICNC`/`ICNV`);
  `RTRV-ONT::ALL::;` está **proibido** (R1 — SARB de ~10 min);
- escritas (`ENT-ONT`, `ED-ONT`, `DLT-ONT`, `INIT-SYS`): só documentadas no playbook, não validadas.

## Evidência

| Fato | Artefato (22/12/2026) |
|---|---|
| `RTRV-HDR;` → COMPLD, sem registros | `raw/tl1_hdr_20261222.log` |
| `RTRV-ALM-ALL::ALL:::MN,,NSA;` → COMPLD, 6 registros | `raw/tl1_ro_20261222_b.log` |
| `RTRV-ONT::ONT-1-1-5-16-5::;` → COMPLD, 1 registro multi-linha | `raw/tl1_login_20261222b.log` |
| `RTRV-PON::PON-1-1-5-16::;` → COMPLD | `raw/tl1_sonda_20261222_a.log` |
| `RTRV-ONTCARD::ONTCARD-1-1-5-16-5-1::;` → COMPLD | `raw/tl1_sonda_20261222_a.log` |
| autônomas `REPT ALM ONT` / `SECACCESS` no meio | `raw/tl1_sonda_20261222_a.log` |
| `DENY PLNA` (ONT sem login), `IDNV`, `ICNC`, `ICNV`, `SARB`, `SROF` | logs `*_b`, `*_c`, `*_d`, `*_e` |
