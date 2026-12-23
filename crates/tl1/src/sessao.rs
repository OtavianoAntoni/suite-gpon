//! Sessão TL1 **viva** no NE Nokia 7360 (telnet 1023) — o que a medição de 22/12/2026 provou.
//!
//! Sequência medida (`suite-gpon-evidence/tl1-nokia-cucaragp3-20261222/`):
//! 1. TCP em `host:1023`; o NE responde negociação telnet (IAC) e um splash;
//! 2. o operador manda **usuário** e depois **senha**, uma linha cada, sem prompt fixo;
//! 3. a cada comando o NE imprime `Would you like a TL1 login(T) or TL1 normal session(N) ? [N]:`
//!    → respondemos `N` e continuamos lendo (é o que o script de coleta fazia);
//! 4. `RTRV-ALM-ALL` funciona sem login; `RTRV-ONT` exige `ACT-USER` antes (senão `DENY PLNA`).
//!
//! Nada aqui registra a senha: o texto enviado nunca entra em mensagem de erro.

use crate::codec::{self, Corpo, Mensagem, Status};
use crate::comando;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroTl1(pub String);

impl std::fmt::Display for ErroTl1 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for ErroTl1 {}

/// O que o adaptador precisa de uma sessão TL1: mandar **uma** linha e receber o texto.
pub trait SessaoTl1: Send {
    /// Envia uma linha TL1 (sem CRLF) e devolve o texto bruto recebido (respostas + autônomas).
    fn executar(&mut self, linha: &str) -> Result<String, ErroTl1>;

    /// `ACT-USER::<uid>:<ctag>::<senha>;` — a sessão TL1 propriamente dita.
    fn logar(&mut self, uid: &str, senha: &str) -> Result<(), ErroTl1>;

    /// Encerra a sessão com `LOGOFF;` (medido: `COMPLD LOGGED OUT OK`). Falha é ignorada —
    /// o objetivo é não deixar sessão TL1 pendurada no NE.
    fn encerrar(&mut self) {
        let _ = self.executar("LOGOFF;");
    }
}

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;

/// Tira a negociação telnet (IAC), o `\r` e normaliza para texto. Mesmo tratamento do CLI.
pub fn limpar(bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == IAC && i + 1 < bytes.len() {
            match bytes[i + 1] {
                251..=254 => i += 3,
                SB => {
                    let mut j = i + 2;
                    while j + 1 < bytes.len() && !(bytes[j] == IAC && bytes[j + 1] == SE) {
                        j += 1;
                    }
                    i = j + 2;
                }
                _ => i += 2,
            }
            continue;
        }
        if b != 13 {
            out.push(b);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// O prompt de escolha de sessão que o NE imprime a cada comando (medido).
fn pergunta_de_sessao(texto: &str) -> bool {
    let t = texto.to_ascii_lowercase();
    t.contains("session(n)") && t.contains('?')
}

/// O que o NE responde quando o usuário/senha do telnet não vale.
fn login_recusado(texto: &str) -> bool {
    let t = texto.to_ascii_lowercase();
    t.contains("incorrect") || t.contains("denied") || t.contains("invalid") || t.contains("failed")
}

pub struct TelnetTl1 {
    stream: TcpStream,
    /// Quanto tempo esperar sem dado antes de considerar a resposta terminada.
    quiet: Duration,
}

/// TCP com prazo: resolve o nome e tenta cada endereço com `connect_timeout`.
fn conectar_tcp(host: &str, porta: u16, limite: Duration) -> Result<TcpStream, String> {
    let end = format!("{host}:{porta}");
    let addrs = end.to_socket_addrs().map_err(|e| format!("resolver {end}: {e}"))?;
    let mut ultimo = "nenhum endereço resolvido".to_string();
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, limite) {
            Ok(s) => return Ok(s),
            Err(e) => ultimo = e.to_string(),
        }
    }
    Err(ultimo)
}

