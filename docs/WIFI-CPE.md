# WiFi/SSID do CPE (ONT HGU Nokia) — proposta de capacidade nova

**Status:** proposta de desenho (28/12/2026). **Nenhuma linha de código ainda** — o canal não foi
medido. Demanda de origem: `docs/DEMANDAS.md` (28/12/2026).

Contexto: cliente pede troca de credenciais WiFi (SSID). O Suite GPON hoje só fala **OLT** (CLI/TL1,
adaptador A) e **AMS** (JMX/SMA). O SSID **não existe** em nenhum desses canais — a coleta está em
`docs/DEMANDAS.md` §2026-12-28 e no pacote local de evidência.

---

## 1. O que já está medido (não reabrir)

| Fato | Evidência |
|---|---|
| OLT 7360: ajuda `?` de `show equipment ont` **sem** família wifi/wlan | `cli-help-20261224` (20 consultas) |
| OLT 7360: `debug-command ?`, `oam ?`, `tools ?` e `tools perform ?` também **sem** WiFi/OMCI (28/12, `SDP-01`) | `wifi-...-20261228/cli-help-20261228` |
| AMS: SMA (132 attrs), objeto `ont`, MBeans (1.105), DDL, docs do cliente 9.7.15 — **nada** de WiFi | `ams-poc-jmx-20261223`, `ams-ddl-20261223` |
| AMS: `ontEquippedType` dá o **modelo** da ONT (`G-1425G-B`, `G-1426G-A`; os dois `hgu`) | `coleta-ALCLFCD51B75` (24/12), `wifi-...-20261228` (28/12) |
| AMS: **HDM (TR-069)** tem MBeans (`application.hdm:*`) mas **não há licença HDM** e `hdmInfoActivated = null` nas ONTs | `ams-licencas-20261224`, `wifi-.../raw/ams-02-byid.txt` |
| AMS: `ontIpHost` existe só para ONT **com VoIP**; o atributo do IP volta `IdmNotExistedAttribute` por `queryData`; a ONT de um cliente sem VoIP **não tem** objeto `ontIpHost` | `wifi-.../raw/ams-01-qdne.txt`, `ams-01-qdna.txt`, `ams-01-qd.txt` |
| Cofre: CPE só **Huawei** (`adminEp`) — não há credencial de ONT Nokia | `credenciais_cpe.md` |

**Conclusão medida:** o SSID vive **na ONT**. Para ler ou trocar, o Suite GPON precisa de um canal
que hoje não tem: **falar com a ONT (CPE)**.

---

## 2. Pré-requisitos que ainda bloqueiam qualquer código (todos "a confirmar")

| # | O que falta | Por que bloqueia | Como medir |
|---|---|---|---|
| 1 | **Como chegar na ONT** (IP de gerência? VLAN de gerência? LAN do cliente?) | sem endereço, não há transporte | 1) ~~`?` em `debug-command`/`oam`/`tools`~~ — **medido 28/12, nada**; 2) NE: `show equipment ont interface <AID> detail` / `info configure` já medidos **não** trazem IP host; 3) AMS: sem objeto `ontIpHost` para ONT sem VoIP (medido 28/12) e o atributo de IP volta `IdmNotExistedAttribute`; 4) **confirmar com a operação** (caminho usado hoje) |
| 2 | **Forma da UI da ONT**: HTTP ou HTTPS, porta, rota, se é HTML ou API | parser depende disso; a web (R2) não está acessível nesta estação | abrir a UI da ONT (1 host, 1 porta) depois de 1 |
| 3 | **Credencial de admin da ONT** (por modelo? por cliente?) | sem credencial não há leitura | analista/operação; cofre hoje não tem |
| 4 | Se há **comando OMCI** no OLT que leia WLAN | alternativa ao HTTP; evitaria sourcing | **medido 28/12: não** — `debug-command`, `oam`, `tools`, `tools perform` sem WiFi/OMCI |

> **Regra:** nada de varrer endereços de ONT (R1). O endereço tem que vir de cadastro/inventário.

---

## 3. Desenho proposto (encaixe no que já existe)

### 3.1 Domínio / operações canônicas

Duas operações novas, no mesmo formato das outras:

