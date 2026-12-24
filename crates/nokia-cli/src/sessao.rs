//! Sessão de CLI no NE Nokia (telnet 23): login, prompt, paging e a regra R1 em código.
//!
//! Medido em 23/12/2026 (`suite-gpon-evidence/ams-<cliente>-20261223/`):
//! - login dirigido por prompt: `login:` → usuário, `password:` → senha, depois prompt `OLT-…>#`;
//! - **cada login gera alarme major no AMS** (`Successful Management login … Type: CLI`) → o
//!   chamador deve reusar a sessão, não abrir uma por comando;
//! - login errado impõe cool-down de ~4 min (a OLT reseta a conexão ao receber o usuário).

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroCli(pub String);

impl std::fmt::Display for ErroCli {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for ErroCli {}

/// O que o adaptador precisa de uma sessão de CLI: mandar **um** comando e receber o texto.
pub trait SessaoCli: Send {
    fn executar(&mut self, comando: &str) -> Result<String, ErroCli>;
}

/// R1 em código: o que varre o NE não passa. `::ALL::`, `*`, e a CLI sem índice.
pub fn comando_permitido(comando: &str) -> Result<(), ErroCli> {
    let c = comando.to_ascii_lowercase();
    if c.contains("::all") || c.contains('*') {
        return Err(ErroCli(format!("comando recusado (R1: varredura/ALL/wildcard): {comando}")));
    }
    if c.contains("show pon unprovision-onu") {
        return Err(ErroCli(format!("comando recusado (R1: CLI sem índice varre a OLT): {comando}")));
    }
    // contadores TC só com o AID completo (rack/shelf/slot/pon/ont) no fim
    let aid_completo = |a: &str| {
        a.split('/').count() == 5
            && a.split('/').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    if c.contains("ont tc-layer") && !c.split_whitespace().last().is_some_and(aid_completo) {
        return Err(ErroCli(format!("comando recusado (R1: tc-layer sem AID completo): {comando}")));
    }
    Ok(())
}

/// Tira a negociação telnet (IAC) e o `\r` do texto que veio do socket.
pub fn limpar(bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == 255 && i + 1 < bytes.len() {
            match bytes[i + 1] {
                251..=254 => i += 3,
                250 => {
                    // SB ... SE
                    let mut j = i + 2;
                    while j + 1 < bytes.len() && !(bytes[j] == 255 && bytes[j + 1] == 240) {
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

pub struct TelnetCli {
    stream: TcpStream,
    prompt: String,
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

impl TelnetCli {
    pub fn conectar(
        host: &str,
        porta: u16,
        usuario: &str,
        senha: &str,
        timeout: Duration,
    ) -> Result<Self, ErroCli> {
        let end = format!("{host}:{porta}");
        // `connect_timeout`: host fora do ar não pode deixar a janela do app parada no start.
        let stream = conectar_tcp(host, porta, timeout.min(Duration::from_secs(8)))
            .map_err(|e| ErroCli(format!("conectar {end}: {e}")))?;
        stream.set_read_timeout(Some(Duration::from_millis(400))).ok();
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .map_err(|e| ErroCli(format!("set_write_timeout: {e}")))?;
        let mut s = Self { stream, prompt: ">#".to_string() };

        s.ler_ate("login:", timeout)?;
        s.enviar(usuario)?;
        s.ler_ate("password:", timeout)?;
        s.enviar(senha)?;
        let t = s.ler_ate(">#", timeout)?;
        if t.to_ascii_lowercase().contains("incorrect") || t.to_ascii_lowercase().contains("denied") {
            return Err(ErroCli("login recusado pelo NE".into()));
        }
        // prompt real: a última linha terminada em `>#`
        if let Some(p) = t.lines().rev().find(|l| l.trim_end().ends_with(">#")) {
            s.prompt = p.trim_end().trim_end_matches(">#").to_string() + ">#";
        }
        Ok(s)
    }

    fn enviar(&mut self, texto: &str) -> Result<(), ErroCli> {
        self.stream
            .write_all(format!("{texto}\r\n").as_bytes())
            .map_err(|e| ErroCli(format!("enviar: {e}")))?;
        self.stream.flush().ok();
        Ok(())
    }

    fn ler_ate(&mut self, padrao: &str, limite: Duration) -> Result<String, ErroCli> {
        let ini = Instant::now();
        let mut buf = Vec::new();
        let mut texto = String::new();
        let mut chunk = [0u8; 4096];
        while ini.elapsed() < limite {
            match self.stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    texto = limpar(&buf);
                    if texto.contains(padrao) {
                        return Ok(texto);
                    }
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    texto = limpar(&buf);
                    if texto.contains(padrao) {
                        return Ok(texto);
                    }
                }
                Err(e) => return Err(ErroCli(format!("ler: {e}"))),
            }
        }
        Err(ErroCli(format!(
            "timeout esperando {padrao:?} (recebido: {:?})",
            texto.chars().rev().take(120).collect::<String>()
        )))
    }
}

impl SessaoCli for TelnetCli {
    fn executar(&mut self, comando: &str) -> Result<String, ErroCli> {
        comando_permitido(comando)?;
        self.enviar(comando)?;
        let ini = Instant::now();
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let mut saida = String::new();
        let mut ultimo_dado = Instant::now();
        loop {
            if ini.elapsed() > Duration::from_secs(30) {
                break;
            }
            match self.stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    saida = limpar(&buf);
                    ultimo_dado = Instant::now();
                    // paging do CLI Nokia: só quando aparece o indicador de "More"
                    let cauda: String = saida.chars().rev().take(60).collect::<String>().chars().rev().collect();
                    if cauda.to_ascii_lowercase().contains("more") {
                        self.stream.write_all(b" ").ok();
                        ultimo_dado = Instant::now();
                    }
                    if saida.trim_end().ends_with(&self.prompt) && saida.lines().count() > 1 {
                        break;
                    }
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    if ultimo_dado.elapsed() > Duration::from_millis(2500) {
                        saida = limpar(&buf);
                        break;
                    }
                }
                Err(e) => return Err(ErroCli(format!("ler: {e}"))),
            }
        }
        Ok(saida)
    }
}

/// Sessão em memória para teste: responde por prefixo de comando.
pub struct SessaoRoteirizada {
    pub respostas: Vec<(String, String)>,
    pub pedidos: Vec<String>,
}

impl SessaoRoteirizada {
    pub fn nova(pares: &[(&str, &str)]) -> Self {
        Self {
            respostas: pares.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            pedidos: Vec::new(),
        }
    }
}

impl SessaoCli for SessaoRoteirizada {
    fn executar(&mut self, comando: &str) -> Result<String, ErroCli> {
        comando_permitido(comando)?;
        self.pedidos.push(comando.to_string());
        self.respostas
            .iter()
            .find(|(k, _)| comando.starts_with(k.as_str()))
            .map(|(_, v)| v.clone())
            .ok_or_else(|| ErroCli(format!("sessão de teste sem resposta para {comando}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r1_recusa_varredura_e_aceita_alvo_unico() {
        assert!(comando_permitido("RTRV-ONT::ALL::;").is_err());
        assert!(comando_permitido("RTRV-COND-PON::ALL:::NEWONT;").is_err());
        assert!(comando_permitido("show equipment ont status pon 1/1/1/*").is_err());
        assert!(comando_permitido("show pon unprovision-onu xml").is_err());
        assert!(comando_permitido("show equipment ont status pon 1/1/1/1 xml").is_ok());
        let tc = "show equipment ont tc-layer ont-side current-interval";
        assert!(comando_permitido(&format!("{tc} 1/1/1/1/9")).is_ok());
        for aid in ["", " 1/1/1/1", " 1/1/1/1/", " 1/1/1/1/9 xml"] {
            assert!(comando_permitido(&format!("{tc}{aid}")).is_err(), "{aid:?}");
        }
    }

    #[test]
    fn limpar_tira_iac_e_cr() {
        let cru = b"\xff\xfd\x18\r\nOi\r\n\xff\xfb\x01";
        assert_eq!(limpar(cru), "\nOi\n");
    }
}