impl TelnetTl1 {
    /// Abre a sessão TL1. **Medido em 22/12/2026 no 7360:** a porta 1023 é um terminal TL1 puro —
    /// não existe prompt de usuário/senha; o que se digita é lido como comando (o script de coleta
    /// mandava `SUPERUSER` e a OLT respondia `not a valid command code`). Só se o NE mostrar
    /// `login:` (outra release/terminal) é que se manda usuário e senha.
    pub fn conectar(
        host: &str,
        porta: u16,
        usuario: &str,
        senha: &str,
        timeout: Duration,
    ) -> Result<Self, ErroTl1> {
        let end = format!("{host}:{porta}");
        // `connect_timeout`: NE fora do ar não pode deixar a janela do app parada no start.
        let stream = conectar_tcp(host, porta, timeout.min(Duration::from_secs(8)))
            .map_err(|e| ErroTl1(format!("conectar {end}: {e}")))?;
        stream.set_read_timeout(Some(Duration::from_millis(300))).ok();
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .map_err(|e| ErroTl1(format!("set_write_timeout: {e}")))?;
        // `quiet` de 2,5 s: mesma janela do script que mediu o NE em 22/12. Menor que isso
        // (1,5 s medido em 23/12) fazia o prompt T/N chegar depois do corte e comer o comando seguinte.
        let mut s = Self { stream, quiet: Duration::from_millis(2500) };

        // Sequência **medida** em 22/12/2026 (transcrição `tl1_login_20261222b.log`): splash, duas
        // linhas que o terminal descarta (usuário e senha) e depois `T`, que escolhe a *sessão de
        // login TL1*. Sem o `T` o NE responde ao `ACT-USER` com `ICNV "No command code entered"`
        // (medido em 23/12) — e responder `N` no prompt deixa a sessão em modo normal, onde o
        // `ACT-USER` não é aceito. Quem pergunta T/N durante os comandos é tratado em `ler`.
        let _ = s.ler(timeout, false, Duration::from_secs(4))?;
        s.enviar(usuario)?;
        let _ = s.ler(timeout, false, Duration::from_secs(4))?;
        s.enviar(senha)?;
        let t = s.ler(timeout, false, Duration::from_secs(4))?;
        if login_recusado(&t) {
            return Err(ErroTl1(format!(
                "login TL1 recusado pelo NE em {end} (usuário {usuario})"
            )));
        }
        s.enviar("T")?;
        let _ = s.ler(timeout, false, Duration::from_secs(4))?;
        Ok(s)
    }

    /// Um Enter (CR) por linha. CRLF fazia o terminal TL1 ler a segunda metade como linha
    /// vazia -> "No command code entered." + prompt Enter Verb, e o comando seguinte era
    /// descartado quando um alarme autonomo chegava junto (medido em 23/12).
    fn enviar(&mut self, texto: &str) -> Result<(), ErroTl1> {
        self.stream
            .write_all(format!("{texto}\r").as_bytes())
            .map_err(|e| ErroTl1(format!("enviar: {e}")))?;
        self.stream.flush().ok();
        Ok(())
    }

    /// Responde a negociação telnet: `DO x` → `WONT x`, `WILL x` → `DONT x` (não queremos nada).
    fn negociar(&mut self, chunk: &[u8]) -> Result<(), ErroTl1> {
        let mut i = 0;
        let mut resp = Vec::new();
        while i + 2 < chunk.len() {
            if chunk[i] == IAC {
                let (cmd, opt) = (chunk[i + 1], chunk[i + 2]);
                if cmd == DO {
                    resp.extend_from_slice(&[IAC, WONT, opt]);
                } else if cmd == WILL {
                    resp.extend_from_slice(&[IAC, DONT, opt]);
                }
                i += 3;
            } else {
                i += 1;
            }
        }
        if !resp.is_empty() {
            self.stream
                .write_all(&resp)
                .map_err(|e| ErroTl1(format!("negociação telnet: {e}")))?;
            self.stream.flush().ok();
        }
        Ok(())
    }

    /// Lê até ficar `quiet` sem dado novo. `espera_primeiro` é quanto esperar pelo **primeiro**
    /// byte (o NE pode demorar a responder a um comando). Responde `N` ao prompt de sessão.
    fn ler(
        &mut self,
        limite: Duration,
        responder_prompt: bool,
        espera_primeiro: Duration,
    ) -> Result<String, ErroTl1> {
        let ini = Instant::now();
        let mut buf: Vec<u8> = Vec::new();
        let mut texto = String::new();
        let mut ultimo_dado = Instant::now();
        let mut recebeu = false;
        let mut respondeu = false;
        let mut chunk = [0u8; 4096];
        while ini.elapsed() < limite {
            match self.stream.read(&mut chunk) {
                Ok(0) => {
                    if texto.is_empty() {
                        return Err(ErroTl1("conexão encerrada pelo NE antes de responder".into()));
                    }
                    break;
                }
                Ok(n) => {
                    self.negociar(&chunk[..n])?;
                    buf.extend_from_slice(&chunk[..n]);
                    texto = limpar(&buf);
                    ultimo_dado = Instant::now();
                    recebeu = true;
                    if responder_prompt && !respondeu && pergunta_de_sessao(&texto) {
                        self.enviar("N")?;
                        respondeu = true;
                        // a resposta ao comando vem depois do N: continua lendo
                        ultimo_dado = Instant::now();
                    }
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    if !recebeu {
                        if ini.elapsed() >= espera_primeiro {
                            break;
                        }
                        continue;
                    }
                    if ultimo_dado.elapsed() >= self.quiet {
                        break;
                    }
                }
                Err(e) => return Err(ErroTl1(format!("ler: {e}"))),
            }
        }
        Ok(texto)
    }
}

/// Trecho do texto com a senha trocada — para diagnóstico sem vazar segredo.
fn redigir(texto: &str, senha: &str) -> String {
    let sem = if senha.is_empty() { texto.to_string() } else { texto.replace(senha, "<SENHA>") };
    let limpo: String = sem.chars().filter(|c| !c.is_control() || *c == '\n').collect();
    limpo.chars().rev().take(240).collect::<String>().chars().rev().collect::<String>()
        .replace('\n', " ")
}

