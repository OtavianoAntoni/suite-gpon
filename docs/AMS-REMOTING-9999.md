# AMS 5520 — protocolo da porta 9999 (o que já foi medido e decodificado)

Documento de trabalho da opção 1 (cliente Rust falando o protocolo do AMS). Tudo aqui foi medido
em 23/12/2026 com o PoC Java (`tools/poc-jmx-ams/`) e captura de bytes (`mitm`/proxy local);
o lado Java é o cliente AMS 9.7.15 (JBoss Remoting **5.0.20.Final**, Elytron 1.14.1, XNIO 3.8.4).

## Sequência de abertura (medida)

```
TCP connect <host>:9999
S→C  [u32 19] 00 | 00 10 | "5520AMS-(nome do site informado pelo servidor)"            GREETING (o servidor fala primeiro)
C→S  [u32 44] 01 <caps>                                 CAPABILITIES
S→C  [u32 65] 01 <caps: STARTTLS + SASL mech "PLAIN">   CAPABILITIES
C→S  [u32 1]  07                                       STARTTLS
S→C  [u32 1]  07                                       STARTTLS
C→S  0x16 0x03 …                                        ClientHello (TLS, cliente inicia)
```

- Framing: `[u32 BIG-ENDIAN tamanho][1 byte opcode][payload]`.
- Capacidade: `id(1) | tam(1) | valor(tam)` — `ProtocolUtils.writeString/writeEmpty/writeByte/writeInt`.
- Opcodes (`org.jboss.remoting3.remote.Protocol`, tag `5.0.20.Final`): GREETING 0, CAPABILITIES 1,
  AUTH_REQUEST 2, AUTH_CHALLENGE 3, AUTH_RESPONSE 4, AUTH_COMPLETE 5, AUTH_REJECTED 6, STARTTLS 7,
  NAK 8, CHANNEL_OPEN_REQUEST 0x10, CHANNEL_OPEN_ACK 0x11, SERVICE_NOT_FOUND 0x12,
  CHANNEL_SHUTDOWN_WRITE 0x20, CHANNEL_CLOSED 0x21, MESSAGE_DATA 0x30, MESSAGE_WINDOW_OPEN 0x31,
  MESSAGE_CLOSE 0x32, CONNECTION_ALIVE 0xF0, CONNECTION_CLOSE 0xFF.
- Capabilities (`Protocol.CAP_*`): VERSION 0, SASL_MECH 1, STARTTLS 2, ENDPOINT_NAME 3,
  MESSAGE_CLOSE 4, VERSION_STRING 5, CHANNELS_IN 6, CHANNELS_OUT 7, AUTHENTICATION 8.
- **SASL oferecido pelo servidor: só `PLAIN`** (sobre TLS). Sem DIGEST-MD5/SCRAM.
- **TLS só depois do STARTTLS** — a 9999 crua é plaintext: um ClientHello direto morre com
  `WRONG_VERSION_NUMBER`. (Armadilha: quem tentar `rustls` no socket cru falha na hora.)

## Camadas seguintes (o que falta decodificar)

1. `AUTH_REQUEST`/`AUTH_RESPONSE`/`AUTH_COMPLETE` (SASL PLAIN: `\0 usuário \0 senha` em base64,
   conforme RFC 4616) — dentro do TLS.
2. `CHANNEL_OPEN_REQUEST` para o serviço (esperado `jmx`) e `CHANNEL_OPEN_ACK`.
3. `MESSAGE_DATA`: payload jboss-marshalling ("river") com a chamada JMX (`invoke`) — o cliente
   `remoting-jmx` empacota a chamada `MBeanServerConnection` e o servidor devolve os objetos
   (ex.: `CustomerDataVO`, `MObjectId`) serializados no mesmo protocolo.

## Alvos JMX já confirmados (via PoC)

- `application.sma:service=SmaService` — `getSmaGroups()`, `getSmaAttributes()`,
  `findCustomers(List<CustomerCriteria>)`.
- `application.queries:service=queryService,type=vaddapp`.
- `application.nelist:service=ne,type=mobject`.

## Onde está a verdade (fontes)

- `github.com/jboss-remoting/jboss-remoting` **tag 5.0.20.Final** — `Protocol`, `ProtocolUtils`,
  `ClientConnectionOpenListener` (envia CAPABILITIES, lê GREETING/CAPABILITIES, faz STARTTLS),
  `ServerConnectionOpenListener` (envia GREETING + CAPABILITIES), `RemoteConnectionHandler`
  (AUTH_*, CHANNEL_OPEN_*, MESSAGE_*), `RemoteReadListener`.
- `github.com/jboss-remoting/jboss-marshalling` — protocolo "river".
- `wildfly-client-all.jar` (no cliente AMS) — `org.jboss.remotingjmx` (239 classes) e
  `org.wildfly.security.auth.client` (Elytron).
