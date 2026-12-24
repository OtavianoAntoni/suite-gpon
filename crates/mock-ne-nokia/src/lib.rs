//! `mock-ne-nokia` — o "NE" das Fases 0 e 1, agora dirigido por **fixtures por perfil**.
//!
//! Decisão P4 (§0.2) + decisão do piloto A: o mock tem **três perfis** — nokia-7360 (piloto A) e as
//! duas famílias Huawei (MA5800/MA5600T, módulo C) — e o perfil entra como **parâmetro**, não como
//! `cfg!`. O que muda entre perfis é (a) os números do equipamento e (b) o **dicionário** de
//! comandos; o transporte e o contrato canônico são os mesmos.
//!
//! O transporte continua sendo o [`InMemoryTransport`] do crate `gpon-transport`: as fixtures são
//! a *carga* dele. Trocar fixture por rede, na Fase 2, não toca em quem consome o contrato.

use gpon_domain::ops::Module;
use gpon_transport::testing::InMemoryTransport;
use gpon_transport::{
    result::{FichaOnu, OperationalData, PerformanceOnu},Alarm, Olt, OltId, Onu, OnuEstado, OnuId, OpticaOnu, PonPort,
    PonRef, Profile, ProfileKind,
    Severidade, Source, SourceId, Tecnologia,
};
use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

/// Perfis de fixture disponíveis (P4: duas famílias Huawei + o piloto A).
pub const PERFIS: [&str; 3] = ["nokia-7360", "ma5800", "ma5600t"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeloNe {
    /// Piloto A — 7360 ISAM FX (fixture montada com dado real de campo, anonimizado).
    Nokia7360,
    Ma5800,
    Ma5600t,
}

impl ModeloNe {
    /// Converte o argumento de linha de comando (`--model ma5800`).
    pub fn do_arg(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "nokia-7360" | "nokia" => Ok(Self::Nokia7360),
            "ma5800" => Ok(Self::Ma5800),
            "ma5600t" => Ok(Self::Ma5600t),
            outro => Err(format!(
                "perfil desconhecido: {outro:?} (aceitos: {})",
                PERFIS.join(", ")
            )),
        }
    }

    pub fn perfil(self) -> &'static str {
        match self {
            Self::Nokia7360 => "nokia-7360",
            Self::Ma5800 => "ma5800",
            Self::Ma5600t => "ma5600t",
        }
    }

    /// Módulo (A/B/C/D) que este perfil representa. O módulo entra no transporte — é o que
    /// vira a badge "via {módulo}" e o que a Fase 1 usa como piloto.
    pub fn modulo(self) -> Module {
        match self {
            Self::Nokia7360 => Module::A,
            Self::Ma5800 | Self::Ma5600t => Module::C,
        }
    }

    pub fn todos() -> [ModeloNe; 3] {
        [Self::Nokia7360, Self::Ma5800, Self::Ma5600t]
    }
}

impl fmt::Display for ModeloNe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.perfil())
    }
}

/// Erro de fixture com **arquivo e linha** — fixture errada tem de ser diagnosticável.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroFixture {
    pub arquivo: String,
    pub linha: usize,
    pub motivo: String,
}

impl fmt::Display for ErroFixture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.arquivo, self.linha, self.motivo)
    }
}

impl std::error::Error for ErroFixture {}

/// Uma fixture carregada: o transporte pronto + o catálogo MML do perfil.
#[derive(Debug)]
pub struct Fixture {
    pub modelo: ModeloNe,
    pub transporte: InMemoryTransport,
    /// operação canônica → comando MML **desta família** (dicionário do perfil).
    pub catalogo_mml: BTreeMap<String, String>,
}

fn dir_fixture(modelo: ModeloNe) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(modelo.perfil())
}

fn ler_linhas(caminho: &PathBuf) -> Result<Vec<(usize, String)>, ErroFixture> {
    let texto = std::fs::read_to_string(caminho).map_err(|e| ErroFixture {
        arquivo: caminho.display().to_string(),
        linha: 0,
        motivo: format!("não foi possível ler: {e}"),
    })?;
    Ok(linhas_de(&texto))
}

/// Linhas úteis com o número real da linha (comentário e linha vazia não contam como conteúdo,
/// mas também não deslocam a numeração — o erro tem de apontar para o que o humano vê no arquivo).
fn linhas_de(texto: &str) -> Vec<(usize, String)> {
    texto
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim().to_string()))
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