impl SessaoTl1 for TelnetTl1 {
    fn executar(&mut self, linha: &str) -> Result<String, ErroTl1> {
        crate::comando::recusar_varredura(linha).map_err(|e| ErroTl1(e.to_string()))?;
        self.enviar(linha)?;
        self.ler(Duration::from_secs(45), true, Duration::from_secs(12))
    }

    fn logar(&mut self, uid: &str, senha: &str) -> Result<(), ErroTl1> {
        let linha = comando::act_user(uid, 1, senha).map_err(|e| ErroTl1(e.to_string()))?;
        self.enviar(&linha)?;
        let texto = self.ler(Duration::from_secs(30), true, Duration::from_secs(12))?;
        // `ACT-USER` entra em sessão: a resposta pode vir como M 1 COMPLD "1 User(s) Logged On".
        // O eco vem **em minúsculas** (`/* act-user */`, medido 22/12) — comparação sem caixa.
        let ms = codec::parse_lote(&texto);
        let resposta = ms.iter().find(|m| {
            m.eco().is_some_and(|e| e.trim().to_ascii_uppercase().starts_with("ACT-USER"))
        });
        match resposta.map(|m| m.status()) {
            Some(Some(Status::Complido)) => Ok(()),
            Some(Some(Status::Negado)) => {
                let m = resposta.expect("resposta encontrada");
                let (codigo, texto_erro) = match &m.corpo {
                    Corpo::Resposta { erro, .. } => erro
                        .as_ref()
                        .map(|e| (e.codigo.clone(), e.texto.clone()))
                        .unwrap_or_default(),
                    _ => Default::default(),
                };
                Err(ErroTl1(if texto_erro.is_empty() {
                    format!("ACT-USER negado pelo NE ({codigo})")
                } else {
                    format!("ACT-USER negado pelo NE ({codigo}: {texto_erro})")
                }))
            }
            _ => Err(ErroTl1(format!(
                "ACT-USER sem resposta reconhecível do NE (sessão TL1 não autenticada) — recebido: {}",
                redigir(&texto, senha)
            ))),
        }
    }
}

/// Sessão em memória para teste: responde por prefixo da linha enviada.
pub struct SessaoTl1Roteirizada {
    pub respostas: Vec<(String, String)>,
    pub pedidos: Vec<String>,
    pub logado: bool,
}

impl SessaoTl1Roteirizada {
    pub fn nova(pares: &[(&str, &str)]) -> Self {
        Self {
            respostas: pares.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            pedidos: Vec::new(),
            logado: false,
        }
    }
}

impl SessaoTl1 for SessaoTl1Roteirizada {
    fn executar(&mut self, linha: &str) -> Result<String, ErroTl1> {
        crate::comando::recusar_varredura(linha).map_err(|e| ErroTl1(e.to_string()))?;
        self.pedidos.push(linha.to_string());
        self.respostas
            .iter()
            .find(|(k, _)| linha.starts_with(k.as_str()))
            .map(|(_, v)| v.clone())
            .ok_or_else(|| ErroTl1(format!("sessão de teste sem resposta para {linha}")))
    }

    fn logar(&mut self, uid: &str, _senha: &str) -> Result<(), ErroTl1> {
        self.pedidos.push(format!("ACT-USER::{uid}"));
        self.logado = true;
        Ok(())
    }
}

/// Mensagem de resposta cujo eco começa com `prefixo` (ex.: `RTRV-ONT`), se houver.
pub fn resposta_para<'a>(ms: &'a [Mensagem], prefixo: &str) -> Option<&'a Mensagem> {
    let p = prefixo.to_ascii_uppercase();
    ms.iter().find(|m| {
        matches!(m.corpo, Corpo::Resposta { .. })
            && m.eco().is_some_and(|e| e.trim().to_ascii_uppercase().starts_with(&p))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limpar_tira_iac_e_cr() {
        let cru = b"\xff\xfd\x18\r\nSID 26-12-22 17:58:12\r\n";
        assert_eq!(limpar(cru), "\nSID 26-12-22 17:58:12\n");
    }

    #[test]
    fn prompt_de_sessao_e_reconhecido() {
        let t = "Would you like a TL1 login(T) or TL1 normal session(N) ? [N]: ";
        assert!(pergunta_de_sessao(t));
        assert!(!pergunta_de_sessao("M  0 COMPLD"));
    }

    #[test]
    fn login_recusado_pelas_palavras_medidas() {
        assert!(login_recusado("Login incorrect"));
        assert!(login_recusado("access denied"));
        assert!(!login_recusado("M  0 COMPLD"));
    }

    #[test]
    fn comando_de_varredura_nao_sai_da_sessao() {
        let mut s = SessaoTl1Roteirizada::nova(&[]);
        assert!(s.executar("RTRV-ONT::ALL::;").is_err());
        assert!(s.executar("RTRV-ONT::ONT-1-1-5-16-*::;").is_err());
        assert!(s.pedidos.is_empty(), "nada foi enviado ao NE");
    }
}
