//! Parsers das saídas do CLI do 7360 ISAM FX (medidas em 23/12/2026).
//!
//! Todos partem de texto copiado da transcrição real (fixtures em `fixtures/`), sem rede.
//! Formato `xml` de `show equipment ont status pon … xml` / `show equipment ont optics … xml`
//! e as tabelas de `show equipment slot` / `info configure qos profiles … flat`.

use gpon_transport::result::{FichaOnu, OperationalData, PerformanceOnu};
use gpon_transport::ProfileKind;

/// Uma linha de `<instance>` do `show equipment ont status pon … xml`.
#[derive(Debug, Clone, PartialEq)]
pub struct OntXml {
    pub pon: String,
    pub ont_idx: String,
    pub sernum: String,
    pub admin_up: bool,
    pub oper_up: bool,
    pub olt_rx_dbm: Option<f32>,
    pub distancia_m: Option<u32>,
    pub desc1: String,
    pub desc2: String,
    pub hostname: String,
    /// Índice da ONT na PON (último nível do AID; vem do `ont_idx`).
    pub ont: u8,
}

/// Uma `instance` de `show equipment ont optics … xml`.
#[derive(Debug, Clone, PartialEq)]
pub struct OnuOptica {
    pub ont_idx: String,
    pub rx_dbm: Option<f32>,
    pub tx_dbm: Option<f32>,
    pub temperatura_c: Option<f32>,
    pub tensao_v: Option<f32>,
    pub laser_bias: Option<f32>,
    pub olt_rx_dbm: Option<f32>,
}

/// Linha da tabela `show equipment slot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub slot: String,
    pub tipo: String,
    pub habilitado: bool,
    pub disponivel: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroParse(pub String);

impl std::fmt::Display for ErroParse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for ErroParse {}

fn limpa(v: &str) -> String {
    // o CLI devolve o texto do NE com entidades XML (`&quot;` aparece nas descrições)
    v.trim()
        .trim_matches('"')
        .trim()
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#39;", "'")
}

/// Valor de `<info name="<nome>" ...>VALOR</info>` dentro de um bloco.
fn info(bloco: &str, nome: &str) -> Option<String> {
    let marca = format!("<info name=\"{nome}\"");
    let i = bloco.find(&marca)?;
    let resto = &bloco[i..];
    let i2 = resto.find('>')? + 1;
    let j = resto[i2..].find("</info>")? + i2;
    Some(limpa(&resto[i2..j]))
}

fn res_id(bloco: &str, nome: &str) -> Option<String> {
    let marca = format!("<res-id name=\"{nome}\"");
    let i = bloco.find(&marca)?;
    let resto = &bloco[i..];
    let i2 = resto.find('>')? + 1;
    let j = resto[i2..].find("</res-id>")? + i2;
    Some(limpa(&resto[i2..j]))
}

fn blocos_instance(xml: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut resto = xml;
    while let Some(i) = resto.find("<instance>") {
        let ini = i + "<instance>".len();
        match resto[ini..].find("</instance>") {
            Some(j) => {
                out.push(&resto[ini..ini + j]);
                resto = &resto[ini + j + "</instance>".len()..];
            }
            None => break,
        }
    }
    out
}

fn f32_de(v: Option<String>) -> Option<f32> {
    v.and_then(|s| s.parse::<f32>().ok())
}

