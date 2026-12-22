//! Codec TL1 (GR-833) — leitura das respostas, do jeito que a OLT Nokia 7360 as escreve.
//!
//! Formatos **medidos** em 22/12/2026 (transcrições em `suite-gpon-evidence/`):
//!
//! ```text
//!    SID 26-12-22 18:01:26
//! M  0 COMPLD
//!    /* RTRV-ONT::ONT-1-1-5-16-5:: */
//!    "ONT-1-1-5-16-5::BTRYBKUP=NO,...,:IS-NR"
//! ;
//!
//!    SID 26-12-22 18:37:17
//! ** 22298 REPT ALM ONT
//!    "ONT-1-1-2-3-48:MJ,INACT,SA,12-22,18-37-17:\"ONT is inactive\","
//! ;
//!
//! M  0 DENY
//!    /* RTRV-COND-PON::ALL:::NEWONT; */
//!    PLNA
//!    /* Privilege, Login Not Active */
//! ;
//! ```
//!
//! O texto de uma sessão telnet traz **ruído** (`IP 0`, `<`, `Enter Verb …`, o prompt
//! `Would you like a TL1 login(T)…`): `parse_lote` só devolve as mensagens reconhecidas.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cabecalho {
    pub sid: String,
    pub data: String,
    pub hora: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Complido,
    Negado,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroTl1 {
    pub codigo: String,
    pub texto: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Corpo {
    Resposta {
        ctag: String,
        status: Status,
        eco: Option<String>,
        erro: Option<ErroTl1>,
        registros: Vec<String>,
    },
    Autonoma {
        nivel: char,
        seq: u32,
        tipo: String,
        registros: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mensagem {
    pub cabecalho: Cabecalho,
    pub corpo: Corpo,
}

impl Mensagem {
    pub fn eco(&self) -> Option<&str> {
        match &self.corpo {
            Corpo::Resposta { eco, .. } => eco.as_deref(),
            Corpo::Autonoma { .. } => None,
        }
    }

    pub fn registros(&self) -> &[String] {
        match &self.corpo {
            Corpo::Resposta { registros, .. } | Corpo::Autonoma { registros, .. } => registros,
        }
    }

    pub fn status(&self) -> Option<Status> {
        match &self.corpo {
            Corpo::Resposta { status, .. } => Some(*status),
            Corpo::Autonoma { .. } => None,
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Complido => write!(f, "COMPLD"),
            Self::Negado => write!(f, "DENY"),
        }
    }
}

/// Corta o texto em segmentos terminados por `;`, ignorando `;` dentro de `/* … */` e de `"…"`.
fn segmentos(texto: &str) -> Vec<String> {
    let bytes = texto.as_bytes();
    let mut out = Vec::new();
    let mut ini = 0usize;
    let mut i = 0usize;
    let (mut comentario, mut aspas) = (false, false);
    while i < bytes.len() {
        let c = bytes[i];
        if comentario {
            if c == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                comentario = false;
                i += 2;
                continue;
            }
        } else if aspas {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == b'"' {
                aspas = false;
            }
        } else {
            if c == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                comentario = true;
                i += 2;
                continue;
            }
            if c == b'"' {
                aspas = true;
            } else if c == b';' {
                if let Ok(s) = std::str::from_utf8(&bytes[ini..i]) {
                    out.push(s.to_string());
                }
                ini = i + 1;
            }
        }
        i += 1;
    }
    out
}

/// Tira `/* … */` do bloco (o eco e o texto de erro já foram lidos à parte).
fn sem_comentarios(bloco: &str) -> String {
    let mut out = String::with_capacity(bloco.len());
    let mut chars = bloco.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            while let Some(x) = chars.next() {
                if x == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    break;
                }
            }
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

fn comentarios(bloco: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut resto = bloco;
    while let Some(p) = resto.find("/*") {
        let depois = &resto[p + 2..];
        match depois.find("*/") {
            Some(f) => {
                out.push(depois[..f].trim().to_string());
                resto = &depois[f + 2..];
            }
            None => break,
        }
    }
    out
}

/// Extrai os registros entre aspas, colando as quebras de linha do NE (a indentação de
/// continuação é descartada) e resolvendo `\"` → `"`.
fn registros_de(bloco: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = bloco.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        let mut escapou = false;
        while let Some(&n) = chars.peek() {
            chars.next();
            if escapou {
                s.push(n);
                escapou = false;
                continue;
            }
            match n {
                '\\' => escapou = true,
                '"' => break,
                '\n' => {
                    while let Some(&sp) = chars.peek() {
                        if sp == ' ' || sp == '\t' || sp == '\r' {
                            chars.next();
                        } else {
                            break;
                        }
                    }
                }
                '\r' => {}
                outro => s.push(outro),
            }
        }
        out.push(s);
    }
    out
}

