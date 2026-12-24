//! Mapa de cobertura das **33** operações canônicas (SPEC §1.3 / §7.3) no módulo A.
//!
//! Cada operação precisa cair em uma de três saídas:
//! 1. **escrita travada** pela guarda (`crates/app/src/guarda.rs`, `TipoEscrita::operacao`);
//! 2. **variante** de `CanonicalCmd`;
//! 3. **`NaoSuportado` com motivo** (`app::ne::motivo_nao_suportado`).
//!
//! Este crate não depende do `gpon-app`, então motivo e guarda são lidos do **código-fonte** do app
//! (o texto real, sem cópia). Se essas funções mudarem de forma, o teste falha em vez de adivinhar.
//!
//! **Limite:** "variante" quer dizer que o contrato sabe pedir a operação, **não** que o adaptador A
//! a atende no NE. Por isso a tabela mostra o motivo declarado também nas linhas com variante.
//!
//! Para ver a tabela: `cargo test -p gpon-transport --test cobertura_33 -- --nocapture`.

use gpon_domain::ops::{by_id, OPS};
use gpon_transport::{CanonicalCmd, OnuId, ProfileKind, SourceId};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// Operações que **hoje não cabem em nenhuma das três saídas**. É uma dívida declarada, não uma
/// quarta categoria aceitável: o critério §7.3 só fecha com esta lista vazia. O teste falha se
/// surgir lacuna nova **ou** se uma destas for resolvida (aí, apague-a daqui).
const LACUNAS_CONHECIDAS: [&str; 2] = ["discover_ne", "set_source_credentials"];

/// Quantas variantes `CanonicalCmd` tem (ver `indice_da_variante`).
const VARIANTES: usize = 20;

/// `match` exaustivo de propósito: variante nova não compila até entrar neste mapa.
fn indice_da_variante(c: &CanonicalCmd) -> (usize, &'static str) {
    use CanonicalCmd as C;
    match c {
        C::ListSources => (0, "ListSources"),
        C::TestConnectivity { .. } => (1, "TestConnectivity"),
        C::ListOlts { .. } => (2, "ListOlts"),
        C::GetOltInfo { .. } => (3, "GetOltInfo"),
        C::ListPonPorts { .. } => (4, "ListPonPorts"),
        C::ListOnus { .. } => (5, "ListOnus"),
        C::BuscarOnu { .. } => (6, "BuscarOnu"),
        C::GetOnu { .. } => (7, "GetOnu"),
        C::GetOnuAuthMode { .. } => (8, "GetOnuAuthMode"),
        C::ListProfiles { .. } => (9, "ListProfiles"),
        C::ListAlarms { .. } => (10, "ListAlarms"),
        C::GetOnuOptical { .. } => (11, "GetOnuOptical"),
        C::GetOnuOperationalData { .. } => (12, "GetOnuOperationalData"),
        C::GetProfile { .. } => (13, "GetProfile"),
        C::ExportInventory { .. } => (14, "ExportInventory"),
        C::AuthorizeOnu { .. } => (15, "AuthorizeOnu"),
        C::DeauthorizeOnu { .. } => (16, "DeauthorizeOnu"),
        C::ResetOnu { .. } => (17, "ResetOnu"),
        C::SetOnuDescription { .. } => (18, "SetOnuDescription"),
        C::GetPerformance { .. } => (19, "GetPerformance"),
    }
}

fn todas_as_variantes() -> Vec<CanonicalCmd> {
    let mut v = CanonicalCmd::todos_do_escopo_fase1();
    v.push(CanonicalCmd::GetOnuOptical { onu: OnuId::novo("onu-1") });
    v.push(CanonicalCmd::GetOnuOperationalData { onu: OnuId::novo("onu-1") });
    v.push(CanonicalCmd::GetPerformance { onu: OnuId::novo("onu-1") });
    v.push(CanonicalCmd::GetProfile {
        source: SourceId::novo("fonte-1"),
        kind: ProfileKind::Line,
        nome: "p".into(),
    });
    v
}

fn fonte_do_app(arquivo: &str) -> String {
    let caminho = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../app/src").join(arquivo);
    std::fs::read_to_string(&caminho)
        .unwrap_or_else(|e| panic!("não li {}: {e}", caminho.display()))
}

/// Trecho de `texto` entre os marcadores `de` e `ate` (ambos obrigatórios).
fn trecho<'a>(texto: &'a str, de: &str, ate: &str) -> &'a str {
    let (_, resto) = texto.split_once(de).unwrap_or_else(|| panic!("marcador sumiu: {de}"));
    let (corpo, _) = resto.split_once(ate).unwrap_or_else(|| panic!("marcador sumiu: {ate}"));
    corpo
}

