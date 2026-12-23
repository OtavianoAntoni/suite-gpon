//! Leitura do river (versão 2) para um [`Grafo`]. Fonte: `RiverUnmarshaller`, `2.0.11.Final`.
//!
//! Não suportado (vira erro, nunca pânico): `Externalizable`, proxies, objetos "unshared",
//! tabelas de classes/objetos predefinidos e coleções além de `ArrayList`/`LinkedList`/
//! `Collections.singleton*|empty*` (`HashMap`, `HashSet` etc. vêm como serializáveis comuns).
//! Em classe com `writeObject` supõe-se que os campos vêm antes dos dados próprios.

use std::rc::Rc;

use crate::grafo::{
    hierarquia, Campo, Classe, DescritorClasse, Grafo, Item, Objeto, Parte, Primitivo, Valor,
};
use crate::river::*;
use crate::wire::Leitor;
use crate::{protocolo, Resultado};

const MAX_CAMPOS: usize = 1024;

/// Lê um fluxo com um único objeto: byte de versão + `readObject`, sem sobras.
pub fn decodificar(fluxo: &[u8]) -> Resultado<(Grafo, Valor)> {
    let mut d = Decodificador {
        l: Leitor::novo(fluxo),
        grafo: Grafo::default(),
        instancias: Vec::new(),
        classes: Vec::new(),
        profundidade: 0,
    };
    let versao = d.l.u8()?;
    if versao != VERSAO {
        return Err(protocolo(format!("river versão {versao}, esperada {VERSAO}")));
    }
    let lider = d.l.u8()?;
    let raiz = d.objeto(lider)?;
    if !d.l.acabou() {
        return Err(protocolo(format!(
            "sobraram {} bytes depois do objeto",
            d.l.resto().len()
        )));
    }
    Ok((d.grafo, raiz))
}

struct Decodificador<'a> {
    l: Leitor<'a>,
    grafo: Grafo,
    /// Cache de instâncias: posição no cache → índice na arena.
    instancias: Vec<usize>,
    /// `None` é a vaga reservada de uma classe ainda em leitura.
    classes: Vec<Option<Rc<Classe>>>,
    profundidade: usize,
}

/// Índice absoluto de uma referência "perto"/"médio" (`base - 256 + byte`).
fn voltar(total: usize, base: usize, valor: usize) -> Resultado<usize> {
    (total + valor)
        .checked_sub(base)
        .ok_or_else(|| protocolo("referência para antes do começo do cache"))
}

