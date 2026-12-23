//! jboss-marshalling "river", versão de protocolo 2: constantes e escrita.
//! Fonte: `Protocol`, `RiverMarshaller`, `BlockMarshaller`, tag `2.0.11.Final`.
//! A leitura está em [`crate::decodificar`].
//!
//! Regras de cache (as duas pontas precisam concordar, senão as referências apontam errado):
//! texto não vazio, coleção (mesmo vazia), matriz, instância e enum entram no cache de
//! instâncias; `Long` e afins, texto vazio e coleções `Collections.empty*` não entram.

use std::collections::HashMap;
use std::rc::Rc;

use crate::grafo::{
    hierarquia, Classe, DescritorClasse, Grafo, Item, Objeto, Parte, Primitivo, Valor,
};
use crate::{protocolo, Resultado};

pub(crate) const ID_NULL: u8 = 0x01;
pub(crate) const ID_REPEAT_OBJECT_FAR: u8 = 0x02;
pub(crate) const ID_NEW_OBJECT: u8 = 0x04;
pub(crate) const ID_REPEAT_CLASS_FAR: u8 = 0x06;
pub(crate) const ID_SERIALIZABLE_CLASS: u8 = 0x09;
pub(crate) const ID_ENUM_TYPE_CLASS: u8 = 0x0C;
pub(crate) const ID_OBJECT_ARRAY_TYPE_CLASS: u8 = 0x0D;
/// Primeiro e último id de classe de um byte (`String`, `Object`, primitivos, caixas…).
pub(crate) const ID_BASICA_INICIO: u8 = 0x14;
pub(crate) const ID_BASICA_FIM: u8 = 0x31;
pub(crate) const ID_OBJECT_CLASS: u8 = 0x16;
pub(crate) const ID_PRIM_BOOLEAN: u8 = 0x20;
pub(crate) const ID_PRIM_BYTE: u8 = 0x21;
pub(crate) const ID_PRIM_SHORT: u8 = 0x22;
pub(crate) const ID_PRIM_INT: u8 = 0x23;
pub(crate) const ID_PRIM_LONG: u8 = 0x24;
pub(crate) const ID_PRIM_CHAR: u8 = 0x25;
pub(crate) const ID_PRIM_FLOAT: u8 = 0x26;
pub(crate) const ID_PRIM_DOUBLE: u8 = 0x27;
pub(crate) const ID_START_BLOCK_SMALL: u8 = 0x32;
pub(crate) const ID_START_BLOCK_MEDIUM: u8 = 0x33;
pub(crate) const ID_START_BLOCK_LARGE: u8 = 0x34;
pub(crate) const ID_END_BLOCK_DATA: u8 = 0x35;
pub(crate) const ID_WRITE_OBJECT_CLASS: u8 = 0x38;
pub(crate) const ID_REPEAT_OBJECT_NEAR: u8 = 0x39;
pub(crate) const ID_REPEAT_OBJECT_NEARISH: u8 = 0x3A;
pub(crate) const ID_REPEAT_CLASS_NEAR: u8 = 0x3B;
pub(crate) const ID_REPEAT_CLASS_NEARISH: u8 = 0x3C;
pub(crate) const ID_STRING_EMPTY: u8 = 0x3D;
pub(crate) const ID_STRING_SMALL: u8 = 0x3E;
pub(crate) const ID_STRING_MEDIUM: u8 = 0x3F;
pub(crate) const ID_STRING_LARGE: u8 = 0x40;
pub(crate) const ID_ARRAY_EMPTY: u8 = 0x41;
pub(crate) const ID_ARRAY_SMALL: u8 = 0x42;
pub(crate) const ID_ARRAY_MEDIUM: u8 = 0x43;
pub(crate) const ID_ARRAY_LARGE: u8 = 0x44;
pub(crate) const ID_BYTE_OBJECT: u8 = 0x49;
pub(crate) const ID_SHORT_OBJECT: u8 = 0x4A;
pub(crate) const ID_INTEGER_OBJECT: u8 = 0x4B;
pub(crate) const ID_LONG_OBJECT: u8 = 0x4C;
pub(crate) const ID_CHARACTER_OBJECT: u8 = 0x4D;
pub(crate) const ID_FLOAT_OBJECT: u8 = 0x4E;
pub(crate) const ID_DOUBLE_OBJECT: u8 = 0x4F;
pub(crate) const ID_BOOLEAN_TRUE: u8 = 0x50;
pub(crate) const ID_BOOLEAN_FALSE: u8 = 0x51;
pub(crate) const ID_COLLECTION_EMPTY: u8 = 0x52;
pub(crate) const ID_COLLECTION_SMALL: u8 = 0x53;
pub(crate) const ID_COLLECTION_MEDIUM: u8 = 0x54;
pub(crate) const ID_COLLECTION_LARGE: u8 = 0x55;
pub const ID_CC_ARRAY_LIST: u8 = 0x5A;
pub const ID_CC_LINKED_LIST: u8 = 0x5B;
pub(crate) const ID_SINGLETON_LIST: u8 = 0x5C;
pub(crate) const ID_EMPTY_LIST: u8 = 0x5D;
pub(crate) const ID_SINGLETON_SET: u8 = 0x61;
pub(crate) const ID_EMPTY_SET: u8 = 0x62;
pub(crate) const ID_SINGLETON_MAP: u8 = 0x68;
pub(crate) const ID_EMPTY_MAP: u8 = 0x69;

