//! Codificação e decodificação das mensagens do JBoss Remoting (tag `5.0.20.Final`, `remote/`).
//! Só bytes: nada aqui abre socket.

use crate::wire::{registro, Leitor};
use crate::{protocolo, Resultado};

// org.jboss.remoting3.remote.Protocol
pub const GREETING: u8 = 0;
pub const CAPABILITIES: u8 = 1;
pub const AUTH_REQUEST: u8 = 2;
pub const AUTH_CHALLENGE: u8 = 3;
pub const AUTH_COMPLETE: u8 = 5;
pub const AUTH_REJECTED: u8 = 6;
pub const STARTTLS: u8 = 7;
pub const CHANNEL_OPEN_REQUEST: u8 = 0x10;
pub const CHANNEL_OPEN_ACK: u8 = 0x11;
pub const SERVICE_ERROR: u8 = 0x13;
pub const CHANNEL_SHUTDOWN_WRITE: u8 = 0x20;
pub const CHANNEL_CLOSED: u8 = 0x21;
pub const MESSAGE_DATA: u8 = 0x30;
pub const MESSAGE_WINDOW_OPEN: u8 = 0x31;
pub const MESSAGE_CLOSE: u8 = 0x32;
pub const CONNECTION_ALIVE: u8 = 0xF0;
pub const CONNECTION_ALIVE_ACK: u8 = 0xF1;
pub const CONNECTION_CLOSE: u8 = 0xFF;

pub const FLAG_EOF: u8 = 0x01;
pub const FLAG_NOVA: u8 = 0x02;
pub const FLAG_CANCELADA: u8 = 0x04;

const CAP_VERSION: u8 = 0;
const CAP_SASL_MECH: u8 = 1;
const CAP_STARTTLS: u8 = 2;
const CAP_ENDPOINT_NAME: u8 = 3;
const CAP_MESSAGE_CLOSE: u8 = 4;
const CAP_VERSION_STRING: u8 = 5;
const CAP_CHANNELS_IN: u8 = 6;
const CAP_CHANNELS_OUT: u8 = 7;
const CAP_AUTHENTICATION: u8 = 8;

/// Nome de 8 letras: com ele a mensagem tem os 44 bytes medidos no cliente Java.
const NOME_ENDPOINT: &str = "endpoint";
const VERSAO_REMOTING: &str = "5.0.20.Final";
const MAX_CANAIS: u32 = 40;
const JANELA: u32 = 0x2_0000;
const MENSAGENS: u16 = 80;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct CapsServidor {
    pub versao: u8,
    pub starttls: bool,
    pub mecanismos: Vec<String>,
}

/// `ClientConnectionOpenListener.sendCapRequest`, na mesma ordem.
pub fn capacidades_cliente() -> Vec<u8> {
    let mut m = vec![CAPABILITIES];
    registro(&mut m, CAP_VERSION, &[1]);
    registro(&mut m, CAP_ENDPOINT_NAME, NOME_ENDPOINT.as_bytes());
    registro(&mut m, CAP_MESSAGE_CLOSE, &[]);
    registro(&mut m, CAP_VERSION_STRING, VERSAO_REMOTING.as_bytes());
    registro(&mut m, CAP_CHANNELS_IN, &MAX_CANAIS.to_be_bytes());
    registro(&mut m, CAP_CHANNELS_OUT, &MAX_CANAIS.to_be_bytes());
    registro(&mut m, CAP_AUTHENTICATION, &[]);
    m
}

/// Devolve o nome anunciado pelo servidor (registro 0), se houver.
pub fn ler_saudacao(quadro: &[u8]) -> Resultado<Option<String>> {
    let mut l = Leitor::novo(quadro);
    if l.u8()? != GREETING {
        return Err(protocolo("esperava GREETING"));
    }
    let mut nome = None;
    while !l.acabou() {
        let (tipo, valor) = l.registro()?;
        if tipo == 0 {
            nome = Some(String::from_utf8_lossy(valor).into_owned());
        }
    }
    Ok(nome)
}

pub fn ler_capacidades(quadro: &[u8]) -> Resultado<CapsServidor> {
    let mut l = Leitor::novo(quadro);
    if l.u8()? != CAPABILITIES {
        return Err(protocolo("esperava CAPABILITIES"));
    }
    let mut caps = CapsServidor::default();
    while !l.acabou() {
        let (tipo, valor) = l.registro()?;
        match tipo {
            CAP_VERSION => caps.versao = valor.first().copied().unwrap_or(0),
            CAP_SASL_MECH => caps
                .mecanismos
                .push(String::from_utf8_lossy(valor).into_owned()),
            CAP_STARTTLS => caps.starttls = true,
            _ => {}
        }
    }
    Ok(caps)
}