impl Decodificador<'_> {
    fn u64(&mut self) -> Resultado<u64> {
        let mut v = [0u8; 8];
        v.copy_from_slice(self.l.bytes(8)?);
        Ok(u64::from_be_bytes(v))
    }

    /// Contagem de elementos que ocupam ao menos um byte cada: maior que o resto é lixo.
    fn contagem(&self, n: usize) -> Resultado<usize> {
        if n > self.l.resto().len() {
            return Err(protocolo(format!("contagem {n} maior que o fluxo")));
        }
        Ok(n)
    }

    /// Larguras curta (0 = 256), média (0 = 65536) e longa.
    fn tamanho(&mut self, lider: u8, curta: u8, media: u8) -> Resultado<usize> {
        let n = if lider == curta {
            match self.l.u8()? {
                0 => 0x100,
                n => usize::from(n),
            }
        } else if lider == media {
            match self.l.u16()? {
                0 => 0x1_0000,
                n => usize::from(n),
            }
        } else {
            self.l.u32()? as usize
        };
        self.contagem(n)
    }

    /// `n` unidades UTF-16 em UTF "modificado".
    fn utf(&mut self, n: usize) -> Resultado<String> {
        let mut unidades = Vec::with_capacity(self.contagem(n)?);
        for _ in 0..n {
            let a = u16::from(self.l.u8()?);
            let c = if a < 0x80 {
                a
            } else if a & 0xE0 == 0xC0 {
                let b = u16::from(self.l.u8()?);
                (a & 0x1F) << 6 | (b & 0x3F)
            } else if a & 0xF0 == 0xE0 {
                let b = u16::from(self.l.u8()?);
                let c = u16::from(self.l.u8()?);
                (a & 0x0F) << 12 | (b & 0x3F) << 6 | (c & 0x3F)
            } else {
                return Err(protocolo("UTF modificado inválido"));
            };
            unidades.push(c);
        }
        String::from_utf16(&unidades).map_err(|_| protocolo("texto com surrogate solto"))
    }

    /// `readString`: contagem em `int` + UTF.
    fn cadeia(&mut self) -> Resultado<String> {
        let n = self.l.u32()? as usize;
        self.utf(n)
    }

    fn classe_guardada(&self, i: usize) -> Resultado<Rc<Classe>> {
        self.classes
            .get(i)
            .and_then(Clone::clone)
            .ok_or_else(|| protocolo(format!("referência de classe inválida: {i}")))
    }

    fn classe(&mut self) -> Resultado<Rc<Classe>> {
        let lider = self.l.u8()?;
        self.classe_com(lider)
    }

    fn classe_com(&mut self, lider: u8) -> Resultado<Rc<Classe>> {
        if self.profundidade >= MAX_PROFUNDIDADE {
            return Err(protocolo("descritores aninhados demais"));
        }
        self.profundidade += 1;
        let classe = self.descritor(lider);
        self.profundidade -= 1;
        classe
    }

    fn descritor(&mut self, lider: u8) -> Resultado<Rc<Classe>> {
        let total = self.classes.len();
        match lider {
            ID_BASICA_INICIO..=ID_BASICA_FIM => Ok(Rc::new(Classe::Basica(lider))),
            ID_REPEAT_CLASS_NEAR => {
                let b = usize::from(self.l.u8()?);
                self.classe_guardada(voltar(total, 0x100, b)?)
            }
            ID_REPEAT_CLASS_NEARISH => {
                let b = usize::from(self.l.u16()?);
                self.classe_guardada(voltar(total, 0x1_0000, b)?)
            }
            ID_REPEAT_CLASS_FAR => {
                let i = self.l.u32()? as usize;
                self.classe_guardada(i)
            }
            ID_SERIALIZABLE_CLASS | ID_WRITE_OBJECT_CLASS => {
                self.classes.push(None);
                let nome = self.cadeia()?;
                let suid = self.u64()? as i64;
                let n = self.l.u32()? as usize;
                if n > MAX_CAMPOS {
                    return Err(protocolo(format!("{nome}: {n} campos")));
                }
                let mut campos = Vec::with_capacity(n);
                for _ in 0..n {
                    let nome = self.cadeia()?;
                    let tipo = self.classe()?;
                    let nao_compartilhado = self.l.u8()? != 0;
                    campos.push(Campo {
                        nome,
                        tipo,
                        nao_compartilhado,
                    });
                }
                let superclasse = self.classe()?;
                let classe = Rc::new(Classe::Serializavel(DescritorClasse {
                    nome,
                    suid,
                    tem_write_object: lider == ID_WRITE_OBJECT_CLASS,
                    campos,
                    superclasse,
                }));
                self.classes[total] = Some(Rc::clone(&classe));
                Ok(classe)
            }
            ID_ENUM_TYPE_CLASS => {
                let classe = Rc::new(Classe::Enumeracao(self.cadeia()?));
                self.classes.push(Some(Rc::clone(&classe)));
                Ok(classe)
            }
            ID_OBJECT_ARRAY_TYPE_CLASS => {
                let classe = Rc::new(Classe::Matriz(self.classe()?));
                self.classes.push(Some(Rc::clone(&classe)));
                Ok(classe)
            }
            o => Err(protocolo(format!("descritor de classe 0x{o:02x} não suportado"))),
        }
    }

    /// Guarda o objeto na arena e no cache de instâncias.
    fn guardado(&mut self, objeto: Objeto) -> (usize, Valor) {
        let i = self.grafo.objetos.len();
        let v = self.grafo.inserir(objeto);
        self.instancias.push(i);
        (i, v)
    }

    fn referencia(&self, i: usize) -> Resultado<Valor> {
        self.instancias
            .get(i)
            .map(|&a| Valor::Ref(a))
            .ok_or_else(|| protocolo(format!("referência de instância inválida: {i}")))
    }

    fn itens(&mut self, n: usize) -> Resultado<Vec<Valor>> {
        let mut itens = Vec::with_capacity(n);
        for _ in 0..n {
            let lider = self.l.u8()?;
            itens.push(self.objeto(lider)?);
        }
        Ok(itens)
    }

    fn primitivo(&mut self, tipo: u8) -> Resultado<Primitivo> {
        Ok(match tipo {
            ID_PRIM_BOOLEAN => Primitivo::Bool(self.l.u8()? != 0),
            ID_PRIM_BYTE => Primitivo::Byte(self.l.u8()?),
            ID_PRIM_SHORT => Primitivo::Short(self.l.u16()? as i16),
            ID_PRIM_INT => Primitivo::Int(self.l.u32()? as i32),
            ID_PRIM_LONG => Primitivo::Long(self.u64()? as i64),
            ID_PRIM_CHAR => Primitivo::Char(self.l.u16()?),
            ID_PRIM_FLOAT => Primitivo::Float(self.l.u32()?),
            ID_PRIM_DOUBLE => Primitivo::Double(self.u64()?),
            o => return Err(protocolo(format!("tipo primitivo 0x{o:02x}"))),
        })
    }

    fn objeto(&mut self, lider: u8) -> Resultado<Valor> {
        if self.profundidade >= MAX_PROFUNDIDADE {
            return Err(protocolo("grafo aninhado demais"));
        }
        self.profundidade += 1;
        let v = self.valor(lider);
        self.profundidade -= 1;
        v
    }

    fn valor(&mut self, lider: u8) -> Resultado<Valor> {
        let total = self.instancias.len();
        match lider {
            ID_NULL => Ok(Valor::Nulo),
            ID_REPEAT_OBJECT_NEAR => {
                let b = usize::from(self.l.u8()?);
                self.referencia(voltar(total, 0x100, b)?)
            }
            ID_REPEAT_OBJECT_NEARISH => {
                let b = usize::from(self.l.u16()?);
                self.referencia(voltar(total, 0x1_0000, b)?)
            }
            ID_REPEAT_OBJECT_FAR => {
                let i = self.l.u32()? as usize;
                self.referencia(i)
            }
            ID_STRING_EMPTY => Ok(self.grafo.inserir(Objeto::Texto(String::new()))),
            ID_STRING_SMALL | ID_STRING_MEDIUM | ID_STRING_LARGE => {
                let n = self.tamanho(lider, ID_STRING_SMALL, ID_STRING_MEDIUM)?;
                let texto = self.utf(n)?;
                Ok(self.guardado(Objeto::Texto(texto)).1)
            }
            ID_BOOLEAN_TRUE => Ok(Valor::Caixa(Primitivo::Bool(true))),
            ID_BOOLEAN_FALSE => Ok(Valor::Caixa(Primitivo::Bool(false))),
            ID_BYTE_OBJECT => self.caixa(ID_PRIM_BYTE),
            ID_SHORT_OBJECT => self.caixa(ID_PRIM_SHORT),
            ID_INTEGER_OBJECT => self.caixa(ID_PRIM_INT),
            ID_LONG_OBJECT => self.caixa(ID_PRIM_LONG),
            ID_CHARACTER_OBJECT => self.caixa(ID_PRIM_CHAR),
            ID_FLOAT_OBJECT => self.caixa(ID_PRIM_FLOAT),
            ID_DOUBLE_OBJECT => self.caixa(ID_PRIM_DOUBLE),
            ID_NEW_OBJECT => self.novo(),
            ID_COLLECTION_EMPTY | ID_COLLECTION_SMALL | ID_COLLECTION_MEDIUM
            | ID_COLLECTION_LARGE => self.colecao(lider),
            ID_SINGLETON_LIST | ID_SINGLETON_SET => self.involucro(lider, 1),
            ID_SINGLETON_MAP => self.involucro(lider, 2),
            ID_EMPTY_LIST | ID_EMPTY_SET | ID_EMPTY_MAP => Ok(self.grafo.inserir(
                Objeto::Involucro {
                    id: lider,
                    itens: Vec::new(),
                },
            )),
            ID_ARRAY_EMPTY | ID_ARRAY_SMALL | ID_ARRAY_MEDIUM | ID_ARRAY_LARGE => {
                self.matriz(lider)
            }
            o => Err(protocolo(format!("marcador river 0x{o:02x} não suportado"))),
        }
    }

    fn caixa(&mut self, tipo: u8) -> Resultado<Valor> {
        Ok(Valor::Caixa(self.primitivo(tipo)?))
    }

    fn colecao(&mut self, lider: u8) -> Resultado<Valor> {
        let n = if lider == ID_COLLECTION_EMPTY {
            0
        } else {
            self.tamanho(lider, ID_COLLECTION_SMALL, ID_COLLECTION_MEDIUM)?
        };
        let tipo = self.l.u8()?;
        if tipo != ID_CC_ARRAY_LIST && tipo != ID_CC_LINKED_LIST {
            return Err(protocolo(format!("coleção 0x{tipo:02x} não suportada")));
        }
        let (i, v) = self.guardado(Objeto::Colecao {
            tipo,
            itens: Vec::new(),
        });
        let lidos = self.itens(n)?;
        if let Objeto::Colecao { itens, .. } = &mut self.grafo.objetos[i] {
            *itens = lidos;
        }
        Ok(v)
    }

    fn involucro(&mut self, id: u8, n: usize) -> Resultado<Valor> {
        let (i, v) = self.guardado(Objeto::Involucro {
            id,
            itens: Vec::new(),
        });
        let lidos = self.itens(n)?;
        if let Objeto::Involucro { itens, .. } = &mut self.grafo.objetos[i] {
            *itens = lidos;
        }
        Ok(v)
    }

    fn matriz(&mut self, lider: u8) -> Resultado<Valor> {
        let n = if lider == ID_ARRAY_EMPTY {
            0
        } else {
            self.tamanho(lider, ID_ARRAY_SMALL, ID_ARRAY_MEDIUM)?
        };
        let tipo = self.l.u8()?;
        if (ID_PRIM_BOOLEAN..=ID_PRIM_DOUBLE).contains(&tipo) {
            let largura = match tipo {
                ID_PRIM_BOOLEAN => None,
                ID_PRIM_BYTE => Some(1),
                ID_PRIM_SHORT | ID_PRIM_CHAR => Some(2),
                ID_PRIM_INT | ID_PRIM_FLOAT => Some(4),
                _ => Some(8),
            };
            // Booleanos vêm empacotados, 8 por byte.
            let bytes = largura.map_or(n.div_ceil(8), |l| n.saturating_mul(l));
            let dados = self.l.bytes(bytes)?.to_vec();
            let objeto = Objeto::MatrizPrimitiva {
                tipo,
                quantos: n,
                dados,
            };
            return Ok(self.guardado(objeto).1);
        }
        let componente = self.classe_com(tipo)?;
        let (i, v) = self.guardado(Objeto::Matriz {
            componente,
            itens: Vec::new(),
        });
        let lidos = self.itens(n)?;
        if let Objeto::Matriz { itens, .. } = &mut self.grafo.objetos[i] {
            *itens = lidos;
        }
        Ok(v)
    }

    fn novo(&mut self) -> Resultado<Valor> {
        let classe = self.classe()?;
        if matches!(*classe, Classe::Enumeracao(_)) {
            let constante = self.cadeia()?;
            let objeto = Objeto::Enumeracao { classe, constante };
            return Ok(self.guardado(objeto).1);
        }
        if !matches!(*classe, Classe::Serializavel(_)) {
            return Err(protocolo("objeto novo de classe não serializável"));
        }
        // Entra no cache antes dos campos: eles podem apontar de volta para o objeto.
        let (i, v) = self.guardado(Objeto::Instancia {
            classe: Rc::clone(&classe),
            partes: Vec::new(),
        });
        let mut lidas = Vec::new();
        for d in hierarquia(&classe) {
            lidas.push(self.parte(d)?);
        }
        if let Objeto::Instancia { partes, .. } = &mut self.grafo.objetos[i] {
            *partes = lidas;
        }
        Ok(v)
    }

    fn parte(&mut self, d: &DescritorClasse) -> Resultado<Parte> {
        let mut campos = Vec::with_capacity(d.campos.len());
        for campo in &d.campos {
            campos.push(match *campo.tipo {
                Classe::Basica(t @ ID_PRIM_BOOLEAN..=ID_PRIM_DOUBLE) => {
                    Valor::Prim(self.primitivo(t)?)
                }
                _ => {
                    let lider = self.l.u8()?;
                    self.objeto(lider)?
                }
            });
        }
        let mut proprios = Vec::new();
        if d.tem_write_object {
            loop {
                let lider = self.l.u8()?;
                let tamanho = match lider {
                    ID_END_BLOCK_DATA => break,
                    ID_START_BLOCK_SMALL => usize::from(self.l.u8()?),
                    ID_START_BLOCK_MEDIUM => usize::from(self.l.u16()?),
                    ID_START_BLOCK_LARGE => self.l.u32()? as usize,
                    _ => {
                        proprios.push(Item::Objeto(self.objeto(lider)?));
                        continue;
                    }
                };
                proprios.push(Item::Bloco(self.l.bytes(tamanho)?.to_vec()));
            }
        }
        Ok(Parte { campos, proprios })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn basica(id: u8) -> Rc<Classe> {
        Rc::new(Classe::Basica(id))
    }

    /// `java.util.HashMap` com uma entrada, no layout do `writeObject` do JDK.
    fn mapa(grafo: &mut Grafo, chave: Valor, valor: Valor) -> Valor {
        let campo = |nome: &str, tipo| Campo {
            nome: nome.into(),
            tipo: basica(tipo),
            nao_compartilhado: false,
        };
        let classe = Rc::new(Classe::Serializavel(DescritorClasse {
            nome: "java.util.HashMap".into(),
            suid: 362_498_820_763_181_265,
            tem_write_object: true,
            campos: vec![
                campo("loadFactor", ID_PRIM_FLOAT),
                campo("threshold", ID_PRIM_INT),
            ],
            superclasse: basica(ID_OBJECT_CLASS),
        }));
        grafo.inserir(Objeto::Instancia {
            classe,
            partes: vec![Parte {
                campos: vec![
                    Valor::Prim(Primitivo::Float(0.75f32.to_bits())),
                    Valor::Prim(Primitivo::Int(12)),
                ],
                proprios: vec![
                    Item::Bloco([16u32.to_be_bytes(), 1u32.to_be_bytes()].concat()),
                    Item::Objeto(chave),
                    Item::Objeto(valor),
                ],
            }],
        })
    }

    fn codificar(grafo: &Grafo, raiz: Valor) -> Vec<u8> {
        let mut c = Codificador::default();
        c.saida.push(VERSAO);
        c.objeto(grafo, raiz).unwrap();
        c.saida
    }

    fn amostra() -> Vec<u8> {
        let mut g = Grafo::default();
        let chave = g.texto("k");
        let constante = g.inserir(Objeto::Enumeracao {
            classe: Rc::new(Classe::Enumeracao("x.Cor".into())),
            constante: "AZUL".into(),
        });
        let matriz = g.inserir(Objeto::Matriz {
            componente: Rc::new(Classe::Enumeracao("x.Cor".into())),
            itens: vec![constante, constante, Valor::Nulo],
        });
        let primitivos = g.inserir(Objeto::MatrizPrimitiva {
            tipo: ID_PRIM_INT,
            quantos: 1,
            dados: vec![0, 0, 0, 9],
        });
        let vazia = g.inserir(Objeto::Involucro {
            id: ID_EMPTY_LIST,
            itens: Vec::new(),
        });
        let mapa = mapa(&mut g, chave, matriz);
        let lista = g.inserir(Objeto::Colecao {
            tipo: ID_CC_ARRAY_LIST,
            itens: vec![
                mapa,
                chave,
                primitivos,
                vazia,
                Valor::Caixa(Primitivo::Long(-1)),
                Valor::Caixa(Primitivo::Bool(true)),
                mapa,
            ],
        });
        codificar(&g, lista)
    }

    #[test]
    fn hash_map_byte_a_byte() {
        let mut g = Grafo::default();
        let chave = g.texto("k");
        let valor = g.texto("v");
        let raiz = mapa(&mut g, chave, valor);
        let mut esperado = vec![0x02, 0x04, 0x38, 0, 0, 0, 17];
        esperado.extend_from_slice(b"java.util.HashMap");
        esperado.extend_from_slice(&362_498_820_763_181_265i64.to_be_bytes());
        esperado.extend_from_slice(&[0, 0, 0, 2, 0, 0, 0, 10]);
        esperado.extend_from_slice(b"loadFactor");
        esperado.extend_from_slice(&[0x26, 0, 0, 0, 0, 9]);
        esperado.extend_from_slice(b"threshold");
        esperado.extend_from_slice(&[0x23, 0, 0x16]);
        // campos crus; um bloco com buckets e size; chave e valor fora do bloco; fim.
        esperado.extend_from_slice(&[0x3F, 0x40, 0, 0, 0, 0, 0, 12]);
        esperado.extend_from_slice(&[0x32, 8, 0, 0, 0, 16, 0, 0, 0, 1]);
        esperado.extend_from_slice(&[0x3E, 1, b'k', 0x3E, 1, b'v', 0x35]);
        assert_eq!(codificar(&g, raiz), esperado);
    }

    #[test]
    fn ida_e_volta_com_referencias() {
        let bytes = amostra();
        let (grafo, raiz) = decodificar(&bytes).unwrap();
        assert_eq!(codificar(&grafo, raiz), bytes);
        let itens = grafo.itens(raiz).unwrap();
        assert_eq!(itens.len(), 7);
        assert_eq!(itens[0], itens[6], "a mesma instância continua a mesma");
        assert_eq!(grafo.como_texto(itens[1]), Some("k"));
        assert!(grafo.textos_alcancaveis(raiz).contains(&"k"));
    }

    #[test]
    fn fluxo_cortado_da_erro_sem_panico() {
        let bytes = amostra();
        for n in 0..bytes.len() {
            assert!(decodificar(&bytes[..n]).is_err(), "cortado em {n}");
        }
    }

    #[test]
    fn lixo_da_erro() {
        assert!(decodificar(&[3, 1]).is_err(), "versão errada");
        assert!(decodificar(&[2, 1, 1]).is_err(), "sobra");
        assert!(decodificar(&[2, 0x39, 0xFF]).is_err(), "referência sem alvo");
        assert!(decodificar(&[2, 0x55, 0xFF, 0xFF, 0xFF, 0xFF, 0x5A]).is_err());
        let fundo = [vec![2u8], [0x53, 1, 0x5A].repeat(1000), vec![1]].concat();
        assert!(decodificar(&fundo).is_err(), "aninhamento sem limite");
    }
}