const DADOS_MA5800: &str = include_str!("../fixtures/ma5800/dados.txt");
const CATALOGO_MA5800: &str = include_str!("../fixtures/ma5800/catalogo_mml.txt");
const DADOS_MA5600T: &str = include_str!("../fixtures/ma5600t/dados.txt");
const CATALOGO_MA5600T: &str = include_str!("../fixtures/ma5600t/catalogo_mml.txt");
const DADOS_NOKIA: &str = include_str!("../fixtures/nokia-7360/dados.txt");
const CATALOGO_NOKIA: &str = include_str!("../fixtures/nokia-7360/catalogo_mml.txt");

fn textos_embutidos(modelo: ModeloNe) -> (&'static str, &'static str) {
    match modelo {
        ModeloNe::Nokia7360 => (DADOS_NOKIA, CATALOGO_NOKIA),
        ModeloNe::Ma5800 => (DADOS_MA5800, CATALOGO_MA5800),
        ModeloNe::Ma5600t => (DADOS_MA5600T, CATALOGO_MA5600T),
    }
}

/// `olt|id=x|modelo=y` → ("olt", [("id","x"), ("modelo","y")])
fn separar(linha: &str) -> (&str, Vec<(&str, &str)>) {
    let mut partes = linha.split('|');
    let tipo = partes.next().unwrap_or("").trim();
    let campos = partes
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect();
    (tipo, campos)
}

fn campo<'a>(campos: &'a [(&'a str, &'a str)], chave: &str) -> Option<&'a str> {
    campos.iter().find(|(k, _)| *k == chave).map(|(_, v)| *v)
}

fn exigir<'a>(
    campos: &'a [(&'a str, &'a str)],
    chave: &str,
    arquivo: &str,
    linha: usize,
) -> Result<&'a str, ErroFixture> {
    campo(campos, chave).ok_or_else(|| ErroFixture {
        arquivo: arquivo.to_string(),
        linha,
        motivo: format!("campo obrigatório ausente: {chave}"),
    })
}

fn num<T: std::str::FromStr>(
    campos: &[(&str, &str)],
    chave: &str,
    arquivo: &str,
    linha: usize,
) -> Result<Option<T>, ErroFixture> {
    match campo(campos, chave) {
        None | Some("") => Ok(None),
        Some(v) => v.parse::<T>().map(Some).map_err(|_| ErroFixture {
            arquivo: arquivo.to_string(),
            linha,
            motivo: format!("campo {chave} não é número: {v:?}"),
        }),
    }
}

fn tecnologia(s: &str) -> Result<Tecnologia, String> {
    match s.to_ascii_lowercase().as_str() {
        "gpon" => Ok(Tecnologia::Gpon),
        "epon" => Ok(Tecnologia::Epon),
        "xgs" | "xgs-pon" => Ok(Tecnologia::XgsPon),
        "" => Ok(Tecnologia::Desconhecida),
        outro => Err(format!("tecnologia desconhecida: {outro}")),
    }
}

fn estado(s: &str) -> Result<OnuEstado, String> {
    match s.to_ascii_lowercase().as_str() {
        "online" => Ok(OnuEstado::Online),
        "offline" => Ok(OnuEstado::Offline),
        "los" => Ok(OnuEstado::Los),
        "" => Ok(OnuEstado::Desconhecido),
        outro => Err(format!("estado desconhecido: {outro}")),
    }
}

fn severidade(s: &str) -> Result<Severidade, String> {
    match s.to_ascii_lowercase().as_str() {
        "critical" | "critica" => Ok(Severidade::Critica),
        "major" | "maior" => Ok(Severidade::Maior),
        "minor" | "menor" => Ok(Severidade::Menor),
        "warning" | "aviso" => Ok(Severidade::Aviso),
        "info" => Ok(Severidade::Info),
        outro => Err(format!("severidade desconhecida: {outro}")),
    }
}

fn tipo_perfil(s: &str) -> Result<ProfileKind, String> {
    match s.to_ascii_lowercase().as_str() {
        "line" => Ok(ProfileKind::Line),
        "dba" => Ok(ProfileKind::Dba),
        "bandwidth" => Ok(ProfileKind::Bandwidth),
        "qinq" => Ok(ProfileKind::QinQ),
        "vlan" => Ok(ProfileKind::Vlan),
        "voip" => Ok(ProfileKind::Voip),
        "onu_type" => Ok(ProfileKind::OnuType),
        "capability_set" => Ok(ProfileKind::CapabilitySet),
        outro => Err(format!("tipo de perfil desconhecido: {outro}")),
    }
}