pub const VERSAO: u8 = 2;

/// Teto de aninhamento, na escrita e na leitura.
pub(crate) const MAX_PROFUNDIDADE: usize = 128;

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

impl Grafo {
    /// `new ObjectName(nome)`. `nome` segue como está: o Java serializa a string original.
    pub fn object_name(&mut self, nome: &str) -> Valor {
        let classe = Rc::new(Classe::Serializavel(DescritorClasse {
            nome: CLASSE_OBJECT_NAME.to_owned(),
            suid: UID_OBJECT_NAME,
            tem_write_object: true,
            campos: Vec::new(),
            superclasse: Rc::new(Classe::Basica(ID_OBJECT_CLASS)),
        }));
        let texto = self.texto(nome);
        self.inserir(Objeto::Instancia {
            classe,
            partes: vec![Parte {
                campos: Vec::new(),
                proprios: vec![Item::Objeto(texto)],
            }],
        })
    }
}

/// `writeObject(new ObjectName(nome))`, primeiro objeto do fluxo.
pub fn object_name(saida: &mut Vec<u8>, nome: &str) -> Resultado<()> {
    let mut grafo = Grafo::default();
    let raiz = grafo.object_name(nome);
    let mut c = Codificador::default();
    c.objeto(&grafo, raiz)?;
    saida.append(&mut c.saida);
    Ok(())
}

/// Escritor com os dois caches do river. Um codificador por fluxo (por mensagem JMX).
#[derive(Default)]
pub struct Codificador {
    pub saida: Vec<u8>,
    instancias: HashMap<usize, u32>,
    total_instancias: u32,
    classes: HashMap<String, u32>,
    total_classes: u32,
    profundidade: usize,
}

fn chave_de_classe(classe: &Classe) -> String {
    match classe {
        Classe::Basica(id) => format!("#{id}"),
        Classe::Serializavel(d) => d.nome.clone(),
        Classe::Enumeracao(n) => n.clone(),
        Classe::Matriz(c) => format!("[{}", chave_de_classe(c)),
    }
}

impl Codificador {
    fn u8(&mut self, b: u8) {
        self.saida.push(b);
    }

    fn bytes(&mut self, b: &[u8]) {
        self.saida.extend_from_slice(b);
    }

