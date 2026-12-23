//! O pouco de jboss-marshalling "river" (versão 2) que um `invoke` sem argumentos precisa:
//! o byte de versão, um `javax.management.ObjectName` e `writeUTF`.
//! Fonte: `RiverMarshaller` / `Protocol`, tag `2.0.11.Final`.

const ID_NEW_OBJECT: u8 = 0x04;
const ID_OBJECT_CLASS: u8 = 0x16;
const ID_END_BLOCK_DATA: u8 = 0x35;
const ID_WRITE_OBJECT_CLASS: u8 = 0x38;
const ID_STRING_EMPTY: u8 = 0x3D;
const ID_STRING_SMALL: u8 = 0x3E;
const ID_STRING_MEDIUM: u8 = 0x3F;

pub const VERSAO: u8 = 2;

const CLASSE_OBJECT_NAME: &str = "javax.management.ObjectName";
const UID_OBJECT_NAME: i64 = 1_081_892_073_854_801_359;

/// UTF-8 "modificado" do Java: cada unidade UTF-16 separada, NUL em dois bytes.
pub fn utf_modificado(saida: &mut Vec<u8>, texto: &str) {
    for c in texto.encode_utf16() {
        if (1..=0x7F).contains(&c) {
            saida.push(c as u8);
        } else if c <= 0x7FF {
            saida.push(0xC0 | (c >> 6) as u8);
            saida.push(0x80 | (c & 0x3F) as u8);
        } else {
            saida.push(0xE0 | (c >> 12) as u8);
            saida.push(0x80 | ((c >> 6) & 0x3F) as u8);
            saida.push(0x80 | (c & 0x3F) as u8);
        }
    }
}

/// `Marshaller.writeUTF`: contagem de caracteres em `int` (não em `u16`) + UTF modificado.
pub fn write_utf(saida: &mut Vec<u8>, texto: &str) {
    saida.extend_from_slice(&(texto.encode_utf16().count() as u32).to_be_bytes());
    utf_modificado(saida, texto);
}

/// `writeObject(String)`. Nomes aqui têm bem menos de 64 Ki caracteres.
fn objeto_string(saida: &mut Vec<u8>, texto: &str) {
    let n = texto.encode_utf16().count();
    match n {
        0 => saida.push(ID_STRING_EMPTY),
        1..=255 => {
            saida.push(ID_STRING_SMALL);
            saida.push(n as u8);
        }
        _ => {
            saida.push(ID_STRING_MEDIUM);
            saida.extend_from_slice(&(n as u16).to_be_bytes());
        }
    }
    utf_modificado(saida, texto);
}

/// `writeObject(new ObjectName(nome))`, primeira ocorrência da classe no fluxo.
///
/// `nome` é enviado como está: é o "serialized name string", que preserva a ordem das chaves.
pub fn object_name(saida: &mut Vec<u8>, nome: &str) {
    saida.push(ID_NEW_OBJECT);
    saida.push(ID_WRITE_OBJECT_CLASS);
    write_utf(saida, CLASSE_OBJECT_NAME);
    saida.extend_from_slice(&UID_OBJECT_NAME.to_be_bytes());
    saida.extend_from_slice(&0u32.to_be_bytes()); // nenhum campo serializado
    saida.push(ID_OBJECT_CLASS); // superclasse: java.lang.Object
    objeto_string(saida, nome);
    saida.push(ID_END_BLOCK_DATA);
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn utf_modificado_do_java() {
        let mut s = Vec::new();
        utf_modificado(&mut s, "a\0é€");
        assert_eq!(s, [0x61, 0xC0, 0x80, 0xC3, 0xA9, 0xE2, 0x82, 0xAC]);
    }

    #[test]
    fn object_name_byte_a_byte() {
        let mut s = Vec::new();
        object_name(&mut s, "d:k=v");
        let mut esperado = vec![0x04, 0x38, 0, 0, 0, 27];
        esperado.extend_from_slice(b"javax.management.ObjectName");
        esperado.extend_from_slice(&[0x0F, 0x03, 0xA7, 0x1B, 0xEB, 0x6D, 0x15, 0xCF]);
        esperado.extend_from_slice(&[0, 0, 0, 0, 0x16, 0x3E, 5]);
        esperado.extend_from_slice(b"d:k=v");
        esperado.push(0x35);
        assert_eq!(s, esperado);
    }
}
