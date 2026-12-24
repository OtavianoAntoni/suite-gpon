//! Adaptador A (Nokia 7360) por CLI — o que a medição de 23/12/2026 sustenta.
//!
//! - [`parse`]: parsers do `xml` do `show equipment ont …` / `show equipment slot` / perfis de QoS.
//! - [`sessao`]: login telnet 23 dirigido por prompt, paging e a regra R1 (`comando_permitido`).
//! - [`transport`]: [`transport::CliTransport`] — o `Transport` canônico sobre a CLI.
//! - [`replay`]: [`replay::ReplaySessao`] — a sessão sem rede, a partir das fixtures (§7.3 (a)).

pub mod adaptador;
pub mod parse;
pub mod replay;
pub mod sessao;
pub mod transport;