fn cabecalho_antes(linhas: &[String], ate: usize) -> Cabecalho {
    for i in (0..ate).rev() {
        let toks: Vec<&str> = linhas[i].split_whitespace().collect();
        if toks.len() == 3
            && toks[1].matches('-').count() == 2
            && toks[2].contains(':')
            && !toks[1].is_empty()
        {
            return Cabecalho {
                sid: toks[0].to_string(),
                data: toks[1].to_string(),
                hora: toks[2].to_string(),
            };
        }
    }
    Cabecalho::default()
}

fn parse_segmento(seg: &str) -> Option<Mensagem> {
    let linhas: Vec<String> =
        seg.lines().map(|l| l.trim_end_matches('\r').to_string()).collect();

    let mut idx = None;
    for (i, l) in linhas.iter().enumerate() {
        let t = l.trim();
        if t.is_empty() {
            continue;
        }
        let toks: Vec<&str> = t.split_whitespace().collect();
        let eh_resposta = toks.len() == 3
            && (toks[0] == "M" || toks[0] == "m")
            && (toks[2] == "COMPLD" || toks[2] == "DENY");
        let eh_autonoma =
            toks.len() >= 4 && (toks[0] == "**" || toks[0] == "A") && toks[2] == "REPT";
        if eh_resposta || eh_autonoma {
            idx = Some((i, toks.iter().map(|s| s.to_string()).collect::<Vec<_>>()));
            break;
        }
    }

    let (i, toks) = idx?;
    let cabecalho = cabecalho_antes(&linhas, i);
    let bloco = linhas[i + 1..].join("\n");
    let registros = registros_de(&sem_comentarios(&bloco));
    let coms = comentarios(&bloco);

    if toks[0] == "**" || toks[0] == "A" {
        let nivel = if toks[0] == "**" { '*' } else { 'A' };
        let seq = toks[1].parse::<u32>().unwrap_or(0);
        let tipo = toks[3..].join(" ");
        return Some(Mensagem {
            cabecalho,
            corpo: Corpo::Autonoma { nivel, seq, tipo, registros },
        });
    }

    let status = if toks[2] == "COMPLD" { Status::Complido } else { Status::Negado };
    let ctag = toks[1].clone();

    let erro = if status == Status::Negado {
        let codigo = bloco
            .lines()
            .map(|l| l.trim())
            .find(|l| {
                !l.is_empty()
                    && !l.starts_with("/*")
                    && !l.starts_with('"')
                    && l.len() <= 12
                    && l.chars().all(|c| c.is_ascii_uppercase() || c == '-')
            })
            .map(|s| s.to_string());
        codigo.map(|codigo| {
            let texto = coms
                .iter()
                .position(|c| c.eq_ignore_ascii_case(&codigo))
                .and_then(|i| coms.get(i + 1).cloned())
                .or_else(|| coms.last().cloned())
                .unwrap_or_default();
            ErroTl1 { codigo, texto }
        })
    } else {
        None
    };

    Some(Mensagem {
        cabecalho,
        corpo: Corpo::Resposta {
            ctag,
            status,
            eco: coms.first().cloned(),
            erro,
            registros,
        },
    })
}

/// Todas as mensagens reconhecíveis do texto, na ordem em que aparecem.
pub fn parse_lote(texto: &str) -> Vec<Mensagem> {
    segmentos(texto).iter().filter_map(|s| parse_segmento(s)).collect()
}

