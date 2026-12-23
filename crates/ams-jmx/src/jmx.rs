//! Mensagens do remoting-jmx, protocolo v2 (`wildfly/remoting-jmx`, tag `3.0.4.Final`).
//! Cada mensagem daqui é uma mensagem de canal do Remoting.

use crate::grafo::{Grafo, Valor};
use crate::river;
use crate::wire::Leitor;
use crate::{protocolo, Resultado};

pub const CANAL: &str = "jmx";

const INVOKE: u8 = 0x0C;
const BEGIN: u8 = 0x71;
const MASCARA_RESPOSTA: u8 = 0x80;
const SUCESSO: u8 = 0x00;
const FALHA: u8 = 0x01;
const TIPO_OBJECT_ARRAY: u8 = 0x05;
const TIPO_OBJECT_NAME: u8 = 0x06;
const TIPO_STRING: u8 = 0x08;
const TIPO_STRING_ARRAY: u8 = 0x09;
const VERSAO_REMOTING_JMX: &str = "3.0.4.Final";

/// Versões anunciadas pelo servidor na saudação do canal.
pub fn ler_saudacao(m: &[u8]) -> Resultado<Vec<u8>> {
    let mut l = Leitor::novo(m);
    if l.bytes(3)? != b"JMX" {
        return Err(protocolo("saudação JMX sem o prefixo \"JMX\""));
    }
    let n = l.u32()? as usize;
    Ok(l.bytes(n)?.to_vec())
}

/// Resposta quando o servidor anuncia a versão 0: manda a nossa versão textual e espera
/// uma segunda saudação.
pub fn resposta_versao_zero() -> Vec<u8> {
    let mut m = b"JMX\x00".to_vec();
    m.extend_from_slice(&(VERSAO_REMOTING_JMX.len() as u32).to_be_bytes());
    m.extend_from_slice(VERSAO_REMOTING_JMX.as_bytes());
    m
}

pub fn escolher_v2() -> Vec<u8> {
    b"JMX\x02".to_vec()
}

pub fn iniciar(correlacao: u32) -> Vec<u8> {
    let mut m = vec![BEGIN];
    m.extend_from_slice(&correlacao.to_be_bytes());
    m
}

/// `invoke(objeto, operacao, new Object[0], new String[0])`.
pub fn invocar_sem_argumentos(
    correlacao: u32,
    objeto: &str,
    operacao: &str,
) -> Resultado<Vec<u8>> {
    invocar_com_argumentos(correlacao, &mut Grafo::default(), objeto, operacao, &[], &[])
}

/// `invoke` com parâmetros que vivem em `grafo`. O `ObjectName` e os parâmetros dividem os
/// caches do mesmo marshaller; cada parâmetro é um `writeObject` sem marcador próprio.
pub fn invocar_com_argumentos(
    correlacao: u32,
    grafo: &mut Grafo,
    objeto: &str,
    operacao: &str,
    parametros: &[Valor],
    assinatura: &[&str],
) -> Resultado<Vec<u8>> {
    let nome = grafo.object_name(objeto);
    let mut c = river::Codificador::default();
    c.saida.push(INVOKE);
    c.saida.extend_from_slice(&correlacao.to_be_bytes());
    c.saida.push(TIPO_OBJECT_NAME);
    // Daqui em diante é o fluxo do marshaller.
    c.saida.push(river::VERSAO);
    c.objeto(grafo, nome)?;
    c.saida.push(TIPO_STRING);
    river::write_utf(&mut c.saida, operacao);
    c.saida.push(TIPO_OBJECT_ARRAY);
    c.saida
        .extend_from_slice(&(parametros.len() as u32).to_be_bytes());
    for &p in parametros {
        c.objeto(grafo, p)?;
    }
    c.saida.push(TIPO_STRING_ARRAY);
    c.saida
        .extend_from_slice(&(assinatura.len() as u32).to_be_bytes());
    for tipo in assinatura {
        river::write_utf(&mut c.saida, tipo);
    }
    Ok(c.saida)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Resposta {
    pub sucesso: bool,
    /// Marcador de tipo (0x04 = objeto, 0x03 = exceção, 0x08 = string).
    pub tipo: u8,
    /// Resto da mensagem, ainda serializado em river.
    pub corpo: Vec<u8>,
}

fn ler_resposta(m: &[u8], pedido: u8, correlacao: u32) -> Resultado<Resposta> {
    let mut l = Leitor::novo(m);
    let id = l.u8()?;
    if id != pedido ^ MASCARA_RESPOSTA {
        return Err(protocolo(format!("resposta JMX inesperada: id 0x{id:02x}")));
    }
    let c = l.u32()?;
    if c != correlacao {
        return Err(protocolo(format!("correlação {c} != {correlacao}")));
    }
    let sucesso = match l.u8()? {
        SUCESSO => true,
        FALHA => false,
        o => return Err(protocolo(format!("desfecho JMX desconhecido: 0x{o:02x}"))),
    };
    let tipo = l.u8()?;
    Ok(Resposta {
        sucesso,
        tipo,
        corpo: l.resto().to_vec(),
    })
}

pub fn ler_inicio(m: &[u8], correlacao: u32) -> Resultado<Resposta> {
    ler_resposta(m, BEGIN, correlacao)
}

pub fn ler_invocacao(m: &[u8], correlacao: u32) -> Resultado<Resposta> {
    ler_resposta(m, INVOKE, correlacao)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn saudacao_com_versoes() {
        let m = b"JMX\x00\x00\x00\x02\x01\x02\x00";
        assert_eq!(ler_saudacao(m).unwrap(), [1, 2]);
        assert!(ler_saudacao(b"XYZ").is_err());
    }

    #[test]
    fn invoke_completo() {
        let m = invocar_sem_argumentos(7, "d:k=v", "op").unwrap();
        assert_eq!(&m[..8], &[0x0C, 0, 0, 0, 7, 0x06, 0x02, 0x04]);
        let fim = [
            0x35, 0x08, 0, 0, 0, 2, b'o', b'p', 0x05, 0, 0, 0, 0, 0x09, 0, 0, 0, 0,
        ];
        assert!(m.ends_with(&fim));
    }

    #[test]
    fn respostas() {
        let r = ler_invocacao(&[0x8C, 0, 0, 0, 7, 0, 4, 0xAA], 7).unwrap();
        assert!(r.sucesso);
        assert_eq!((r.tipo, r.corpo), (4, vec![0xAA]));
        assert!(!ler_invocacao(&[0x8C, 0, 0, 0, 7, 1, 3], 7).unwrap().sucesso);
        assert!(ler_inicio(&[0xF1, 0, 0, 0, 1, 0, 8], 1).unwrap().sucesso);
        assert!(ler_invocacao(&[0x8C, 0, 0, 0, 8, 0, 4], 7).is_err());
    }
}