/// `show equipment ont status pon 1/1/<slot>/<pon> xml` → ONTs da PON.
pub fn parse_onts_xml(xml: &str) -> Result<Vec<OntXml>, ErroParse> {
    if !xml.contains("runtime-data") {
        return Err(ErroParse("saida nao parece ser o xml do show (sem runtime-data)".into()));
    }
    let mut out = Vec::new();
    for b in blocos_instance(xml) {
        let ont_idx = res_id(b, "ont").ok_or_else(|| ErroParse("instance sem res-id ont".into()))?;
        let pon = res_id(b, "pon").unwrap_or_default();
        let ont = ont_idx
            .rsplit('/')
            .next()
            .and_then(|n| n.parse::<u8>().ok())
            .ok_or_else(|| ErroParse(format!("ont_idx sem indice numerico: {ont_idx}")))?;
        let dist_km = f32_de(info(b, "ont-olt-distance(km)"));
        out.push(OntXml {
            pon,
            ont_idx,
            sernum: info(b, "sernum").unwrap_or_default(),
            admin_up: info(b, "admin-status").as_deref() == Some("up"),
            oper_up: info(b, "oper-status").as_deref() == Some("up"),
            olt_rx_dbm: f32_de(info(b, "olt-rx-sig-level(dbm)")),
            distancia_m: dist_km.map(|km| (km * 1000.0).round() as u32),
            desc1: info(b, "desc1").unwrap_or_default(),
            desc2: info(b, "desc2").unwrap_or_default(),
            hostname: info(b, "hostname").unwrap_or_default(),
            ont,
        });
    }
    Ok(out)
}

/// `show equipment ont optics 1/1/<slot>/<pon>/<ont> xml` → óptica da ONT.
pub fn parse_optics_xml(xml: &str) -> Result<Option<OnuOptica>, ErroParse> {
    if !xml.contains("runtime-data") {
        return Err(ErroParse("saida nao parece ser o xml do show (sem runtime-data)".into()));
    }
    let Some(b) = blocos_instance(xml).into_iter().next() else {
        return Ok(None);
    };
    Ok(Some(OnuOptica {
        ont_idx: res_id(b, "ont-idx").unwrap_or_default(),
        rx_dbm: f32_de(info(b, "rx-signal-level")),
        tx_dbm: f32_de(info(b, "tx-signal-level")),
        temperatura_c: f32_de(info(b, "ont-temperature")),
        tensao_v: f32_de(info(b, "ont-voltage")),
        laser_bias: f32_de(info(b, "laser-bias-curr")),
        olt_rx_dbm: f32_de(info(b, "olt-rx-sig-level")),
    }))
}

/// Valor da linha `<rotulo> : N`. Sem ela a saída não é a tabela inteira (erro do NE ou corte).
fn contagem(texto: &str, rotulo: &str) -> Result<usize, ErroParse> {
    texto
        .lines()
        .filter_map(|l| l.trim().strip_prefix(rotulo))
        .find_map(|r| r.trim().strip_prefix(':')?.split_whitespace().next()?.parse().ok())
        .ok_or_else(|| ErroParse(format!("saida sem a linha `{rotulo} : N`")))
}

/// `show equipment ont index sn:<serial>` → os `ont-idx` daquele serial (vazio = não achou).
///
/// As mensagens assíncronas do NE (`26/12/24 11:10:26 … alarm occurred …`) que caem no meio da
/// saída não começam com `sn:` e ficam de fora.
pub fn parse_ont_index(texto: &str, serial: &str) -> Result<Vec<String>, ErroParse> {
    let total = contagem(texto, "index count")?;
    let procurado = format!("sn:{serial}");
    let achados: Vec<String> = texto
        .lines()
        .filter_map(|l| {
            let l = l.replace('|', " ");
            let mut colunas = l.split_whitespace();
            let chave = colunas.next()?;
            let idx = colunas.next()?;
            chave.eq_ignore_ascii_case(&procurado).then(|| idx.to_string())
        })
        .collect();
    if achados.len() != total {
        return Err(ErroParse(format!(
            "index count = {total}, mas {} linha(s) do serial foram lidas",
            achados.len()
        )));
    }
    Ok(achados)
}

const COLUNAS_OPERACIONAIS: usize = 11;

/// Recorta a linha pelas larguras da régua `-----+----+…` (serve quando há coluna vazia).
fn colunas_pela_regua<'a>(texto: &str, linha: &'a str, total: usize) -> Option<Vec<&'a str>> {
    let regua = texto
        .lines()
        .map(str::trim_end)
        .find(|l| l.contains('+') && l.chars().all(|c| c == '-' || c == '+'))?;
    let larguras: Vec<usize> = regua.split('+').map(str::len).collect();
    if larguras.len() != total {
        return None;
    }
    let mut inicio = 0;
    let mut out = Vec::with_capacity(larguras.len());
    for (i, largura) in larguras.iter().enumerate() {
        let fim = if i + 1 == larguras.len() {
            linha.len()
        } else {
            (inicio + largura + 1).min(linha.len())
        };
        out.push(linha.get(inicio.min(linha.len())..fim)?.trim());
        inicio += largura + 1;
    }
    Some(out)
}

