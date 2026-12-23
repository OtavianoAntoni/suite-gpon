//! Parsers das saídas do CLI do 7360 ISAM FX (medidas em 23/12/2026).
//!
//! Todos partem de texto copiado da transcrição real (fixtures em `fixtures/`), sem rede.
//! Formato `xml` de `show equipment ont status pon … xml` / `show equipment ont optics … xml`
//! e as tabelas de `show equipment slot` / `info configure qos profiles … flat`.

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
}