/// Primeira mensagem reconhecível (ou `None` se o texto não tem TL1).
pub fn parse(texto: &str) -> Option<Mensagem> {
    parse_lote(texto).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compld_com_registro_multilinha() {
        let t = "\n   OLT-EXEMPLO 26-12-22 18:01:26\nM  0 COMPLD\n   /* RTRV-ONT::ONT-1-1-5-16-5:: */\n   \"ONT-1-1-5-16-5::DESC1=\\\"CLIENTE\\\",\n   SERNUM=ALCL00000000:IS-NR\"\n;\n";
        let m = parse(t).unwrap();
        assert_eq!(m.cabecalho.sid, "OLT-EXEMPLO");
        assert_eq!(m.cabecalho.data, "26-12-22");
        assert_eq!(m.status(), Some(Status::Complido));
        assert_eq!(m.eco(), Some("RTRV-ONT::ONT-1-1-5-16-5::"));
        assert_eq!(m.registros().len(), 1);
        assert_eq!(
            m.registros()[0],
            "ONT-1-1-5-16-5::DESC1=\"CLIENTE\",SERNUM=ALCL00000000:IS-NR"
        );
    }

    #[test]
    fn deny_traz_codigo_e_texto() {
        let t = "M  0 DENY\n   /* RTRV-COND-PON::ALL:::NEWONT; */\n   PLNA\n   /* Privilege, Login Not Active */\n;\n";
        let m = parse(t).unwrap();
        match &m.corpo {
            Corpo::Resposta { status, erro, registros, .. } => {
                assert_eq!(*status, Status::Negado);
                assert!(registros.is_empty());
                let e = erro.as_ref().expect("erro");
                assert_eq!(e.codigo, "PLNA");
                assert_eq!(e.texto, "Privilege, Login Not Active");
            }
            _ => panic!("esperava resposta"),
        }
    }

    #[test]
    fn autonoma_nao_vira_resposta() {
        let t = "\n   OLT-EXEMPLO 26-12-22 18:37:17\n** 22298 REPT ALM ONT\n   \"ONT-1-1-2-3-48:MJ,INACT,SA,12-22,18-37-17:\\\"ONT is inactive\\\",\"\n;\n";
        let m = parse(t).unwrap();
        match &m.corpo {
            Corpo::Autonoma { nivel, seq, tipo, registros } => {
                assert_eq!(*nivel, '*');
                assert_eq!(*seq, 22298);
                assert_eq!(tipo, "ALM ONT");
                assert_eq!(registros.len(), 1);
                assert!(registros[0].starts_with("ONT-1-1-2-3-48:MJ,INACT,SA"));
            }
            _ => panic!("esperava autônoma"),
        }
    }

    #[test]
    fn ruido_de_telnet_e_ignorado() {
        let t = "IP 0\n\n< \n\nWould you like a TL1 login(T) or TL1 normal session(N) ? [N]: N\n\n/* No command code entered. */\nEnter Verb\n  (ACT, ALW, CANC, CHG,\n   RTRV, SET, STA, STP, SW, TST, UL) : \n";
        assert!(parse_lote(t).is_empty());
    }

    #[test]
    fn lote_preserva_ordem_entre_resposta_e_autonomas() {
        let t = "M  0 COMPLD\n   /* RTRV-HDR */\n;\n   OLT-EXEMPLO 26-12-22 18:37:17\n** 1 REPT ALM ONT\n   \"ONT-1-1-2-3-48:MJ,INACT,SA,12-22,18-37-17:\\\"x\\\",\"\n;\nM  0 COMPLD\n   /* RTRV-HDR */\n;\n";
        let ms = parse_lote(t);
        assert_eq!(ms.len(), 3);
        assert_eq!(ms[0].status(), Some(Status::Complido));
        assert!(matches!(ms[1].corpo, Corpo::Autonoma { .. }));
        assert_eq!(ms[2].status(), Some(Status::Complido));
    }

    #[test]
    fn compld_sem_registros() {
        let t = "   OLT-EXEMPLO 26-12-22 17:58:12\nM  0 COMPLD\n   /* RTRV-HDR */\n;\n";
        let m = parse(t).unwrap();
        assert!(m.registros().is_empty());
        assert_eq!(m.eco(), Some("RTRV-HDR"));
    }

    #[test]
    fn ponto_e_virgula_dentro_de_comentario_nao_quebra_a_mensagem() {
        let t = "M  0 DENY\n   /* RTRV-COND-PON::ALL:::NEWONT; */\n   SARB\n   /* Status, All Resources Busy */\n;\nM  0 DENY\n   /* LOGOFF; */\n   SROF\n   /* Status, Requested Operation Failed */\n;\n";
        let ms = parse_lote(t);
        assert_eq!(ms.len(), 2);
        assert_eq!(ms[1].eco(), Some("LOGOFF;"));
    }
}
