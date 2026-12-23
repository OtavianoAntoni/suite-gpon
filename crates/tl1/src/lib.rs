//! Codec TL1 (GR-833) + `ReplayTransport` para o módulo **A** (Nokia), Fase 2a.
//!
//! - [`aid`]: AID tipado no formato da Nokia (`ONT-1-1-5-16-5`) — `*`/`ALL` são recusados (R1).
//! - [`codec`]: leitura de respostas `COMPLD`/`DENY` e de autônomas `REPT ALM`, com o ruído de
//!   telnet da sessão descartado.
//! - [`comando`]: builders só dos verbos com resposta `COMPLD` medida; `recusar_varredura` é a
//!   regra R1 em código.
//! - [`erro`]: `ICNC`/`IDNV`/`ICNV`/`PLNA`/`SARB`/`SROF` → [`gpon_transport::TransportError`].
//! - [`replay`]: `Transport` de replay (offline) que serve `GetOnu` e `ListAlarms`.
//! - [`sessao`]: sessão TL1 **viva** (telnet 1023) — login de terminal, `ACT-USER`, prompt T/N.
//! - [`transport`]: `Tl1Transport` — `GetOnu` e `ListAlarms` sobre a sessão viva.
//!
//! Especificação: `docs/CODEC-TL1.md`. Evidência: `suite-gpon-evidence/tl1-nokia-cucaragp3-20261222/`.

pub mod aid;
pub mod codec;
pub mod comando;
pub mod erro;
pub mod replay;
pub mod sessao;
pub mod transport;

pub use aid::{Aid, ErroAid};
pub use codec::{parse, parse_lote, Cabecalho, Corpo, ErroTl1 as ErroTl1Resposta, Mensagem, Status};
pub use comando::{act_user, recusar_varredura, rtrv_hdr, rtrv_ont, rtrv_ontcard, rtrv_pon, RTRV_ALM_ALL};
pub use replay::ReplayTransport;
pub use sessao::{ErroTl1, SessaoTl1, SessaoTl1Roteirizada, TelnetTl1};
pub use transport::{Tl1Config, Tl1Transport};