/// `show equipment ont operational-data <aid>` → a linha daquele AID (`None` = count 0).
pub fn parse_operational_data(
    texto: &str,
    aid: &str,
) -> Result<Option<OperationalData>, ErroParse> {
    if contagem(texto, "operational-data count")? == 0 {
        return Ok(None);
    }
    let linha = texto
        .lines()
        .find(|l| l.split_whitespace().next() == Some(aid))
        .ok_or_else(|| ErroParse(format!("tabela sem a linha da ONT {aid}")))?
        .replace('|', " ");
    let mut col: Vec<&str> = linha.split_whitespace().collect();
    if col.len() != COLUNAS_OPERACIONAIS {
        col = colunas_pela_regua(texto, &linha, COLUNAS_OPERACIONAIS).ok_or_else(|| {
            ErroParse(format!("linha da ONT {aid} sem as {COLUNAS_OPERACIONAIS} colunas"))
        })?;
    }
    let sim = |i: usize, nome: &str| match col[i] {
        "yes" => Ok(true),
        "no" => Ok(false),
        v => Err(ErroParse(format!("coluna {nome} não é yes/no: {v:?}"))),
    };
    let cru = |i: usize| (!col[i].is_empty()).then(|| col[i].to_string());
    Ok(Some(OperationalData {
        loss_of_signal: sim(1, "loss-of-signal")?,
        loss_of_ack: sim(2, "loss-of-ack")?,
        loss_of_gem: sim(3, "loss-of-gem")?,
        ont_disabled: sim(4, "ont disabled")?,
        ont_inactive: sim(5, "inactive")?,
        dying_gasp: sim(6, "dying gasp")?,
        distance: cru(7),
        tod_sync: sim(8, "tod sync")?,
        last_restart_reason: cru(9),
        down_reason: cru(10),
        ficha: FichaOnu::default(),
        aviso_ficha: None,
    }))
}

/// `ont-idx` + 7 contadores.
const COLUNAS_TC: usize = 8;

/// `show equipment ont tc-layer ont-side current-interval <aid>` → os contadores daquele AID
/// (`None` = count 0). O cabeçalho tem duas linhas e não é lido: a ordem das colunas é a medida
/// no 7360. Coluna vazia = `None`.
pub fn parse_tc_current_interval(
    texto: &str,
    aid: &str,
) -> Result<Option<PerformanceOnu>, ErroParse> {
    if contagem(texto, "current-interval count")? == 0 {
        return Ok(None);
    }
    let linha = texto
        .lines()
        .find(|l| l.split_whitespace().next() == Some(aid))
        .ok_or_else(|| ErroParse(format!("tabela sem a linha da ONT {aid}")))?
        .replace('|', " ");
    let mut col: Vec<&str> = linha.split_whitespace().collect();
    if col.len() != COLUNAS_TC {
        col = colunas_pela_regua(texto, &linha, COLUNAS_TC).ok_or_else(|| {
            ErroParse(format!("linha da ONT {aid} sem as {COLUNAS_TC} colunas"))
        })?;
    }
    let numero = |i: usize, nome: &str| match col[i] {
        "" => Ok(None),
        v => v
            .parse::<u64>()
            .map(Some)
            .map_err(|_| ErroParse(format!("coluna {nome} não é número: {v:?}"))),
    };
    Ok(Some(PerformanceOnu {
        ont_idx: aid.to_string(),
        intervalo: "current-interval",
        lost_frags_down: numero(1, "lost frags-down")?,
        lost_frags_up: numero(2, "lost frags-up")?,
        receive_frags: numero(3, "receive-frags")?,
        transmit_frags: numero(4, "transmit-frags")?,
        receive_blocks: numero(5, "receive-blocks")?,
        transmit_blocks: numero(6, "transmit-blocks")?,
        bad_headers: numero(7, "bad headers")?,
    }))
}