/// `AUTH_REQUEST` com SASL PLAIN (RFC 4616) como resposta inicial: `\0 usuário \0 senha`, cru.
pub fn pedido_plain(usuario: &str, senha: &str) -> Vec<u8> {
    let mut m = vec![AUTH_REQUEST, 5];
    m.extend_from_slice(b"PLAIN");
    m.push(0);
    m.extend_from_slice(usuario.as_bytes());
    m.push(0);
    m.extend_from_slice(senha.as_bytes());
    m
}

/// `RemoteConnectionHandler.open`. O id vai com o bit alto ligado.
pub fn abrir_canal(id: u32, servico: &str) -> Vec<u8> {
    let mut m = vec![CHANNEL_OPEN_REQUEST];
    m.extend_from_slice(&id.to_be_bytes());
    registro(&mut m, 0x01, servico.as_bytes());
    registro(&mut m, 0x80, &JANELA.to_be_bytes());
    registro(&mut m, 0x81, &MENSAGENS.to_be_bytes());
    registro(&mut m, 0x82, &JANELA.to_be_bytes());
    registro(&mut m, 0x83, &MENSAGENS.to_be_bytes());
    m.push(0);
    m
}

fn cabecalho_mensagem(opcode: u8, canal: u32, mensagem: u16) -> Vec<u8> {
    let mut m = vec![opcode];
    m.extend_from_slice(&canal.to_be_bytes());
    m.extend_from_slice(&mensagem.to_be_bytes());
    m
}

pub fn dados(canal: u32, mensagem: u16, flags: u8, conteudo: &[u8]) -> Vec<u8> {
    let mut m = cabecalho_mensagem(MESSAGE_DATA, canal, mensagem);
    m.push(flags);
    m.extend_from_slice(conteudo);
    m
}

pub fn abrir_janela(canal: u32, mensagem: u16, consumidos: u32) -> Vec<u8> {
    let mut m = cabecalho_mensagem(MESSAGE_WINDOW_OPEN, canal, mensagem);
    m.extend_from_slice(&consumidos.to_be_bytes());
    m
}

pub fn fechar_mensagem(canal: u32, mensagem: u16) -> Vec<u8> {
    cabecalho_mensagem(MESSAGE_CLOSE, canal, mensagem)
}

/// Id de canal como ele vale do nosso lado: quem recebe inverte o bit alto.
pub fn canal_recebido(l: &mut Leitor<'_>) -> Resultado<u32> {
    Ok(l.u32()? ^ 0x8000_0000)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn capacidades_do_cliente_tem_o_tamanho_medido() {
        let m = capacidades_cliente();
        assert_eq!(m.len(), 44);
        assert_eq!(&m[..4], &[1, 0, 1, 1]);
        assert_eq!(&m[m.len() - 2..], &[8, 0]);
    }

    #[test]
    fn saudacao_de_19_bytes() {
        let mut q = vec![0, 0, 16];
        q.extend_from_slice(b"5520AMS-ficticio");
        assert_eq!(q.len(), 19);
        assert_eq!(
            ler_saudacao(&q).unwrap().as_deref(),
            Some("5520AMS-ficticio")
        );
    }

    #[test]
    fn capacidades_do_servidor() {
        let mut q = vec![1, 0, 1, 1, 2, 0, 1, 5];
        q.extend_from_slice(b"PLAIN");
        q.extend_from_slice(&[99, 2, 0, 0]); // desconhecida: ignorada
        let c = ler_capacidades(&q).unwrap();
        assert_eq!(c.versao, 1);
        assert!(c.starttls);
        assert_eq!(c.mecanismos, ["PLAIN"]);
    }

    #[test]
    fn plain_leva_bytes_crus() {
        assert_eq!(pedido_plain("u", "s"), b"\x02\x05PLAIN\x00u\x00s");
    }

    #[test]
    fn pedido_de_canal() {
        let m = abrir_canal(0x8000_0001, "jmx");
        assert_eq!(&m[..10], &[0x10, 0x80, 0, 0, 1, 1, 3, b'j', b'm', b'x']);
        assert_eq!(&m[10..16], &[0x80, 4, 0, 2, 0, 0]);
        assert_eq!(m.last(), Some(&0));
    }

    #[test]
    fn quadros_de_mensagem() {
        assert_eq!(
            dados(0x8000_0001, 2, FLAG_NOVA | FLAG_EOF, b"a"),
            [0x30, 0x80, 0, 0, 1, 0, 2, 3, b'a']
        );
        assert_eq!(
            abrir_janela(1, 2, 3),
            [0x31, 0, 0, 0, 1, 0, 2, 0, 0, 0, 3]
        );
        assert_eq!(fechar_mensagem(1, 2), [0x32, 0, 0, 0, 1, 0, 2]);
    }

    #[test]
    fn bit_alto_do_canal_e_invertido_na_leitura() {
        let fio = [0, 0, 0, 1];
        assert_eq!(
            canal_recebido(&mut Leitor::novo(&fio)).unwrap(),
            0x8000_0001
        );
    }
}
