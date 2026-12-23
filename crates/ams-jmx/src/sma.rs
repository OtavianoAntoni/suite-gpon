//! Resposta de `SmaService.getSmaGroups` (`List<SmaGroupVO>`).
//!
//! Campos medidos no fio (SUID 1 nas duas classes; só lemos, então o SUID não precisa ser nosso):
//! `SmaGroupVO`: `m_id` (Long), `m_isUnicityCheck` (boolean), `m_name`, `m_smaAttributes`.
//! `SmaAttributeVO`: `m_id`, `m_attributeName`, `m_objectType` e outros que não usamos.

use crate::decodificar::decodificar;
use crate::grafo::{Grafo, Primitivo, Valor};
use crate::{protocolo, Resultado};

const CLASSE_GRUPO: &str = "com.alcatel.axs.app.sma.SmaGroupVO";

#[derive(Debug, PartialEq, Eq)]
pub struct SmaGroup {
    pub id: i64,
    pub nome: String,
    pub verifica_unicidade: bool,
    pub atributos: Vec<SmaAtributo>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SmaAtributo {
    pub id: i64,
    pub nome: String,
    pub tipo_objeto: String,
}

fn id(g: &Grafo, v: Valor) -> Resultado<i64> {
    match g.campo(v, "m_id") {
        Some(Valor::Caixa(Primitivo::Long(n))) => Ok(n),
        o => Err(protocolo(format!("m_id inesperado: {o:?}"))),
    }
}

fn texto(g: &Grafo, v: Valor, campo: &str) -> Resultado<String> {
    g.campo(v, campo)
        .and_then(|c| g.como_texto(c))
        .map(str::to_owned)
        .ok_or_else(|| protocolo(format!("campo {campo} ausente ou não é texto")))
}

/// Interpreta o corpo (river) da resposta.
pub fn grupos(corpo: &[u8]) -> Resultado<Vec<SmaGroup>> {
    let (g, raiz) = decodificar(corpo)?;
    let lista = g
        .itens(raiz)
        .ok_or_else(|| protocolo("a resposta não é uma lista"))?;
    lista
        .iter()
        .map(|&v| -> Resultado<SmaGroup> {
            if g.nome_da_classe(v) != Some(CLASSE_GRUPO) {
                return Err(protocolo("item da lista não é SmaGroupVO"));
            }
            let atributos: Vec<SmaAtributo> = g
                .campo(v, "m_smaAttributes")
                .and_then(|l| g.itens(l))
                .unwrap_or_default()
                .iter()
                .map(|&a| -> Resultado<SmaAtributo> {
                    Ok(SmaAtributo {
                        id: id(&g, a)?,
                        nome: texto(&g, a, "m_attributeName")?,
                        tipo_objeto: texto(&g, a, "m_objectType")?,
                    })
                })
                .collect::<Resultado<_>>()?;
            Ok(SmaGroup {
                id: id(&g, v)?,
                nome: texto(&g, v, "m_name")?,
                verifica_unicidade: g.campo(v, "m_isUnicityCheck")
                    == Some(Valor::Prim(Primitivo::Bool(true))),
                atributos,
            })
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use std::path::PathBuf;
    use std::rc::Rc;

    use super::*;
    use crate::grafo::{Campo, Classe, DescritorClasse, Objeto, Parte};
    use crate::river::{Codificador, ID_CC_ARRAY_LIST, VERSAO};

    fn classe_grupo() -> Rc<Classe> {
        let campo = |nome: &str, tipo: u8| Campo {
            nome: nome.into(),
            tipo: Rc::new(Classe::Basica(tipo)),
            nao_compartilhado: false,
        };
        Rc::new(Classe::Serializavel(DescritorClasse {
            nome: CLASSE_GRUPO.into(),
            suid: 1,
            tem_write_object: false,
            campos: vec![
                campo("m_id", 0x16),
                campo("m_isUnicityCheck", 0x20),
                campo("m_name", 0x16),
                campo("m_smaAttributes", 0x16),
            ],
            superclasse: Rc::new(Classe::Basica(0x16)),
        }))
    }

    #[test]
    fn grupos_sinteticos_vao_e_voltam() {
        let mut g = Grafo::default();
        let classe = classe_grupo();
        let itens: Vec<Valor> = [(7, "Grupo A"), (8, "Grupo B")]
            .into_iter()
            .map(|(n, nome)| {
                let nome = g.texto(nome);
                let atributos = g.inserir(Objeto::Colecao {
                    tipo: ID_CC_ARRAY_LIST,
                    itens: Vec::new(),
                });
                g.inserir(Objeto::Instancia {
                    classe: Rc::clone(&classe),
                    partes: vec![Parte {
                        campos: vec![
                            Valor::Caixa(Primitivo::Long(n)),
                            Valor::Prim(Primitivo::Bool(n == 8)),
                            nome,
                            atributos,
                        ],
                        proprios: Vec::new(),
                    }],
                })
            })
            .collect();
        let raiz = g.inserir(Objeto::Colecao {
            tipo: ID_CC_ARRAY_LIST,
            itens,
        });
        let mut c = Codificador::default();
        c.saida.push(VERSAO);
        c.objeto(&g, raiz).unwrap();

        // Começo idêntico ao medido no servidor: versão, lista de 2, objeto novo, classe nova.
        assert_eq!(&c.saida[..6], &[2, 0x53, 2, 0x5A, 0x04, 0x09]);
        let lidos = grupos(&c.saida).unwrap();
        assert_eq!(lidos.len(), 2);
        assert_eq!((lidos[0].id, lidos[0].nome.as_str()), (7, "Grupo A"));
        assert!(lidos[1].verifica_unicidade && !lidos[0].verifica_unicidade);
    }

    /// Só roda onde a captura existe (fica fora do repositório). Ver com `-- --nocapture`.
    #[test]
    fn golden_do_servidor() {
        let caminho = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../suite-gpon-evidence/ams-jmx-m2-golden/smaGroups.bin");
        let Ok(corpo) = std::fs::read(&caminho) else {
            eprintln!("golden ausente: teste não verificou nada");
            return;
        };
        let lidos = grupos(&corpo).unwrap();
        assert_eq!(lidos.len(), 5);
        for grupo in &lidos {
            println!(
                "{}, {} ({} atributos)",
                grupo.id,
                grupo.nome,
                grupo.atributos.len()
            );
        }
        assert!(lidos.iter().any(|g| g.id == 21 && !g.atributos.is_empty()));

        // Reescrever o que foi lido tem de dar os mesmos bytes do servidor.
        let (g, raiz) = decodificar(&corpo).unwrap();
        let mut c = Codificador::default();
        c.saida.push(VERSAO);
        c.objeto(&g, raiz).unwrap();
        assert_eq!(c.saida, corpo);
    }
}