/// Chaves que abrem uma linha do `… interface <aid> detail`. Linha que não começa por uma delas
/// (título, régua, alarme assíncrono) é ignorada.
const CHAVES_DE_LINHA: [&str; 17] = [
    "ont-idx", "sw-ver-act", "vendor-id", "equip-id", "actual-num-slots", "num-tconts",
    "num-prio-queues", "auto-sw-download-ver", "sernum", "yp-serial-no", "oper-spec-ver",
    "act-txpower-ctrl", "cfgfile1-ver-act", "cfgfile2-ver-act", "actual-us-rate",
    "template-name", "auto-prov-status",
];

/// `chave : valor`, até dois pares por linha. Valor vazio fica de fora.
fn pares_do_detalhe(texto: &str) -> Vec<(&str, String)> {
    let mut out = Vec::new();
    for linha in texto.lines() {
        let t: Vec<&str> = linha.split_whitespace().collect();
        if t.get(1) != Some(&":") || !CHAVES_DE_LINHA.contains(&t[0]) {
            continue;
        }
        let dois_pontos: Vec<usize> = (1..t.len()).filter(|&i| t[i] == ":").collect();
        for (n, &i) in dois_pontos.iter().enumerate() {
            // o valor vai até a chave do par seguinte (o token antes do próximo `:`)
            let fim = dois_pontos.get(n + 1).map_or(t.len(), |&p| p - 1);
            if i + 1 < fim {
                out.push((t[i - 1], t[i + 1..fim].join(" ")));
            }
        }
    }
    out
}

/// `show equipment ont interface <aid> detail` → preenche a ficha daquele AID.
pub fn parse_interface_detail(
    texto: &str,
    aid: &str,
    ficha: &mut FichaOnu,
) -> Result<(), ErroParse> {
    let pares = pares_do_detalhe(texto);
    if !pares.iter().any(|(k, v)| *k == "ont-idx" && v == aid) {
        return Err(ErroParse(format!("saída sem `ont-idx : {aid}`")));
    }
    for (chave, valor) in pares {
        let alvo = match chave {
            "vendor-id" => &mut ficha.vendor_id,
            "equip-id" => &mut ficha.equip_id,
            "eqpt-ver-num" => &mut ficha.eqpt_ver_num,
            "sw-ver-act" => &mut ficha.sw_ver_act,
            "sw-ver-psv" => &mut ficha.sw_ver_psv,
            "num-tconts" => &mut ficha.num_tconts,
            "num-trf-sched" => &mut ficha.num_trf_sched,
            "num-prio-queues" => &mut ficha.num_prio_queues,
            "act-ont-type" => &mut ficha.act_ont_type,
            "actual-us-rate" => &mut ficha.actual_us_rate,
            "template-name" => &mut ficha.template_name,
            "cfgfile1-ver-act" => &mut ficha.cfgfile1_ver_act,
            "cfgfile1-ver-psv" => &mut ficha.cfgfile1_ver_psv,
            "cfgfile2-ver-act" => &mut ficha.cfgfile2_ver_act,
            "cfgfile2-ver-psv" => &mut ficha.cfgfile2_ver_psv,
            "oper-spec-ver" => &mut ficha.oper_spec_ver,
            "sn-bundle-status" => &mut ficha.sn_bundle_status,
            "act-txpower-ctrl" => &mut ficha.act_txpower_ctrl,
            "auto-prov-status" => &mut ficha.auto_prov_status,
            _ => continue,
        };
        alvo.get_or_insert(valor);
    }
    Ok(())
}

/// Divide por espaço, mantendo `"texto com espaço"` como um token só (sem as aspas).
fn tokens_com_aspas(linha: &str) -> Vec<String> {
    let (mut out, mut atual, mut aspas, mut tem) = (Vec::new(), String::new(), false, false);
    for c in linha.chars() {
        match c {
            '"' => {
                aspas = !aspas;
                tem = true;
            }
            c if c.is_whitespace() && !aspas => {
                if tem {
                    out.push(std::mem::take(&mut atual));
                    tem = false;
                }
            }
            c => {
                atual.push(c);
                tem = true;
            }
        }
    }
    if tem {
        out.push(atual);
    }
    out
}