    /// Referência relativa (`diff` negativo) a um item já guardado no cache.
    fn referencia(&mut self, indice: u32, total: u32, [perto, medio, longe]: [u8; 3]) {
        let distancia = total - indice;
        if distancia <= 0x100 {
            self.u8(perto);
            self.u8(0u32.wrapping_sub(distancia) as u8);
        } else if distancia <= 0x1_0000 {
            self.u8(medio);
            self.bytes(&(0u32.wrapping_sub(distancia) as u16).to_be_bytes());
        } else {
            self.u8(longe);
            self.bytes(&indice.to_be_bytes());
        }
    }

    /// Marcador + contagem nas três larguras usadas por texto, matriz, coleção e bloco.
    /// Nas formas curtas, 256 e 65536 viajam como zero.
    fn contagem(&mut self, n: usize, [curta, media, longa]: [u8; 3]) {
        if n <= 0x100 {
            self.u8(curta);
            self.u8(n as u8);
        } else if n <= 0x1_0000 {
            self.u8(media);
            self.bytes(&(n as u16).to_be_bytes());
        } else {
            self.u8(longa);
            self.bytes(&(n as u32).to_be_bytes());
        }
    }

    fn guardar(&mut self, i: usize) {
        self.instancias.insert(i, self.total_instancias);
        self.total_instancias += 1;
    }

    fn guardar_classe(&mut self, chave: String) {
        self.classes.insert(chave, self.total_classes);
        self.total_classes += 1;
    }

    fn classe(&mut self, classe: &Classe) {
        if let Classe::Basica(id) = classe {
            self.u8(*id);
            return;
        }
        let chave = chave_de_classe(classe);
        if let Some(&indice) = self.classes.get(&chave) {
            let ids = [
                ID_REPEAT_CLASS_NEAR,
                ID_REPEAT_CLASS_NEARISH,
                ID_REPEAT_CLASS_FAR,
            ];
            self.referencia(indice, self.total_classes, ids);
            return;
        }
        match classe {
            Classe::Basica(_) => {}
            Classe::Serializavel(d) => {
                self.u8(if d.tem_write_object {
                    ID_WRITE_OBJECT_CLASS
                } else {
                    ID_SERIALIZABLE_CLASS
                });
                write_utf(&mut self.saida, &d.nome);
                self.bytes(&d.suid.to_be_bytes());
                self.guardar_classe(chave);
                self.bytes(&(d.campos.len() as u32).to_be_bytes());
                for campo in &d.campos {
                    write_utf(&mut self.saida, &campo.nome);
                    self.classe(&campo.tipo);
                    self.u8(u8::from(campo.nao_compartilhado));
                }
                self.classe(&d.superclasse);
            }
            Classe::Enumeracao(nome) => {
                self.u8(ID_ENUM_TYPE_CLASS);
                write_utf(&mut self.saida, nome);
                self.guardar_classe(chave);
            }
            Classe::Matriz(componente) => {
                self.u8(ID_OBJECT_ARRAY_TYPE_CLASS);
                self.classe(componente);
                self.guardar_classe(chave);
            }
        }
    }

    fn primitivo(&mut self, p: Primitivo) {
        match p {
            Primitivo::Bool(v) => self.u8(u8::from(v)),
            Primitivo::Byte(v) => self.u8(v),
            Primitivo::Short(v) => self.bytes(&v.to_be_bytes()),
            Primitivo::Int(v) => self.bytes(&v.to_be_bytes()),
            Primitivo::Long(v) => self.bytes(&v.to_be_bytes()),
            Primitivo::Char(v) => self.bytes(&v.to_be_bytes()),
            Primitivo::Float(v) => self.bytes(&v.to_be_bytes()),
            Primitivo::Double(v) => self.bytes(&v.to_be_bytes()),
        }
    }