impl Fixture {
    /// Carrega `fixtures/<perfil>/dados.txt` + `catalogo_mml.txt`.
    pub fn carregar(modelo: ModeloNe) -> Result<Self, ErroFixture> {
        Self::carregar_de(&dir_fixture(modelo), modelo)
    }

    /// Carrega de um diretório arbitrário. Existe para testar **fixture inválida** sem tocar nas
    /// fixtures reais — o erro tem de ser diagnosticável (arquivo + linha), não silencioso.
    pub fn carregar_de(
        dir: &std::path::Path,
        modelo: ModeloNe,
    ) -> Result<Self, ErroFixture> {
        let dados = dir.join("dados.txt");
        let nome_arq = dados.display().to_string();
        let linhas = ler_linhas(&dados)?;
        let catalogo_mml = Self::carregar_catalogo(dir)?;
        Self::montar(modelo, linhas, catalogo_mml, nome_arq)
    }

    /// Carrega das fixtures **embutidas no binário** (`include_str!`).
    ///
    /// Existe porque `env!("CARGO_MANIFEST_DIR")` é um caminho da máquina de build: um `.exe`
    /// empacotado não acharia `fixtures/` no disco do cliente. Com os textos embutidos, o app é
    /// autossuficiente — e continua pequeno (as fixtures somam poucos KB).
    pub fn carregar_embutido(modelo: ModeloNe) -> Result<Self, ErroFixture> {
        let (dados, catalogo) = textos_embutidos(modelo);
        let nome_arq = format!("<embutido:{}/dados.txt>", modelo.perfil());
        let mut mapa = BTreeMap::new();
        for (n, linha) in linhas_de(catalogo) {
            let (op, cmd) = linha.split_once('=').ok_or_else(|| ErroFixture {
                arquivo: format!("<embutido:{}/catalogo_mml.txt>", modelo.perfil()),
                linha: n,
                motivo: "esperado <operacao>=<comando>".to_string(),
            })?;
            mapa.insert(op.trim().to_string(), cmd.trim().to_string());
        }
        Self::montar(modelo, linhas_de(dados), mapa, nome_arq)
    }