/// `info configure equipment ont interface <aid> flat` → preenche a ficha. A saída tem uma linha
/// com os parâmetros e outra com o `admin-state`; `log-auth-pwd` (senha) não é coletado.
pub fn parse_info_flat(texto: &str, aid: &str, ficha: &mut FichaOnu) -> Result<(), ErroParse> {
    let prefixo = format!("configure equipment ont interface {aid} ");
    let mut achou = false;
    for linha in texto.lines() {
        let Some(resto) = linha.trim().strip_prefix(&prefixo) else { continue };
        achou = true;
        let mut tokens = tokens_com_aspas(resto).into_iter();
        while let Some(chave) = tokens.next() {
            let alvo = match chave.as_str() {
                // valor consumido para nunca ser lido como chave
                "desc1" | "desc2" | "sernum" | "log-auth-pwd" => {
                    tokens.next();
                    continue;
                }
                "admin-state" => &mut ficha.admin_state,
                "planned-us-rate" => &mut ficha.planned_us_rate,
                "subslocid" => &mut ficha.subsloc_id,
                "fec-up" => &mut ficha.fec_up,
                "sw-ver-pland" => &mut ficha.sw_ver_pland,
                "sw-dnload-version" => &mut ficha.sw_dnload_version,
                "plnd-var" => &mut ficha.plnd_var,
                "voip-allowed" => &mut ficha.voip_allowed,
                _ => continue,
            };
            *alvo = tokens.next().filter(|v| !v.is_empty());
        }
    }
    if !achou {
        return Err(ErroParse(format!("saída sem a linha `configure … interface {aid}`")));
    }
    Ok(())
}

/// `show equipment slot` (tabela de slots/cards). Colunas separadas por espaço:
/// `slot | actual-type | enabled | error-status | availability | restrt-cnt`.
pub fn parse_slots(texto: &str) -> Vec<Slot> {
    let mut out = Vec::new();
    let mut dentro = false;
    for linha in texto.lines() {
        let l = linha.trim();
        if l.starts_with("slot") && l.contains("actual-type") {
            dentro = true;
            continue;
        }
        if !dentro {
            continue;
        }
        if l.starts_with("---") || l.starts_with("===") || l.is_empty() {
            continue;
        }
        if l.starts_with("slot count") || l.starts_with("OLT-") || l.starts_with("-\\") {
            break;
        }
        let cols: Vec<&str> = l.split_whitespace().collect();
        if cols.len() < 5 {
            continue;
        }
        out.push(Slot {
            slot: cols[0].to_string(),
            tipo: cols[1].to_string(),
            habilitado: cols[2] == "yes",
            disponivel: cols[4] == "available",
        });
    }
    out
}

