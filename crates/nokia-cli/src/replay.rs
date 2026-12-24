//! `ReplaySessao` — o canal CLI de A (Nokia 7360) sem rede: responde a partir das fixtures.
//!
//! É o par CLI de `gpon_tl1::replay` (SPEC §7.3 (a)), mas encaixado um nível abaixo: implementa
//! [`SessaoCli`], o mesmo ponto onde entra o telnet 23. Assim o `CliTransport` e o `AdaptadorA`
//! rodam inteiros (montagem do comando, parse e mapeamento de erro), e só o socket é trocado.
//!
//! Regras:
//! - o gate R1 ([`comando_permitido`]) vale igual ao da sessão real;
//! - o comando casa por **igualdade exata**. Por prefixo, a fixture de uma PON/ONT responderia por
//!   qualquer outra, e o adaptador rotularia o dado com o alvo pedido (dado inventado);
//! - o texto devolvido é o da fixture, passado só por [`limpar`] (tira `\r`/IAC, como no socket);
//! - comando sem fixture é erro, não resposta vazia.

use crate::sessao::{comando_permitido, limpar, ErroCli, SessaoCli};
use std::sync::{Arc, Mutex};

/// Comando exato → fixture de `crates/nokia-cli/fixtures/` (ver a tabela no fim do arquivo).
pub const FIXTURES_7360: &[(&str, &str)] = &[
    ("show equipment slot", include_str!("../fixtures/slots.txt")),
    (
        "show equipment ont status pon 1/1/1/1 xml",
        include_str!("../fixtures/ont_status_pon.xml"),
    ),
    ("show equipment ont optics 1/1/1/1/5 xml", include_str!("../fixtures/optics.xml")),
    (
        "info configure qos profiles bandwidth flat",
        include_str!("../fixtures/qos_bandwidth.txt"),
    ),
    ("info configure qos profiles shaper flat", include_str!("../fixtures/qos_shaper.txt")),
    (
        "show equipment ont index sn:ALCL:0000AAAA",
        include_str!("../fixtures/ont_index_sn.txt"),
    ),
    (
        "show equipment ont operational-data 1/1/1/1/9",
        include_str!("../fixtures/ont_operational_data.txt"),
    ),
    (
        "show equipment ont interface 1/1/1/1/9 detail",
        include_str!("../fixtures/ont_interface_detail.txt"),
    ),
    (
        "info configure equipment ont interface 1/1/1/1/9 flat",
        include_str!("../fixtures/ont_info_flat.txt"),
    ),
    (
        "show equipment ont tc-layer ont-side current-interval 1/1/1/1/9",
        include_str!("../fixtures/tc_current_interval.txt"),
    ),
];

pub struct ReplaySessao {
    gravacoes: Vec<(String, String)>,
    pedidos: Arc<Mutex<Vec<String>>>,
}

impl ReplaySessao {
    /// `gravacoes` = pares (comando exato, texto que o NE devolveu).
    pub fn nova(gravacoes: &[(&str, &str)]) -> Self {
        Self {
            gravacoes: gravacoes.iter().map(|(c, t)| (c.to_string(), t.to_string())).collect(),
            pedidos: Arc::default(),
        }
    }

    /// O replay com todas as fixtures do 7360 ([`FIXTURES_7360`]).
    pub fn nokia_7360() -> Self {
        Self::nova(FIXTURES_7360)
    }

    /// O que teria ido ao socket. Pegue antes de entregar a sessão ao transporte.
    pub fn pedidos(&self) -> Arc<Mutex<Vec<String>>> {
        Arc::clone(&self.pedidos)
    }
}

impl SessaoCli for ReplaySessao {
    fn executar(&mut self, comando: &str) -> Result<String, ErroCli> {
        comando_permitido(comando)?;
        self.pedidos
            .lock()
            .map_err(|_| ErroCli("replay: registro de pedidos envenenado".into()))?
            .push(comando.to_string());
        self.gravacoes
            .iter()
            .find(|(c, _)| c == comando)
            .map(|(_, texto)| limpar(texto.as_bytes()))
            .ok_or_else(|| ErroCli(format!("replay sem evidência para o comando: {comando}")))
    }
}

// Comandos cobertos × fixtures (`FIXTURES_7360`) × operação canônica que os usa:
//
// | comando                                          | fixture                   | operação |
// |--------------------------------------------------|---------------------------|----------|
// | show equipment slot                              | slots.txt                 | get_olt_info, list_pon_ports |
// | show equipment ont status pon 1/1/1/1 xml        | ont_status_pon.xml        | list_onus, find_onu_by_sn (2º passo) |
// | show equipment ont optics 1/1/1/1/5 xml          | optics.xml                | get_onu_optical |
// | info configure qos profiles bandwidth flat       | qos_bandwidth.txt         | list_profiles, get_profile (bandwidth) |
// | info configure qos profiles shaper flat          | qos_shaper.txt            | list_profiles, get_profile (line) |
// | show equipment ont index sn:ALCL:0000AAAA        | ont_index_sn.txt          | find_onu_by_sn (1º passo) |
// | show equipment ont operational-data 1/1/1/1/9    | ont_operational_data.txt  | dados operacionais (id get_onu) |
// | show equipment ont interface 1/1/1/1/9 detail    | ont_interface_detail.txt  | dados operacionais (ficha) |
// | info configure equipment ont interface … 9 flat  | ont_info_flat.txt         | dados operacionais (ficha) |
// | show equipment ont tc-layer ont-side … 1/1/1/1/9 | tc_current_interval.txt   | get_performance |
//
// Sem comando CLI: list_sources e list_olts saem do cadastro; get_onu e list_alarms vão pelo TL1.
// Atenção: `ont_index_sn.txt` é sintética e não bate com a listagem da PON (lá a ONT 9 tem o
// serial ALCL:00000009, não ALCL:0000AAAA). O replay não concilia as duas.
