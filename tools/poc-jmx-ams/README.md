# PoC JMX do servidor 5520 AMS (porta 9999)

Prova, sem SDK da Nokia, que dá para falar com o servidor **5520 AMS** pelo mesmo caminho do
cliente (Eclipse RCP) usando o **usuário do analista** — e que o caminho da busca de ONT por
serial é o MBean `application.sma:service=SmaService` → `findCustomers(...)`.

> Ferramenta de investigação, **read-only**. Não escreve no servidor. Não imprime senha.
> R1/R2 do projeto continuam valendo: um host, uma porta, uma conexão por execução, `close()` no fim.

## O que foi descoberto no cliente (não é chute)

| Onde | Constante / chamada |
|---|---|
| `axs-mobject-remote-api.jar` → `RemoteJMXDispatcher` | `JMX_REMOTING_PROTOCOL = "service:jmx:remote://"`, `JMX_REMOTING_PORT = "9999"`, chaves `server`/`port`; `JMXConnectorFactory.connect(url, null)` (credencial pelo Subject/JAAS, não pelo env) |
| `gui.queries` → `CustomerQueryRunner` | `application.queries:service=queryService,type=vaddapp` → `QueryService.findCustomers(List, Collection)` |
| `axs-sma-api.jar` → `SmaService` | `findCustomers(List<CustomerCriteria>)`, `getSmaGroups()`, `getSmaAttributes()` |
| `axs-bidm-api.jar` | `CustomerCriteria(Map<MObjectType, List<CustomerCriteriaAttribute>>, CustomerOperator, value)`, `CustomerOperator {LIKE, EQUAL, CONTAINS, BEGIN_WITH, NOT_*}` |

## Como rodar

```bash
export AMS_HOST=<host-do-ams>
python run_poc.py --timeout 60 --call "application.sma:service=SmaService|getSmaGroups"
python run_poc.py --timeout 60 --mbeans "application.sma:service=SmaService"
python run_poc.py --timeout 60 --find ALCL00000000
```

Requer: cliente AMS instalado em `AMS_DIR` (default `~/Documents/Network/AMS`) — usa o `jdk/`
(1.8) e o `wildfly-client-all.jar` de `plugins/…platform…/lib`; credencial na seção "NBI AMS" do
cofre (`AMS_VAULT`).

## Medido em 23/12/2026 (servidor do cliente)

- conecta em `service:jmx:remote://<host>:9999` com Elytron (`AuthenticationConfiguration` +
  `withSsl`); 185 domínios, **1102 MBeans** nos domínios do AMS;
- `SmaService.getSmaGroups()` → 5 grupos, entre eles **ONT (id 21)**;
- `SmaService.getSmaAttributes()` → **132 atributos**, entre eles
  `bponOntSerialNumber` (`nemodel.iSAM.6.2:service=ont,type=mobject`, grupo ONT),
  `ontSerialNumberPseudo` e `bponPonDiscovOntSerialNum` (descoberta);
- `findCustomers(EQUAL bponOntSerialNumber, <serial>)` → **0** com um serial de coleta CLI;
  falta um serial que comprovadamente exista na base SMA do AMS para fechar a prova.

Detalhe do TLS: o servidor é autoassinado (CN=5520 AMS) e o keystore PKCS12 do cliente tem senha
cifrada ilegível pelo JVM; o PoC usa um TrustManager que aceita o certificado apresentado — **só
para PoC**. Produção deve fixar o certificado/impressão digital.