    /// Núcleo do loader, já sobre texto: usado pelo disco (`carregar_de`) e pelo embutido.
    fn montar(
        modelo: ModeloNe,
        linhas: Vec<(usize, String)>,
        catalogo_mml: BTreeMap<String, String>,
        nome_arq: String,
    ) -> Result<Self, ErroFixture> {
        // O módulo segue o perfil: nokia-7360 é o piloto A; MA5800/MA5600T são o mock do módulo C.
        let mut t = InMemoryTransport::new(modelo.modulo());

        for (n, linha) in linhas {
            let (tipo, c) = separar(&linha);
            let erro = |m: String| ErroFixture { arquivo: nome_arq.clone(), linha: n, motivo: m };

            match tipo {
                "fonte" => t.fontes.push(Source {
                    id: SourceId::novo(exigir(&c, "id", &nome_arq, n)?),
                    rotulo: exigir(&c, "rotulo", &nome_arq, n)?.to_string(),
                    host: exigir(&c, "host", &nome_arq, n)?.to_string(),
                    protocolo: exigir(&c, "protocolo", &nome_arq, n)?.to_string(),
                    credencial_ref: exigir(&c, "credencial_ref", &nome_arq, n)?.to_string(),
                }),

                "olt" => t.olts.push(Olt {
                    id: OltId::novo(exigir(&c, "id", &nome_arq, n)?),
                    fonte: SourceId::novo(exigir(&c, "fonte", &nome_arq, n)?),
                    vendor: exigir(&c, "vendor", &nome_arq, n)?.to_string(),
                    modelo: exigir(&c, "modelo", &nome_arq, n)?.to_string(),
                    serial: campo(&c, "serial").unwrap_or("").to_string(),
                    ip: exigir(&c, "ip", &nome_arq, n)?.to_string(),
                    sw_version: exigir(&c, "sw", &nome_arq, n)?.to_string(),
                    uptime_s: num(&c, "uptime", &nome_arq, n)?.unwrap_or(0),
                    slots: num(&c, "slots", &nome_arq, n)?.unwrap_or(0),
                    temperatura_c: num(&c, "temp", &nome_arq, n)?,
                }),

                "pon" => {
                    let rack: u8 = num(&c, "rack", &nome_arq, n)?.unwrap_or(1);
                    let subrack: u8 = num(&c, "subrack", &nome_arq, n)?.unwrap_or(1);
                    let slot: u8 = num(&c, "slot", &nome_arq, n)?.unwrap_or(0);
                    let porta: u8 = num(&c, "porta", &nome_arq, n)?.unwrap_or(0);
                    t.pons.push(PonPort {
                        olt: OltId::novo(exigir(&c, "olt", &nome_arq, n)?),
                        pon: PonRef::new(rack, subrack, slot, porta),
                        tecnologia: tecnologia(campo(&c, "tech").unwrap_or("")).map_err(erro)?,
                        admin_up: campo(&c, "up").unwrap_or("1") == "1",
                        split_ratio: num(&c, "split", &nome_arq, n)?.unwrap_or(0),
                        onus: num(&c, "onus", &nome_arq, n)?.unwrap_or(0),
                    });
                }

                "onu" => {
                    let rack: u8 = num(&c, "rack", &nome_arq, n)?.unwrap_or(1);
                    let subrack: u8 = num(&c, "subrack", &nome_arq, n)?.unwrap_or(1);
                    let slot: u8 = num(&c, "slot", &nome_arq, n)?.unwrap_or(0);
                    let porta: u8 = num(&c, "porta", &nome_arq, n)?.unwrap_or(0);
                    t.onus.push(Onu {
                        id: OnuId::novo(exigir(&c, "id", &nome_arq, n)?),
                        olt: OltId::novo(exigir(&c, "olt", &nome_arq, n)?),
                        pon: PonRef::new(rack, subrack, slot, porta),
                        sn: exigir(&c, "sn", &nome_arq, n)?.to_string(),
                        mac: campo(&c, "mac").filter(|s| !s.is_empty()).map(str::to_string),
                        modelo_hw: campo(&c, "hw").unwrap_or("").to_string(),
                        modelo_sw: campo(&c, "sw").unwrap_or("").to_string(),
                        vendor: campo(&c, "vendor").unwrap_or("").to_string(),
                        nome: campo(&c, "nome").unwrap_or("").to_string(),
                        descricao: campo(&c, "desc").unwrap_or("").to_string(),
                        estado: estado(campo(&c, "estado").unwrap_or("")).map_err(erro)?,
                        distancia_m: num(&c, "dist", &nome_arq, n)?,
                        // Três fatos distintos do NE: queda, retorno e motivo. Vazio = "não informa",
                        // nunca "agora" (a análise depende disso para não inventar massiva).
                        ultima_queda: campo(&c, "queda").filter(|s| !s.is_empty()).map(str::to_string),
                        ultimo_up: campo(&c, "up").filter(|s| !s.is_empty()).map(str::to_string),
                        motivo_queda: campo(&c, "motivo").filter(|s| !s.is_empty()).map(str::to_string),
                    });
                }

                "perfil" => t.perfis.push(Profile {
                    nome: exigir(&c, "nome", &nome_arq, n)?.to_string(),
                    kind: tipo_perfil(exigir(&c, "kind", &nome_arq, n)?).map_err(erro)?,
                    versao: campo(&c, "versao").unwrap_or("").to_string(),
                }),

                "alarme" => t.alarmes.push(Alarm {
                    id: exigir(&c, "id", &nome_arq, n)?.to_string(),
                    severidade: severidade(exigir(&c, "sev", &nome_arq, n)?).map_err(erro)?,
                    ne: OltId::novo(exigir(&c, "olt", &nome_arq, n)?),
                    objeto: campo(&c, "objeto").unwrap_or("").to_string(),
                    tipo: exigir(&c, "tipo", &nome_arq, n)?.to_string(),
                    primeira: campo(&c, "primeira").unwrap_or("").to_string(),
                    ultima: campo(&c, "ultima").unwrap_or("").to_string(),
                    ack: campo(&c, "ack").unwrap_or("0") == "1",
                }),

                "optica" => {
                    let onu = OnuId::novo(exigir(&c, "onu", &nome_arq, n)?);
                    let o = OpticaOnu {
                        ont_idx: exigir(&c, "ont_idx", &nome_arq, n)?.to_string(),
                        rx_dbm: num(&c, "rx", &nome_arq, n)?,
                        tx_dbm: num(&c, "tx", &nome_arq, n)?,
                        temperatura_c: num(&c, "temp", &nome_arq, n)?,
                        tensao_v: num(&c, "volt", &nome_arq, n)?,
                        laser_bias: num(&c, "bias", &nome_arq, n)?,
                        olt_rx_dbm: num(&c, "olt_rx", &nome_arq, n)?,
                    };
                    t.opticas.push((onu, o));
                }

                "operacional" => {
                    let onu = OnuId::novo(exigir(&c, "onu", &nome_arq, n)?);
                    let sim = |chave: &str| match exigir(&c, chave, &nome_arq, n)? {
                        "yes" => Ok(true),
                        "no" => Ok(false),
                        v => Err(erro(format!("campo {chave} não é yes/no: {v:?}"))),
                    };
                    let texto =
                        |chave| campo(&c, chave).filter(|s| !s.is_empty()).map(str::to_string);
                    let d = OperationalData {
                        loss_of_signal: sim("los")?,
                        loss_of_ack: sim("ack")?,
                        loss_of_gem: sim("gem")?,
                        ont_disabled: sim("disabled")?,
                        ont_inactive: sim("inactive")?,
                        dying_gasp: sim("gasp")?,
                        distance: texto("distancia"),
                        tod_sync: sim("tod")?,
                        last_restart_reason: texto("restart"),
                        down_reason: texto("down"),
                        ficha: FichaOnu {
                            vendor_id: texto("vendor_id"),
                            equip_id: texto("equip_id"),
                            eqpt_ver_num: texto("eqpt_ver_num"),
                            sw_ver_act: texto("sw_ver_act"),
                            sw_ver_psv: texto("sw_ver_psv"),
                            num_tconts: texto("num_tconts"),
                            num_trf_sched: texto("num_trf_sched"),
                            num_prio_queues: texto("num_prio_queues"),
                            act_ont_type: texto("act_ont_type"),
                            actual_us_rate: texto("actual_us_rate"),
                            template_name: texto("template_name"),
                            cfgfile1_ver_act: texto("cfgfile1_ver_act"),
                            cfgfile1_ver_psv: texto("cfgfile1_ver_psv"),
                            cfgfile2_ver_act: texto("cfgfile2_ver_act"),
                            cfgfile2_ver_psv: texto("cfgfile2_ver_psv"),
                            oper_spec_ver: texto("oper_spec_ver"),
                            sn_bundle_status: texto("sn_bundle_status"),
                            act_txpower_ctrl: texto("act_txpower_ctrl"),
                            auto_prov_status: texto("auto_prov_status"),
                            admin_state: texto("admin_state"),
                            planned_us_rate: texto("planned_us_rate"),
                            subsloc_id: texto("subsloc_id"),
                            fec_up: texto("fec_up"),
                            sw_ver_pland: texto("sw_ver_pland"),
                            sw_dnload_version: texto("sw_dnload_version"),
                            plnd_var: texto("plnd_var"),
                            voip_allowed: texto("voip_allowed"),
                        },
                        aviso_ficha: None,
                    };
                    t.operacionais.push((onu, d));
                }

                "desempenho" => {
                    let onu = OnuId::novo(exigir(&c, "onu", &nome_arq, n)?);
                    // ausente ou vazio = o NE não informou
                    let conta = |chave: &str| match campo(&c, chave).filter(|s| !s.is_empty()) {
                        None => Ok(None),
                        Some(v) => v
                            .parse::<u64>()
                            .map(Some)
                            .map_err(|_| erro(format!("campo {chave} não é número: {v:?}"))),
                    };
                    let p = PerformanceOnu {
                        ont_idx: exigir(&c, "ont_idx", &nome_arq, n)?.to_string(),
                        intervalo: "current-interval",
                        lost_frags_down: conta("lost_down")?,
                        lost_frags_up: conta("lost_up")?,
                        receive_frags: conta("rx_frags")?,
                        transmit_frags: conta("tx_frags")?,
                        receive_blocks: conta("rx_blocks")?,
                        transmit_blocks: conta("tx_blocks")?,
                        bad_headers: conta("bad_headers")?,
                    };
                    t.desempenhos.push((onu, p));
                }

                outro => {
                    return Err(erro(format!(
                        "tipo de registro desconhecido: {outro:?} (esperado fonte|olt|pon|onu|perfil|alarme|optica|operacional|desempenho)"
                    )))
                }
            }
        }

        Ok(Self { modelo, transporte: t, catalogo_mml })
    }