    /// `writeObject(v)`.
    pub fn objeto(&mut self, grafo: &Grafo, v: Valor) -> Resultado<()> {
        match v {
            Valor::Nulo => self.u8(ID_NULL),
            Valor::Prim(_) => return Err(protocolo("primitivo cru onde se espera objeto")),
            Valor::Caixa(Primitivo::Bool(b)) => self.u8(if b {
                ID_BOOLEAN_TRUE
            } else {
                ID_BOOLEAN_FALSE
            }),
            Valor::Caixa(p) => {
                self.u8(match p {
                    Primitivo::Bool(_) | Primitivo::Byte(_) => ID_BYTE_OBJECT,
                    Primitivo::Short(_) => ID_SHORT_OBJECT,
                    Primitivo::Int(_) => ID_INTEGER_OBJECT,
                    Primitivo::Long(_) => ID_LONG_OBJECT,
                    Primitivo::Char(_) => ID_CHARACTER_OBJECT,
                    Primitivo::Float(_) => ID_FLOAT_OBJECT,
                    Primitivo::Double(_) => ID_DOUBLE_OBJECT,
                });
                self.primitivo(p);
            }
            Valor::Ref(i) => {
                if let Some(&indice) = self.instancias.get(&i) {
                    let ids = [
                        ID_REPEAT_OBJECT_NEAR,
                        ID_REPEAT_OBJECT_NEARISH,
                        ID_REPEAT_OBJECT_FAR,
                    ];
                    self.referencia(indice, self.total_instancias, ids);
                    return Ok(());
                }
                if self.profundidade >= MAX_PROFUNDIDADE {
                    return Err(protocolo("grafo aninhado demais"));
                }
                self.profundidade += 1;
                let feito = self.novo(grafo, i);
                self.profundidade -= 1;
                feito?;
            }
        }
        Ok(())
    }

    fn novo(&mut self, grafo: &Grafo, i: usize) -> Resultado<()> {
        let objeto = grafo
            .objetos
            .get(i)
            .ok_or_else(|| protocolo("referência fora do grafo"))?;
        match objeto {
            Objeto::Texto(t) => {
                let n = t.encode_utf16().count();
                if n == 0 {
                    self.u8(ID_STRING_EMPTY);
                } else {
                    let ids = [ID_STRING_SMALL, ID_STRING_MEDIUM, ID_STRING_LARGE];
                    self.contagem(n, ids);
                    utf_modificado(&mut self.saida, t);
                    self.guardar(i);
                }
            }
            Objeto::Instancia { classe, partes } => {
                let niveis = hierarquia(classe);
                if niveis.len() != partes.len() {
                    return Err(protocolo("instância sem uma parte por nível"));
                }
                self.u8(ID_NEW_OBJECT);
                self.classe(classe);
                self.guardar(i);
                for (d, parte) in niveis.into_iter().zip(partes) {
                    self.parte(grafo, d, parte)?;
                }
            }
            Objeto::Enumeracao { classe, constante } => {
                self.u8(ID_NEW_OBJECT);
                self.classe(classe);
                write_utf(&mut self.saida, constante);
                self.guardar(i);
            }
            Objeto::Colecao { tipo, itens } => {
                self.guardar(i);
                if itens.is_empty() {
                    self.u8(ID_COLLECTION_EMPTY);
                } else {
                    let ids = [
                        ID_COLLECTION_SMALL,
                        ID_COLLECTION_MEDIUM,
                        ID_COLLECTION_LARGE,
                    ];
                    self.contagem(itens.len(), ids);
                }
                self.u8(*tipo);
                for item in itens {
                    self.objeto(grafo, *item)?;
                }
            }
            Objeto::Involucro { id, itens } => {
                if !itens.is_empty() {
                    self.guardar(i);
                }
                self.u8(*id);
                for item in itens {
                    self.objeto(grafo, *item)?;
                }
            }
            Objeto::Matriz { componente, itens } => {
                if itens.is_empty() {
                    self.u8(ID_ARRAY_EMPTY);
                } else {
                    let ids = [ID_ARRAY_SMALL, ID_ARRAY_MEDIUM, ID_ARRAY_LARGE];
                    self.contagem(itens.len(), ids);
                }
                self.classe(componente);
                self.guardar(i);
                for item in itens {
                    self.objeto(grafo, *item)?;
                }
            }
            Objeto::MatrizPrimitiva {
                tipo,
                quantos,
                dados,
            } => {
                self.guardar(i);
                if *quantos == 0 {
                    self.u8(ID_ARRAY_EMPTY);
                } else {
                    let ids = [ID_ARRAY_SMALL, ID_ARRAY_MEDIUM, ID_ARRAY_LARGE];
                    self.contagem(*quantos, ids);
                }
                self.u8(*tipo);
                self.bytes(dados);
            }
        }
        Ok(())
    }

