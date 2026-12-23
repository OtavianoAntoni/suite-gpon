//! `QueryService.findObjectsByType`: objetos de um NE cujo **nome** contém um trecho.
//!
//! Assinatura medida no `MBeanInfo`:
//! `findObjectsByType(MObjectId neMObjectId, MObjectType type, String namingSubstring,
//! boolean ignoreCase) -> List`. No cliente, a tela correspondente é a de "objetos por tipo"
//! (`gui.queries`: `ObjectsByTypeCriteriaPage` → `ObjectsByTypeQueryRunner`).
//!
//! **Não medido ao vivo:** qual texto o servidor compara (o nome do objeto na árvore ou também a
//! descrição da ONT) e o formato de cada item da resposta. Por isso a leitura é genérica e devolve a
//! árvore do que não for um `MObjectId` puro.
//!
//! É busca por trecho: custo no servidor desconhecido (R1). Um NE e um tipo por chamada.
//!
//! **Aberto (medido em 23/12/2026):** com `/elementNr=<N>` como NE, o servidor responde
//! `NullPointerException` em `NeListMOUtil.getNeId`, chamado por `findObjectsByType`: ele não
//! resolve o NE a partir do `MObjectId` enviado. Não se sabe se o número ou a forma está errada.

use crate::argumentos::{self, TipoMo, CLASSE_MOID};
use crate::decodificar::decodificar;
use crate::grafo::{Grafo, Primitivo, Valor};
use crate::moid::{self, Moid};
use crate::{jmx, protocolo, Resultado};

pub const OBJETO: &str = crate::busca::OBJETO_GUI;
pub const OPERACAO: &str = "findObjectsByType";
const ASSINATURA: [&str; 4] = [
    "com.alcatel.axs.management.naming.MObjectId",
    "com.alcatel.axs.management.MObjectType",
    "java.lang.String",
    "boolean",
];

/// Ao menos 3 letras/dígitos e nada de curinga: trecho vazio listaria o NE inteiro.
fn validar(trecho: &str) -> Resultado<()> {
    let letras = trecho.chars().filter(|c| c.is_alphanumeric()).count();
    let curinga = trecho
        .chars()
        .any(|c| matches!(c, '*' | '%' | '?') || c.is_control());
    if letras >= 3 && trecho.chars().count() <= 64 && !curinga {
        Ok(())
    } else {
        Err(protocolo(
            "trecho inválido: 3 a 64 caracteres, ao menos 3 letras/dígitos, sem curinga",
        ))
    }
}

/// Mensagem `invoke` completa. `element_nr` é o id interno do NE no AMS.
pub fn mensagem(
    element_nr: u32,
    tipo: TipoMo,
    trecho: &str,
    ignorar_caixa: bool,
    correlacao: u32,
) -> Resultado<Vec<u8>> {
    validar(trecho)?;
    let mut g = Grafo::default();
    let numero = element_nr.to_string();
    let ne = argumentos::mobject_id(&mut g, &[("elementNr", numero.as_str())]);
    let tipo = argumentos::tipo_mo(&mut g, tipo);
    let trecho = g.texto(trecho);
    let caixa = Valor::Caixa(Primitivo::Bool(ignorar_caixa));
    jmx::invocar_com_argumentos(
        correlacao,
        &mut g,
        OBJETO,
        OPERACAO,
        &[ne, tipo, trecho, caixa],
        &ASSINATURA,
    )
}

#[derive(Debug)]
pub struct Achado {
    /// `None` quando o item não traz um `MObjectId` reconhecível (ou traz mais de um).
    pub moid: Option<Moid>,
    /// Árvore do item, quando ele não é um `MObjectId` puro e reconhecido.
    pub detalhe: Option<String>,
}

/// Interpreta a resposta de sucesso (`List`).
pub fn achados(corpo: &[u8]) -> Resultado<Vec<Achado>> {
    let (g, raiz) = decodificar(corpo)?;
    let lista = g
        .itens(raiz)
        .ok_or_else(|| protocolo("a resposta não é uma lista"))?;
    Ok(lista
        .iter()
        .map(|&item| {
            let moid = moid::ler(&g, item);
            let puro = moid.is_some() && g.nome_da_classe(item) == Some(CLASSE_MOID);
            Achado {
                detalhe: (!puro).then(|| g.descrever(item)),
                moid,
            }
        })
        .collect())
}

