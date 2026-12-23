//! Quadros `u32 BE + corpo`, registros `tipo|tam|valor` e leitor de inteiros big-endian.

use std::io::{Read, Write};

use crate::{protocolo, Resultado};

/// Teto de um quadro recebido (o servidor usa buffers de poucos KiB).
pub const MAX_QUADRO: usize = 1 << 20;

pub fn escrever_quadro<W: Write>(w: &mut W, corpo: &[u8]) -> Resultado<()> {
    let mut quadro = Vec::with_capacity(4 + corpo.len());
    quadro.extend_from_slice(&(corpo.len() as u32).to_be_bytes());
    quadro.extend_from_slice(corpo);
    w.write_all(&quadro)?;
    w.flush()?;
    Ok(())
}

/// Lê exatamente um quadro, sem bufferizar além dele (o TLS começa no byte seguinte).
pub fn ler_quadro<R: Read>(r: &mut R) -> Resultado<Vec<u8>> {
    let mut cab = [0u8; 4];
    r.read_exact(&mut cab)?;
    let tam = u32::from_be_bytes(cab) as usize;
    if tam == 0 || tam > MAX_QUADRO {
        return Err(protocolo(format!(
            "tamanho de quadro inválido: {tam} (cabeçalho {cab:02x?})"
        )));
    }
    let mut corpo = vec![0u8; tam];
    r.read_exact(&mut corpo)?;
    Ok(corpo)
}

/// Registro `tipo | tam (1 byte) | valor`. Todos os valores que enviamos cabem em 255 bytes.
pub fn registro(saida: &mut Vec<u8>, tipo: u8, valor: &[u8]) {
    let tam = valor.len().min(255);
    saida.push(tipo);
    saida.push(tam as u8);
    saida.extend_from_slice(&valor[..tam]);
}

/// Cursor de leitura que devolve erro (em vez de pânico) quando o quadro acaba antes.
pub struct Leitor<'a> {
    resto: &'a [u8],
}

impl<'a> Leitor<'a> {
    pub fn novo(dados: &'a [u8]) -> Self {
        Leitor { resto: dados }
    }

    pub fn acabou(&self) -> bool {
        self.resto.is_empty()
    }

    pub fn resto(&self) -> &'a [u8] {
        self.resto
    }

    pub fn bytes(&mut self, n: usize) -> Resultado<&'a [u8]> {
        if n > self.resto.len() {
            return Err(protocolo(format!(
                "quadro truncado: faltam {} bytes",
                n - self.resto.len()
            )));
        }
        let (a, b) = self.resto.split_at(n);
        self.resto = b;
        Ok(a)
    }

    pub fn u8(&mut self) -> Resultado<u8> {
        Ok(self.bytes(1)?[0])
    }

    pub fn u16(&mut self) -> Resultado<u16> {
        let b = self.bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    pub fn u32(&mut self) -> Resultado<u32> {
        let b = self.bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn registro(&mut self) -> Resultado<(u8, &'a [u8])> {
        let tipo = self.u8()?;
        let tam = self.u8()? as usize;
        Ok((tipo, self.bytes(tam)?))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn quadro_vai_e_volta() {
        let mut fio = Vec::new();
        escrever_quadro(&mut fio, &[7]).unwrap();
        assert_eq!(fio, [0, 0, 0, 1, 7]);
        assert_eq!(ler_quadro(&mut fio.as_slice()).unwrap(), [7]);
    }

    #[test]
    fn quadro_absurdo_e_recusado() {
        // Início de um registro TLS lido como se fosse tamanho.
        let fio = [0x16u8, 0x03, 0x03, 0x00];
        assert!(ler_quadro(&mut fio.as_slice()).is_err());
    }

    #[test]
    fn leitor_nao_entra_em_panico() {
        let mut l = Leitor::novo(&[1, 9, 0]);
        assert!(l.registro().is_err());
    }
}