    fn parte(&mut self, grafo: &Grafo, d: &DescritorClasse, parte: &Parte) -> Resultado<()> {
        if d.campos.len() != parte.campos.len() {
            return Err(protocolo(format!("campos de {} incompletos", d.nome)));
        }
        for (campo, valor) in d.campos.iter().zip(&parte.campos) {
            let primitivo = matches!(
                *campo.tipo,
                Classe::Basica(ID_PRIM_BOOLEAN..=ID_PRIM_DOUBLE)
            );
            match (primitivo, valor) {
                (true, Valor::Prim(p)) => self.primitivo(*p),
                (true, _) => {
                    return Err(protocolo(format!("campo {} exige primitivo", campo.nome)))
                }
                (false, v) => self.objeto(grafo, *v)?,
            }
        }
        if !d.tem_write_object {
            return Ok(());
        }
        for item in &parte.proprios {
            match item {
                Item::Bloco(b) => {
                    let ids = [
                        ID_START_BLOCK_SMALL,
                        ID_START_BLOCK_MEDIUM,
                        ID_START_BLOCK_LARGE,
                    ];
                    // Diferente de texto e coleção, o bloco curto vai até 255.
                    if b.len() == 0x100 {
                        self.u8(ID_START_BLOCK_MEDIUM);
                        self.bytes(&0x100u16.to_be_bytes());
                    } else {
                        self.contagem(b.len(), ids);
                    }
                    self.bytes(b);
                }
                Item::Objeto(v) => self.objeto(grafo, *v)?,
            }
        }
        self.u8(ID_END_BLOCK_DATA);
        Ok(())
    }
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
        object_name(&mut s, "d:k=v").unwrap();
        let mut esperado = vec![0x04, 0x38, 0, 0, 0, 27];
        esperado.extend_from_slice(b"javax.management.ObjectName");
        esperado.extend_from_slice(&[0x0F, 0x03, 0xA7, 0x1B, 0xEB, 0x6D, 0x15, 0xCF]);
        esperado.extend_from_slice(&[0, 0, 0, 0, 0x16, 0x3E, 5]);
        esperado.extend_from_slice(b"d:k=v");
        esperado.push(0x35);
        assert_eq!(s, esperado);
    }

    #[test]
    fn referencias_relativas_nas_duas_larguras() {
        let mut grafo = Grafo::default();
        let primeiro = grafo.texto("a");
        let mut c = Codificador::default();
        c.objeto(&grafo, primeiro).unwrap();
        c.objeto(&grafo, primeiro).unwrap();
        assert!(c.saida.ends_with(&[ID_REPEAT_OBJECT_NEAR, 0xFF]));
        for _ in 0..256 {
            let outro = grafo.texto("b");
            c.objeto(&grafo, outro).unwrap();
        }
        c.objeto(&grafo, primeiro).unwrap();
        // 257 posições para trás já não cabem em um byte.
        assert!(c.saida.ends_with(&[ID_REPEAT_OBJECT_NEARISH, 0xFE, 0xFF]));
    }
}