#[cfg(test)]
mod testes {
    use std::path::PathBuf;

    use super::*;
    use crate::grafo::Objeto;
    use crate::river::{Codificador, ID_CC_ARRAY_LIST, VERSAO};

    /// Precisa ser igual à constante do `OraculoRiver.java`.
    const MARCADOR_ALIAS: &str = "AMSJMXMOLDEALIAS";

    fn contem(palheiro: &[u8], agulha: &[u8]) -> bool {
        palheiro.windows(agulha.len()).any(|j| j == agulha)
    }

    fn utf(t: &str) -> Vec<u8> {
        let mut v = (t.len() as u32).to_be_bytes().to_vec();
        v.extend_from_slice(t.as_bytes());
        v
    }

    #[test]
    fn invoke_com_ne_tipo_trecho_e_caixa() {
        let m = mensagem(9, TipoMo::ONT, "teste", true, 2).unwrap();
        assert_eq!(&m[..8], &[0x0C, 0, 0, 0, 2, 0x06, 0x02, 0x04]);
        assert!(contem(&m, &utf(OPERACAO)));
        assert!(contem(&m, &utf(CLASSE_MOID)));
        // quatro parâmetros.
        assert!(contem(&m, &[0x05, 0, 0, 0, 4, 0x04]));
        // trecho (sem mudar a caixa), `true` e a assinatura.
        let mut fim = vec![0x3E, 5];
        fim.extend_from_slice(b"teste");
        fim.extend_from_slice(&[0x50, 0x09, 0, 0, 0, 4]);
        for tipo in ASSINATURA {
            fim.extend_from_slice(&utf(tipo));
        }
        assert!(m.ends_with(&fim));
    }

    #[test]
    fn recusa_trecho_curto_ou_com_curinga() {
        for trecho in ["", "ab", "___", "abc*", "ab%c", "a b"] {
            assert!(mensagem(9, TipoMo::ONT, trecho, true, 2).is_err(), "{trecho}");
        }
    }

    #[test]
    fn le_lista_de_ids_e_mostra_o_que_nao_for() {
        let mut g = Grafo::default();
        let id = argumentos::mobject_id(&mut g, &[("elementNr", "9"), ("ontNr", "4")]);
        let outro = g.texto("?");
        let raiz = g.inserir(Objeto::Colecao {
            tipo: ID_CC_ARRAY_LIST,
            itens: vec![id, outro],
        });
        let mut c = Codificador::default();
        c.saida.push(VERSAO);
        c.objeto(&g, raiz).unwrap();

        let lidos = achados(&c.saida).unwrap();
        assert_eq!(lidos.len(), 2);
        assert_eq!(lidos[0].moid.as_ref().unwrap().texto, "/elementNr=9/ontNr=4");
        assert!(lidos[0].detalhe.is_none());
        assert!(lidos[1].moid.is_none() && lidos[1].detalhe.is_some());
    }

    fn evidencia(arquivo: &str) -> Option<Vec<u8>> {
        let pasta = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../suite-gpon-evidence/ams-jmx-m2-golden");
        std::fs::read(pasta.join(arquivo)).ok()
    }

    /// Byte a byte contra o river do cliente. Só roda depois que o `OraculoRiver`, chamado com um
    /// `MObjectId` de NE, gerar os arquivos.
    #[test]
    fn oraculo_do_find_objects_by_type() {
        let (Some(invoke), Some(moids)) = (
            evidencia("findObjectsByType-invoke.bin"),
            evidencia("moid-lista.txt"),
        ) else {
            eprintln!("oráculo do findObjectsByType ausente: teste não verificou nada");
            return;
        };
        let moids = String::from_utf8(moids).unwrap();
        let primeiro = moids.lines().next().unwrap();
        let element_nr = primeiro.strip_prefix("/elementNr=").unwrap().parse().unwrap();
        let nosso = mensagem(element_nr, TipoMo::ONT, MARCADOR_ALIAS, true, 2).unwrap();
        assert_eq!(&nosso[6..], &invoke[..]);
    }
}
