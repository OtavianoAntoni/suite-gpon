# Medição pendente no módulo A — o que falta medir, com que risco (24/12/2026)

Pesquisa web (R2) de 24/12/2026: **nenhum manual oficial Nokia** da release R6.x foi lido (o CLI Command
Guide/TL1 é documento do portal Nokia; o Scribd onde aparece não respondeu). Tudo abaixo é **indício de
terceiro** — serve para pedir autorização de **um** teste pontual, não para rodar por analogia.

Regra que vale para cada linha: **um** alvo (um AID completo), **um** comando, uma sessão; se a resposta
não vier no tempo normal ou vier `SARB`, encerrar e registrar (R1). Login CLI gera **alarme major** no
AMS; login errado impõe cool-down de ~4 min.

| # | Operação | Candidato (indício) | Fonte | Teste pontual mínimo | Risco |
|---|---|---|---|---|---|
| 14 | `list_services` | `info configure equipment ont interface 1/1/<slot>/<pon>/<ont>`; `show equipment ont interface <idx> detail` | netcamp.ch/guides/nokia/nokia-isam-7360-cli-commands · idrusfirmansyah.blogspot.com/2020/08 | um `info configure equipment ont interface` de **uma** ONT | baixo (leitura de um alvo) |
| 14b | `list_services` (VLAN/UNI) | `show interface port uni:<idx>` | idem | uma ONT | baixo |
| 14c | `list_services` (GEM/T-CONT) | **nenhum comando em fonte pública** | — | — | — |
| 17 | `get_performance` | `show vlan current-15min-stats port <idx> <vlan> detail`; `show trouble-shooting statistics interface <idx> user port vlan <vlan>` | netcamp (F1) | uma porta UNI, uma VLAN | baixo; coleta PM pode estar desligada (aí a resposta é vazia/zerada) |
| 18 | `list_tasks` | `show equipment ont sw-download` (status de download/upgrade) | netcamp (F2) | um comando, sem alvo | médio: escopo provavelmente NE inteiro (saída grande?) — medir tamanho antes |
| 20 | `download_backup` | leitura: `show software-mngt upload-download`; ação: `admin software-mngt database upload` | netcamp (sftp-backup) | **só a leitura**; o upload é escrita e depende de servidor FTP/SFTP configurado | leitura baixa; ação **fora** (escrita) |
| 11 | `list_onu_register_history` | `show equipment ont operational-data <idx>` (pode trazer Dying Gasp) | Scribd (upload de usuário) | uma ONT | baixo; indício fraco |
| 11b | motivo de queda por SNMP | OID `.1.3.6.1.4.1.637.61.1.35.10.1.1.88` (256 = DyingGasp, 2 = LOS) | github.com/gondimcodes/signalhunter | GET de um índice conhecido — **o índice da ONT não é público** | descobrir o índice exige walk (varredura — R1) |
| 9b | óptica por SNMP | `.637.61.1.35.10.14.1.2` (Rx), `.14.1.3` (Tx), `.18.1.2` (Rx na OLT), `.1.1.5` (serial ONU) | idem + fórum LibreNMS | idem: falta a codificação do índice | walk = varredura (R1) |
| 7 | busca de ONT por serial no NE | `show equipment ont index sn:<serial>` | **não confirmado nem refutado** (só título de release note em resumo de busca) | perguntar ao dono se pode ler a ajuda do próprio NE (`?`) — R2 proíbe tentar por analogia | login gera alarme major |
| 4 (AMS) | alarmes pelo AMS | nenhum MBean do AMS em fonte pública; quem tem é o **5529 OAD** (`oad/services/AlarmRetrievalMgr`, SOAP, `ScopeFilter` por equipamento; JMS 1099) | guia IBM do probe (cópia de terceiro) | **depende de existir OAD na rede** — pergunta ao dono | lista o sistema todo se sem filtro |
| 9 (AMS) | detalhe por `moid` | nada público; NBI tem `getManagedElement` / `getTP` (SOAP) | doc NBI local | medir 1 objeto | baixo |

## O que destravaria tudo

1. **CLI Command Guide + TL1 da release R6.x** do 7360 FX (portal Nokia). Com ele, cada linha acima vira
   comando confirmado e o teste pontual deixa de ser aposta.
2. Saber se existe **5529 OAD / IDM** na rede (os únicos caminhos documentados para alarme e inventário
   fora do NE passam por esses produtos).

## O que **não** está pendente de medição (já entregue em código, 24/12/2026)

- `get_onu_optical` por CLI (comando medido em 23/12) — ligado no contrato, transporte, app e tela.
- `get_profile` (mesma fonte de `list_profiles`) — ligado.
- recusa com motivo em todas as operações sem comando.
