//! Argumentos Java montados em Rust, com o mesmo leiaute que o river do cliente AMS produz.
//!
//! Nada aqui é adivinhado: SUID, nomes, ordem e tipo dos campos saem dos fluxos do
//! `OraculoRiver` e de respostas reais do servidor (fora do repositório). Os testes de
//! [`crate::busca`] comparam byte a byte.
//!
//! | classe | SUID | `writeObject` |
//! |---|---|---|
//! | `CustomerCriteria`, `CustomerCriteriaAttribute`, `MObjectType` | 1 | não |
//! | `java.util.HashMap` | 362498820763181265 | sim |
//! | `java.util.LinkedHashMap` | 3801124242820219131 | não (herda o do `HashMap`) |
//! | `java.util.Arrays$ArrayList` | -2764017481108945198 | não |
//! | `MObjectId` | 8366832696397676667 | não |
//! | `MObjectIdField` | 5315093861551293755 | não |
//!
//! # Identidade de texto
//!
//! O river manda referência quando o Java reaproveita a **mesma instância** de `String`. Literais
//! (o nome do atributo) são uma só instância; o nome de campo do `MObjectId` é a mesma instância na
//! chave do mapa e em `m_name`. Para `m_domain` de dois `MObjectType` supõem-se instâncias
//! distintas (o Java cria uma ao recortar o texto); o oráculo de dois tipos é quem confirma. Para o
//! servidor as duas formas significam a mesma coisa.

use std::rc::Rc;

use crate::grafo::{Campo, Classe, DescritorClasse, Grafo, Item, Objeto, Parte, Primitivo, Valor};
use crate::river::{ID_CC_ARRAY_LIST, ID_OBJECT_CLASS, ID_PRIM_BOOLEAN, ID_PRIM_FLOAT, ID_PRIM_INT};

pub const CLASSE_CRITERIO: &str = "com.alcatel.axs.api.bidm.CustomerCriteria";
pub const CLASSE_ATRIBUTO: &str = "com.alcatel.axs.api.bidm.CustomerCriteriaAttribute";
pub const CLASSE_OPERADOR: &str = "com.alcatel.axs.api.bidm.CustomerOperator";
pub const CLASSE_TIPO: &str = "com.alcatel.axs.management.MObjectType";
pub const CLASSE_MOID: &str = "com.alcatel.axs.management.naming.MObjectId";
const CLASSE_CAMPO_MOID: &str = "com.alcatel.axs.management.naming.MObjectIdField";

const DOMINIO_ISAM: &str = "nemodel.iSAM.6.2";

/// Um `MObjectType` (`<domínio>:service=<serviço>,type=mobject`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TipoMo {
    pub dominio: &'static str,
    pub servico: &'static str,
}

const fn isam(servico: &'static str) -> TipoMo {
    TipoMo {
        dominio: DOMINIO_ISAM,
        servico,
    }
}

impl TipoMo {
    pub const ONT: TipoMo = isam("ont");
    pub const NG2_ONT: TipoMo = isam("ng2Ont");

    /// Tipos que a sonda aceita. Os `…VlanPortAssoc` aparecem nos atributos SMA deste AMS e `vlan`
    /// na lista de MBeans de template; **nenhum foi buscado ao vivo** por `findObjectsByType`.
    pub const CONHECIDOS: [TipoMo; 6] = [
        Self::ONT,
        Self::NG2_ONT,
        isam("l2VlanPortAssoc"),
        isam("gponL2VlanPortAssoc"),
        isam("ng2GponL2VlanPortAssoc"),
        isam("vlan"),
    ];

    /// Pelo nome do serviço, sem diferenciar maiúsculas.
    pub fn de_nome(nome: &str) -> Option<TipoMo> {
        Self::CONHECIDOS
            .into_iter()
            .find(|t| t.servico.eq_ignore_ascii_case(nome))
    }

    /// `MObjectType.hashCode()`, que viaja no campo `m_hashCode`:
    /// `31 * domínio.hashCode() + serviço.hashCode()`. Conferido com o valor do oráculo para
    /// `ont`; o oráculo imprime os demais.
    pub fn hash_code(self) -> i32 {
        hash_java(self.dominio)
            .wrapping_mul(31)
            .wrapping_add(hash_java(self.servico))
    }
}