    fn carregar_catalogo(
        dir: &std::path::Path,
    ) -> Result<BTreeMap<String, String>, ErroFixture> {
        let caminho = dir.join("catalogo_mml.txt");
        let nome = caminho.display().to_string();
        let mut mapa = BTreeMap::new();
        for (n, linha) in ler_linhas(&caminho)? {
            let (op, cmd) = linha.split_once('=').ok_or_else(|| ErroFixture {
                arquivo: nome.clone(),
                linha: n,
                motivo: "esperado <operacao>=<comando>".to_string(),
            })?;
            mapa.insert(op.trim().to_string(), cmd.trim().to_string());
        }
        Ok(mapa)
    }

    /// Comando MML do perfil para uma operação canônica (o que muda entre famílias).
    pub fn comando_mml(&self, operacao_canonica: &str) -> Option<&str> {
        self.catalogo_mml.get(operacao_canonica).map(|s| s.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_dois_perfis_carregam() {
        for m in ModeloNe::todos() {
            let f = Fixture::carregar(m).unwrap_or_else(|e| panic!("perfil {m}: {e}"));
            assert!(!f.transporte.olts.is_empty(), "perfil {m} sem OLT");
            assert!(!f.transporte.onus.is_empty(), "perfil {m} sem ONU");
            assert_eq!(f.modelo, m);
        }
    }

    #[test]
    fn args_do_binario_sao_estritos() {
        assert_eq!(ModeloNe::do_arg("ma5800"), Ok(ModeloNe::Ma5800));
        assert_eq!(ModeloNe::do_arg("MA5600T"), Ok(ModeloNe::Ma5600t));
        assert!(ModeloNe::do_arg("ma9999").is_err());
    }

    #[test]
    fn erro_de_fixture_diz_arquivo_e_linha() {
        let e = ErroFixture { arquivo: "x.txt".into(), linha: 7, motivo: "campo ausente".into() };
        let texto = e.to_string();
        assert!(texto.contains("x.txt:7"), "mensagem sem localização: {texto}");
    }

    #[test]
    fn catalogo_cobre_as_16_operacoes_da_fase_1() {
        for m in ModeloNe::todos() {
            let f = Fixture::carregar(m).unwrap();
            let esperado: Vec<&str> = gpon_domain::phase1::PHASE1_READS
                .iter()
                .chain(gpon_domain::phase1::PHASE1_WRITES.iter())
                .copied()
                .collect();
            for op in esperado {
                assert!(
                    f.comando_mml(op).is_some(),
                    "perfil {m}: catálogo MML sem a operação `{op}`"
                );
            }
        }
    }

    /// Terceira lacuna do 3a: **fixture inválida**. O erro tem de dizer onde, e o loader não pode
    /// "engolir" uma linha que não entende.
    #[test]
    fn fixture_com_linha_invalida_aponta_arquivo_e_linha() {
        let dir = std::env::temp_dir().join(format!("mock-ne-huawei-ruim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("dados.txt"),
            "fonte|id=lab-1|rotulo=lab|host=10.0.0.10|protocolo=ssh|credencial_ref=cofre://lab-1\n\
             registro_que_nao_existe|id=1\n",
        )
        .unwrap();
        std::fs::write(dir.join("catalogo_mml.txt"), "list_sources=display device\n").unwrap();

        let e = Fixture::carregar_de(&dir, ModeloNe::Ma5800)
            .expect_err("linha desconhecida tem de falhar");
        assert_eq!(e.linha, 2, "o erro precisa apontar a linha: {e}");
        assert!(
            e.motivo.contains("tipo de registro desconhecido"),
            "motivo pouco claro: {}",
            e.motivo
        );
        assert!(e.to_string().starts_with(&dir.join("dados.txt").display().to_string()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Campo obrigatório ausente também tem de ser diagnosticável.
    #[test]
    fn fixture_com_campo_faltando_diz_qual_campo() {
        let dir = std::env::temp_dir().join(format!("mock-ne-huawei-campo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // OLT sem `modelo` (campo obrigatório)
        std::fs::write(
            dir.join("dados.txt"),
            "olt|id=olt-1|fonte=lab-1|vendor=Huawei|serial=X|ip=10.0.0.11|sw=V1|uptime=1|slots=1|temp=40\n",
        )
        .unwrap();
        std::fs::write(dir.join("catalogo_mml.txt"), "list_sources=display device\n").unwrap();

        let e = Fixture::carregar_de(&dir, ModeloNe::Ma5600t)
            .expect_err("campo obrigatório ausente tem de falhar");
        assert!(e.motivo.contains("modelo"), "motivo: {}", e.motivo);
        assert_eq!(e.linha, 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