/// `info configure qos profiles bandwidth flat` / `… shaper flat` → (nome, kind, taxa).
pub fn parse_profiles(texto: &str) -> Vec<(String, ProfileKind, Option<u64>)> {
    let mut out = Vec::new();
    for linha in texto.lines() {
        let l = linha.trim();
        let (kind, resto) = if let Some(r) = l.strip_prefix("configure qos profiles bandwidth ") {
            (ProfileKind::Bandwidth, r)
        } else if let Some(r) = l.strip_prefix("configure qos profiles shaper ") {
            (ProfileKind::Line, r)
        } else {
            continue;
        };
        let mut it = resto.split_whitespace();
        let Some(nome) = it.next() else { continue };
        // taxa: `excessive-info-rate` no bandwidth; `excess-info-rate` no shaper
        let mut taxa = None;
        let toks: Vec<&str> = it.collect();
        for (i, t) in toks.iter().enumerate() {
            if *t == "excessive-info-rate" || *t == "excess-info-rate" {
                taxa = toks.get(i + 1).and_then(|v| v.parse::<u64>().ok());
            }
        }
        out.push((nome.to_string(), kind, taxa));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONTS: &str = include_str!("../fixtures/ont_status_pon.xml");
    const OPTICS: &str = include_str!("../fixtures/optics.xml");
    const SLOTS: &str = include_str!("../fixtures/slots.txt");
    const BW: &str = include_str!("../fixtures/qos_bandwidth.txt");
    const SH: &str = include_str!("../fixtures/qos_shaper.txt");

    const DETALHE: &str = include_str!("../fixtures/ont_interface_detail.txt");
    const FLAT: &str = include_str!("../fixtures/ont_info_flat.txt");

    fn v(s: &str) -> Option<String> {
        Some(s.to_string())
    }

    #[test]
    fn interface_detail_le_dois_pares_por_linha_e_valor_vazio_vira_none() {
        let mut f = FichaOnu::default();
        parse_interface_detail(DETALHE, "1/1/1/1/9", &mut f).unwrap();
        assert_eq!(
            f,
            FichaOnu {
                vendor_id: v("ALCL"),
                equip_id: v("MODELO-HGU-0000"),
                eqpt_ver_num: v("3TN00000BDAA01"),
                sw_ver_act: v("3FE00000IJJJ31"),
                sw_ver_psv: v("3FE00000IJJJ09"),
                num_tconts: v("32"),
                num_trf_sched: v("32"),
                num_prio_queues: v("256"),
                act_ont_type: v("hgu"),
                actual_us_rate: v("1.25g"),
                template_name: v("DEFAULT"),
                cfgfile1_ver_act: v("CFGEXEMPLO1"),
                cfgfile1_ver_psv: v("CFGEXEMPLO0"),
                cfgfile2_ver_act: v("XMLEXEMPLO2"),
                cfgfile2_ver_psv: None,
                oper_spec_ver: v("unknown"),
                sn_bundle_status: v("idle"),
                act_txpower_ctrl: v("tx-rx"),
                auto_prov_status: v("not-applicable"),
                ..FichaOnu::default()
            }
        );
    }

    #[test]
    fn info_flat_le_as_duas_linhas_e_ignora_alarme() {
        let mut f = FichaOnu::default();
        parse_info_flat(FLAT, "1/1/1/1/9", &mut f).unwrap();
        assert_eq!(
            f,
            FichaOnu {
                admin_state: v("up"),
                planned_us_rate: v("nominal-line-rate"),
                subsloc_id: v("WILDCARD"),
                fec_up: v("disable"),
                sw_ver_pland: v("disabled"),
                sw_dnload_version: v("disabled"),
                plnd_var: v("RTR"),
                voip_allowed: v("iphost"),
                ..FichaOnu::default()
            }
        );
    }

    #[test]
    fn ficha_de_outro_aid_erro_do_ne_e_campo_ausente() {
        let mut f = FichaOnu::default();
        for aid in ["1/1/1/1/8", "1/1/1/1/90"] {
            assert!(parse_interface_detail(DETALHE, aid, &mut f).is_err(), "{aid}");
            assert!(parse_info_flat(FLAT, aid, &mut f).is_err(), "{aid}");
        }
        assert!(parse_interface_detail("Error : instance does not exist", "1/1/1/1/9", &mut f).is_err());
        assert_eq!(f, FichaOnu::default(), "erro não escreve nada");
        // só a linha do admin-state: o resto fica None
        let so_admin = "configure equipment ont interface 1/1/1/1/9 admin-state down\n";
        parse_info_flat(so_admin, "1/1/1/1/9", &mut f).unwrap();
        assert_eq!(f, FichaOnu { admin_state: v("down"), ..FichaOnu::default() });
    }

    #[test]
    fn le_as_onts_do_xml_da_pon() {
        let v = parse_onts_xml(ONTS).expect("xml de ont status");
        assert_eq!(v.len(), 11, "a PON medida tinha 11 ONTs");
        let primeira = &v[0];
        assert_eq!(primeira.ont_idx, "1/1/1/1/5");
        assert_eq!(primeira.ont, 5);
        assert_eq!(primeira.pon, "1/1/1/1");
        assert!(primeira.admin_up && primeira.oper_up);
        assert_eq!(primeira.sernum, "ALCL:00000005");
        assert_eq!(primeira.distancia_m, Some(2000));
        // desc1/desc2 foram anonimizados preservando o índice da ONT (cliente-<ont>).
        assert_eq!(primeira.desc1, "cliente-0005");
        // indices com buraco: 5,6,8,9,16,18,19,125,126,127,128
        let idx: Vec<u8> = v.iter().map(|o| o.ont).collect();
        assert_eq!(idx, vec![5, 6, 8, 9, 16, 18, 19, 125, 126, 127, 128]);
    }

    #[test]
    fn le_optica_do_xml() {
        let o = parse_optics_xml(OPTICS).expect("xml de optics").expect("uma instance");
        assert_eq!(o.ont_idx, "1/1/1/1/5");
        assert_eq!(o.rx_dbm, Some(-24.56));
        assert_eq!(o.tx_dbm, Some(2.344));
        assert_eq!(o.temperatura_c, Some(63.898));
        assert_eq!(o.laser_bias, Some(13098.0));
    }

    #[test]
    fn le_a_tabela_de_slots() {
        let v = parse_slots(SLOTS);
        assert_eq!(v.len(), 13, "slot count medido: 13");
        let lt: Vec<&Slot> = v.iter().filter(|s| s.slot.starts_with("lt:")).collect();
        assert_eq!(lt.len(), 8, "8 fglt-b em lt:1/1/1..8");
        assert!(lt.iter().all(|s| s.tipo == "fglt-b" && s.habilitado && s.disponivel));
    }

    #[test]
    fn le_os_perfis_de_banda_e_shaper() {
        let bw = parse_profiles(BW);
        assert_eq!(bw.len(), 21, "21 perfis bandwidth medidos");
        assert!(bw.iter().any(|(n, k, t)| n == "HSI_1G_UP" && *k == ProfileKind::Bandwidth && *t == Some(1024000)));
        let sh = parse_profiles(SH);
        assert_eq!(sh.len(), 11, "11 perfis shaper medidos");
        assert!(sh.iter().all(|(_, k, _)| *k == ProfileKind::Line));
        assert!(sh.iter().any(|(n, _, t)| n == "HSI_1G_DOWN" && *t == Some(1024000)));
    }

    #[test]
    fn entidades_xml_das_descricoes_sao_decodificadas() {
        let bloco = concat!(
            r#"<instance><res-id name="pon">1/1/1/1</res-id><res-id name="ont">1/1/1/1/5</res-id>"#,
            r#"<info name="sernum">ALCL:1</info><info name="admin-status">up</info>"#,
            r#"<info name="oper-status">up</info><info name="desc1">&quot;sala&quot;</info>"#,
            r#"<info name="desc2">a &amp; b</info></instance>"#
        );
        let xml = format!("<runtime-data>{bloco}</runtime-data>");
        let v = parse_onts_xml(&xml).unwrap();
        assert_eq!(v[0].desc1, "\"sala\"");
        assert_eq!(v[0].desc2, "a & b");
    }

    #[test]
    fn texto_que_nao_e_xml_e_recusado() {
        assert!(parse_onts_xml("ERROR: comando invalido").is_err());
        assert!(parse_optics_xml("nada").is_err());
    }

    const INDICE: &str = include_str!("../fixtures/ont_index_sn.txt");
    const OPERACIONAL: &str = include_str!("../fixtures/ont_operational_data.txt");

    #[test]
    fn indice_por_serial_ignora_alarme_e_evento_no_meio() {
        assert!(INDICE.contains("alarm occurred") && INDICE.contains("event occurred"));
        assert_eq!(parse_ont_index(INDICE, "ALCL:0000AAAA").unwrap(), ["1/1/1/1/9"]);
    }

    #[test]
    fn indice_sem_resultado_e_vazio_e_saida_cortada_e_erro() {
        let zero = "index table\nont-search-string |ont-idx\n------+------\n\
                    26/12/24 11:10:26 major alarm occurred for ip-addr 10.0.0.99\n\
                    ------\nindex count : 0\n";
        assert!(parse_ont_index(zero, "ALCL:0000AAAA").unwrap().is_empty());
        assert!(parse_ont_index("Error : invalid token", "ALCL:0000AAAA").is_err());
        // o NE disse 1, mas a linha lida é de outro serial: não vira "não achei"
        assert!(parse_ont_index(INDICE, "ALCL:0000BBBB").is_err());
    }

    #[test]
    fn operational_data_le_todas_as_colunas() {
        let d = parse_operational_data(OPERACIONAL, "1/1/1/1/9").unwrap().expect("1 linha");
        assert_eq!(
            d,
            OperationalData {
                loss_of_signal: false,
                loss_of_ack: false,
                loss_of_gem: false,
                ont_disabled: false,
                ont_inactive: false,
                dying_gasp: false,
                distance: Some("1.8".into()),
                tod_sync: false,
                last_restart_reason: Some("unspecified-other".into()),
                down_reason: Some("dying-gasp".into()),
                ficha: FichaOnu::default(),
                aviso_ficha: None,
            }
        );
    }

    #[test]
    fn operational_data_cada_coluna_no_seu_campo_e_coluna_vazia_vira_none() {
        let sim = OPERACIONAL.replace(
            "1/1/1/1/9      no      no     no     no       no       no ",
            "1/1/1/1/9      yes     no     yes    no       yes      no ",
        );
        let d = parse_operational_data(&sim, "1/1/1/1/9").unwrap().unwrap();
        assert_eq!(
            (d.loss_of_signal, d.loss_of_ack, d.loss_of_gem, d.ont_disabled, d.ont_inactive),
            (true, false, true, false, true)
        );
        let vazio = OPERACIONAL.replace("unspecified-other      dying-gasp", "                       dying-gasp");
        let d = parse_operational_data(&vazio, "1/1/1/1/9").unwrap().unwrap();
        assert_eq!((d.last_restart_reason, d.down_reason.as_deref()), (None, Some("dying-gasp")));
    }

    const TC: &str = include_str!("../fixtures/tc_current_interval.txt");

    #[test]
    fn tc_le_os_sete_contadores_com_cabecalho_de_duas_linhas_e_alarme_depois_do_prompt() {
        assert!(TC.contains("alarm occurred"));
        let p = parse_tc_current_interval(TC, "1/1/1/1/9").unwrap().expect("1 linha");
        assert_eq!(
            p,
            PerformanceOnu {
                ont_idx: "1/1/1/1/9".into(),
                intervalo: "current-interval",
                lost_frags_down: Some(0),
                lost_frags_up: Some(0),
                receive_frags: Some(4846),
                transmit_frags: Some(2463),
                receive_blocks: Some(126662),
                transmit_blocks: Some(10876),
                bad_headers: Some(0),
            }
        );
    }

    #[test]
    fn tc_coluna_vazia_vira_none_e_sem_linha_nao_inventa() {
        let vazio = TC.replace("4846    2463", "        2463");
        let p = parse_tc_current_interval(&vazio, "1/1/1/1/9").unwrap().unwrap();
        assert_eq!((p.receive_frags, p.transmit_frags, p.bad_headers), (None, Some(2463), Some(0)));

        assert_eq!(
            parse_tc_current_interval("current-interval count : 0\n", "1/1/1/1/9").unwrap(),
            None
        );
        // outra ONT, texto de erro, outra tabela e valor não numérico não passam
        assert!(parse_tc_current_interval(TC, "1/1/1/1/8").is_err());
        assert!(parse_tc_current_interval("Error : instance does not exist", "1/1/1/1/9").is_err());
        assert!(parse_tc_current_interval("previous-interval count : 0\n", "1/1/1/1/9").is_err());
        assert!(parse_tc_current_interval(&TC.replace("126662", "n/a   "), "1/1/1/1/9").is_err());
    }

    #[test]
    fn operational_data_de_outra_ont_ou_texto_de_erro_nao_passa() {
        assert!(parse_operational_data(OPERACIONAL, "1/1/1/1/8").is_err());
        assert!(parse_operational_data("Error : instance does not exist", "1/1/1/1/9").is_err());
        assert_eq!(
            parse_operational_data("operational-data count : 0\n", "1/1/1/1/9").unwrap(),
            None
        );
    }
}