/// `String.hashCode()`.
pub fn hash_java(texto: &str) -> i32 {
    texto
        .encode_utf16()
        .fold(0, |h: i32, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

fn basica(id: u8) -> Rc<Classe> {
    Rc::new(Classe::Basica(id))
}

/// Descritor de classe. `campos` são `(nome, id do tipo)` na ordem do fio.
fn classe(
    nome: &str,
    suid: i64,
    tem_write_object: bool,
    campos: &[(&str, u8)],
    superclasse: Rc<Classe>,
) -> Rc<Classe> {
    Rc::new(Classe::Serializavel(DescritorClasse {
        nome: nome.to_owned(),
        suid,
        tem_write_object,
        campos: campos
            .iter()
            .map(|&(nome, tipo)| Campo {
                nome: nome.to_owned(),
                tipo: basica(tipo),
                nao_compartilhado: false,
            })
            .collect(),
        superclasse,
    }))
}

/// Instância de classe cuja superclasse não é serializável.
fn instancia(g: &mut Grafo, classe: Rc<Classe>, campos: Vec<Valor>) -> Valor {
    g.inserir(Objeto::Instancia {
        classe,
        partes: vec![Parte {
            campos,
            proprios: Vec::new(),
        }],
    })
}

/// Tamanho da tabela de um `HashMap` vazio depois de `n` `put`.
fn capacidade(n: usize) -> u32 {
    let mut capacidade = 16u32;
    while n as u64 > u64::from(capacidade / 4 * 3) {
        capacidade *= 2;
    }
    capacidade
}

fn classe_hash_map() -> Rc<Classe> {
    classe(
        "java.util.HashMap",
        362_498_820_763_181_265,
        true,
        &[("loadFactor", ID_PRIM_FLOAT), ("threshold", ID_PRIM_INT)],
        basica(ID_OBJECT_CLASS),
    )
}

/// Parte `HashMap` de um mapa não vazio: os dois campos, um bloco `tabela|size` e os pares, na
/// ordem recebida.
fn parte_hash_map(pares: &[(Valor, Valor)]) -> Parte {
    let tabela = capacidade(pares.len());
    let bloco = [tabela.to_be_bytes(), (pares.len() as u32).to_be_bytes()].concat();
    let mut proprios = vec![Item::Bloco(bloco)];
    for &(chave, valor) in pares {
        proprios.push(Item::Objeto(chave));
        proprios.push(Item::Objeto(valor));
    }
    Parte {
        campos: vec![
            Valor::Prim(Primitivo::Float(0.75f32.to_bits())),
            Valor::Prim(Primitivo::Int((tabela / 4 * 3) as i32)),
        ],
        proprios,
    }
}

/// `new HashMap<>()` + um `put` por entrada `(hashCode, chave, valor)`. O Java grava por balde e,
/// dentro do balde, na ordem de inserção.
fn hash_map(g: &mut Grafo, mut entradas: Vec<(i32, Valor, Valor)>) -> Valor {
    let mascara = capacidade(entradas.len()) - 1;
    entradas.sort_by_key(|&(hash, _, _)| {
        let h = hash as u32;
        (h ^ (h >> 16)) & mascara
    });
    let pares: Vec<(Valor, Valor)> = entradas.into_iter().map(|(_, c, v)| (c, v)).collect();
    g.inserir(Objeto::Instancia {
        classe: classe_hash_map(),
        partes: vec![parte_hash_map(&pares)],
    })
}

/// `new MObjectType(...)`. Cada chamada cria textos novos.
pub fn tipo_mo(g: &mut Grafo, tipo: TipoMo) -> Valor {
    let dominio = g.texto(tipo.dominio);
    let servico = g.texto(tipo.servico);
    let classe = classe(
        CLASSE_TIPO,
        1,
        false,
        &[
            ("m_domain", ID_OBJECT_CLASS),
            ("m_hashCode", ID_PRIM_INT),
            ("m_service", ID_OBJECT_CLASS),
        ],
        basica(ID_OBJECT_CLASS),
    );
    let hash = Valor::Prim(Primitivo::Int(tipo.hash_code()));
    instancia(g, classe, vec![dominio, hash, servico])
}

/// `ArrayList` com um `CustomerCriteria` que procura `valor` no atributo `atributo` de cada tipo
/// (o `List<CustomerCriteria>` de `findCustomers`). `tipos` não pode ser vazio nem repetir.
pub fn criterios(
    g: &mut Grafo,
    tipos: &[TipoMo],
    atributo: &str,
    operador: &str,
    valor: &str,
) -> Valor {
    let atributo = g.texto(atributo);
    let classe_atributo = classe(
        CLASSE_ATRIBUTO,
        1,
        false,
        &[
            ("m_attributeName", ID_OBJECT_CLASS),
            ("m_isExtraAttribute", ID_PRIM_BOOLEAN),
        ],
        basica(ID_OBJECT_CLASS),
    );
    let classe_lista_fixa = classe(
        "java.util.Arrays$ArrayList",
        -2_764_017_481_108_945_198,
        false,
        &[("a", ID_OBJECT_CLASS)],
        basica(ID_OBJECT_CLASS),
    );
    let entradas = tipos
        .iter()
        .map(|&tipo| {
            let chave = tipo_mo(g, tipo);
            let extra = Valor::Prim(Primitivo::Bool(false));
            let item = instancia(g, Rc::clone(&classe_atributo), vec![atributo, extra]);
            let matriz = g.inserir(Objeto::Matriz {
                componente: Rc::clone(&classe_atributo),
                itens: vec![item],
            });
            let lista = instancia(g, Rc::clone(&classe_lista_fixa), vec![matriz]);
            (tipo.hash_code(), chave, lista)
        })
        .collect();
    let mapa = hash_map(g, entradas);
    let operador = g.inserir(Objeto::Enumeracao {
        classe: Rc::new(Classe::Enumeracao(CLASSE_OPERADOR.to_owned())),
        constante: operador.to_owned(),
    });
    let valor = g.texto(valor);
    let classe_criterio = classe(
        CLASSE_CRITERIO,
        1,
        false,
        &[
            ("m_criteria", ID_OBJECT_CLASS),
            ("m_operator", ID_OBJECT_CLASS),
            ("m_value", ID_OBJECT_CLASS),
        ],
        basica(ID_OBJECT_CLASS),
    );
    let criterio = instancia(g, classe_criterio, vec![mapa, operador, valor]);
    g.inserir(Objeto::Colecao {
        tipo: ID_CC_ARRAY_LIST,
        itens: vec![criterio],
    })
}

/// `MObjectId` a partir dos campos `(nome, valor)`, na ordem (`elementNr` primeiro).
/// `campos` não pode ser vazio.
pub fn mobject_id(g: &mut Grafo, campos: &[(&str, &str)]) -> Valor {
    let classe_campo = classe(
        CLASSE_CAMPO_MOID,
        5_315_093_861_551_293_755,
        false,
        &[("m_name", ID_OBJECT_CLASS), ("m_value", ID_OBJECT_CLASS)],
        basica(ID_OBJECT_CLASS),
    );
    let pares: Vec<(Valor, Valor)> = campos
        .iter()
        .map(|&(nome, valor)| {
            let nome = g.texto(nome);
            let valor = g.texto(valor);
            let campo = instancia(g, Rc::clone(&classe_campo), vec![nome, valor]);
            (nome, campo)
        })
        .collect();
    let classe_mapa = classe(
        "java.util.LinkedHashMap",
        3_801_124_242_820_219_131,
        false,
        &[("accessOrder", ID_PRIM_BOOLEAN)],
        classe_hash_map(),
    );
    let mapa = g.inserir(Objeto::Instancia {
        classe: classe_mapa,
        // Da superclasse para a classe.
        partes: vec![
            parte_hash_map(&pares),
            Parte {
                campos: vec![Valor::Prim(Primitivo::Bool(false))],
                proprios: Vec::new(),
            },
        ],
    });
    let classe_id = classe(
        CLASSE_MOID,
        8_366_832_696_397_676_667,
        false,
        &[("m_objectIdFieldMap", ID_OBJECT_CLASS)],
        basica(ID_OBJECT_CLASS),
    );
    instancia(g, classe_id, vec![mapa])
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn hash_code_dos_tipos() {
        assert_eq!(hash_java("ont"), 110_197);
        // 0x35A38A57: valor gravado pelo oráculo.
        assert_eq!(TipoMo::ONT.hash_code(), 899_910_231);
        assert_eq!(TipoMo::NG2_ONT.hash_code(), 0xF71A_55FE_u32 as i32);
    }

    #[test]
    fn tabela_do_hash_map() {
        assert_eq!(capacidade(1), 16);
        assert_eq!(capacidade(12), 16);
        assert_eq!(capacidade(13), 32);
    }

    #[test]
    fn tipos_pelo_nome() {
        assert_eq!(TipoMo::de_nome("NG2ONT"), Some(TipoMo::NG2_ONT));
        assert_eq!(TipoMo::de_nome("outro"), None);
    }
}