/// Lê braços `"a" | "b" => "texto"` (com ou sem chaves): devolve `padrão -> texto`.
fn bracos(corpo: &str) -> BTreeMap<String, String> {
    let sem_comentarios: String = corpo
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");

    let mut saida = BTreeMap::new();
    let mut padroes: Vec<String> = Vec::new();
    let mut depois_da_seta = false;
    let mut chars = sem_comentarios.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '=' && chars.peek() == Some(&'>') {
            depois_da_seta = true;
        } else if c == '"' {
            let mut literal = String::new();
            while let Some(d) = chars.next() {
                match d {
                    '"' => break,
                    '\\' => literal.extend(chars.next()),
                    _ => literal.push(d),
                }
            }
            if depois_da_seta {
                for p in padroes.drain(..) {
                    saida.insert(p, literal.clone());
                }
                depois_da_seta = false;
            } else {
                padroes.push(literal);
            }
        }
    }
    saida
}

fn motivos_do_app() -> BTreeMap<String, String> {
    let ne = fonte_do_app("ne.rs");
    bracos(trecho(&ne, "pub fn motivo_nao_suportado", "_ => return None"))
}

fn escritas_da_guarda() -> BTreeSet<String> {
    let guarda = fonte_do_app("guarda.rs");
    // Aqui o padrão é `Self::X` e o literal vem depois da seta.
    trecho(&guarda, "fn operacao(self)", "fn de_str")
        .lines()
        .filter_map(|l| l.split_once("=> \"")?.1.split_once('"'))
        .map(|(op, _)| op.to_string())
        .collect()
}

#[test]
fn as_33_operacoes_tem_classificacao() {
    let motivos = motivos_do_app();
    let guarda = escritas_da_guarda();

    // Sanidade da leitura do código: se o parser errar, a tabela mentiria.
    assert_eq!(guarda.len(), 4, "a guarda trava 4 escritas: {guarda:?}");
    assert!(guarda.iter().all(|op| by_id(op).is_some()), "id fora da §1.3: {guarda:?}");
    for conhecido in ["cancel_task", "list_onus", "get_onu_auth_mode", "add_service"] {
        assert!(motivos.contains_key(conhecido), "não li o motivo de {conhecido}: {motivos:?}");
    }

    let comandos = todas_as_variantes();
    let indices: BTreeSet<usize> = comandos.iter().map(|c| indice_da_variante(c).0).collect();
    assert_eq!(indices, (0..VARIANTES).collect(), "faltou construir alguma variante");

    let mut variantes: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for c in &comandos {
        assert!(by_id(c.id()).is_some(), "{} não está na §1.3", c.id());
        variantes.entry(c.id()).or_default().push(indice_da_variante(c).1);
    }

    println!("| # | operação | ev. A | CanonicalCmd | classificação | motivo declarado em ne.rs |");
    println!("|---|---|---|---|---|---|");
    let mut totais: BTreeMap<&str, usize> = BTreeMap::new();
    let mut lacunas = BTreeSet::new();
    for op in OPS.iter() {
        let v = variantes.get(op.id);
        let motivo = motivos.get(op.id);
        let classe = if guarda.contains(op.id) {
            "escrita travada (guarda)"
        } else if v.is_some() {
            "variante"
        } else if motivo.is_some() {
            "NaoSuportado + motivo"
        } else {
            lacunas.insert(op.id);
            "SEM CLASSIFICAÇÃO"
        };
        *totais.entry(classe).or_default() += 1;
        println!(
            "| {} | {} | {} | {} | {} | {} |",
            op.n,
            op.id,
            op.evidence.a.glyph(),
            v.map(|v| v.join(" + ")).unwrap_or_else(|| "—".into()),
            classe,
            motivo.map(String::as_str).unwrap_or("—")
        );
    }
    println!("totais: {totais:?}");
    println!("operações com variante: {} · variantes: {VARIANTES}", variantes.len());

    assert_eq!(totais.values().sum::<usize>(), 33);
    assert_eq!(
        lacunas,
        LACUNAS_CONHECIDAS.into_iter().collect::<BTreeSet<_>>(),
        "mudou o conjunto de operações sem classificação (lacuna nova, ou uma foi resolvida: \
         atualize LACUNAS_CONHECIDAS)"
    );
}