| Operação | Tipo | Entrada | Saída |
|---|---|---|---|
| `get_cpe_wifi` | leitura | SN da ONT (ou id do CPE) | `CpeWifi { ssid_2g, ssid_5g, seguranca, canal_2g, canal_5g, banda, oculta }` — **só campos medidos**; `Option` no que a UI da ONT não trouxer |
| `set_cpe_wifi` | escrita | SN + campos novos | `WriteAck` (mesmo contrato das escritas de ONU) |

Decisão do dono necessária: a matriz da §1.3 tem **33 operações congeladas**. Ou estas duas entram
como 34 e 35 (mexe no manifesto e na paleta `Ctrl+K`), ou a capacidade CPE fica **fora** do manifesto
como um segundo eixo ("CPE") — recomendo o segundo, porque o escopo da suíte é o **NE**, e CPE é
outro alvo (ver 3.4).

### 3.2 Transporte — crate novo

`crates/cpe-nokia-http/` implementando `Transport` (crates/transport/src/lib.rs), no mesmo molde de
`nokia-cli` e `tl1`:

- `sessao.rs`: login na UI da ONT, cookie/basic conforme o que a medição (item 2) mostrar; **R1 em
  código** (1 ONT por chamada; recusa qualquer varredura de faixa).
- `parse.rs`: extrai SSID/segurança/canal do HTML **ou** JSON medido — com fixture anonimizada.
- `transport.rs`: `GetCpeWifi` → `CanonicalResult::CpeWifi(..)`; `SetCpeWifi` → `NaoSuportado` na v1
  (escrita desligada, igual às 4 escritas de ONU).

### 3.3 Cofre

Chaves novas, por **serial** (não por modelo — o modelo não identifica o cliente):
`cofre://cpe/<SN>/usuario` e `cofre://cpe/<SN>/senha`. O DTO expõe só `credencial_ref`, como já é a regra.

### 3.4 Diagnóstico de escopo — **CPE não é NE**

`Module` hoje é A/B/C/D (os 4 clientes legados). Aqui a fonte é o **CPE**. Recomendo:
`Module::Cpe` ou, preferindo não mexer no enum, um campo `alvo: Alvo::{Ne, Cpe}` na fonte. Sem
decidir isso agora não se escreve a DTO.

### 3.5 App / Tauri / UI

- `Aplicacao::adicionar_cpe(serial, host, usuario_ref, senha_ref)` — mesmo padrão de
  `adicionar_fonte_ao_vivo` (autentica antes de gravar; segredo só no cofre).
- `Aplicacao::cpe_wifi(serial)` → DTO.
- UI: bloco **"WiFi"** no detalhe da ONU (já existe o cartão com ficha/óptica/operacional), com
  selo de origem (`origem(...)`, o teste `test:selo` cobre) e a mesma frase honesta de "não informado"
  quando o canal não estiver conectado.
- Escrita (`set_cpe_wifi`): desligada na v1 — `guarda` já tem a mesma trava de `previa_escrita_de`
  para fonte ao vivo; quando ligar, segue prévia → confirmação → auditoria (README do repo).

### 3.6 Mock e testes

`crates/mock-cpe-nokia/` com fixture da página/resposta real (anonimizada) + os mesmos testes de
contrato (transporte, R1, parser). Nada vai ao NE vivo sem fixture.

---

## 4. Fases

| Fase | Entrega | Pré-requisito |
|---|---|---|
| **F0** | medir o canal: como chegar (1), a forma da UI (2), a credencial (3) e, se houver, OMCI (4) | analista/operação |
| **F1** | crate + mock + parser + testes offline | F0 |
| **F2** | leitura ao vivo de 1 ONT (por SN) | F1 |
| **F3** | `set_cpe_wifi` atrás da trava + auditoria | decisão do dono |

---

## 5. Riscos e regras que valem

- **R1:** a coleta é de **um** CPE por chamada; endereço vem de cadastro; nada de varredura de faixa
  de IPs de ONT.
- **R2:** antes de qualquer rota/endpoint novo da ONT, documentar a fonte (web do fabricante ou o
  próprio espelho da UI).
- **Segredo:** senha da ONT **nunca** em arquivo/argv/repo; só `keyring` (`gpon-cofre`).
- **Reprovado por desenho:** ler SSID via AMS (não existe), via HDM (sem licença), via `queryData`
  de `ontIpHost` (atributo volta `IdmNotExistedAttribute`).
