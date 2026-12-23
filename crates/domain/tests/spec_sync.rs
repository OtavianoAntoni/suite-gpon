//! **Teste de sincronia código ↔ SPEC (com a errata viva).** Impede a divergência mais cara: o
//! código "melhorar" a evidência de uma operação e o documento contratual ficar dizendo outra
//! coisa — ou o contrário.
//!
//! Duas fontes, duas réguas:
//! - **SPEC v0.6.2** (fora do repo; caminho em `GPON_SPEC`, default em `~/dev/suite-gpon-evidence/`)
//!   → é a régua das colunas **B, C e D** da §1.3 e da **§7.2** (medidas em C).
//! - **`docs/DECISOES.md`** (errata viva, dentro do repo) → é a régua da **coluna A** e do **módulo
//!   piloto**, que a errata supersedeu (2026-10-30: piloto vira A; 2026-12-23: coluna A remedida).
//!
//! Sem a SPEC em disco (máquina de CI), as checagens que dependem dela **avisam alto e pulam** —
//! mas a errata continua sendo conferida contra o código (`errata_*`), porque ela está no repo.
//! Para exigir a SPEC (ex.: na máquina do dono ou numa auditoria): `GPON_SPEC_OBRIGATORIA=1`.
//!
//! A SPEC v0.6.2 não vai para o repo público (tem dado interno de cliente na §2) — por isso ela é
//! lida de fora, nunca embutida.

use gpon_domain::ops::{Evidence, Module, OPS};
use gpon_domain::phase1::{phase1_ops, PHASE1_MODULE};
use std::path::PathBuf;

const ERRATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/DECISOES.md");

/// Caminho padrão da SPEC neste ambiente (derivado de $HOME — o repo não carrega caminho de
/// máquina). Em CI ou fora daqui, use `GPON_SPEC`.
fn spec_padrao() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join("dev/suite-gpon-evidence/SPEC-suite-gpon-rust-tauri.md")
}

fn spec_path() -> PathBuf {
    std::env::var("GPON_SPEC").map(PathBuf::from).unwrap_or_else(|_| spec_padrao())
}

/// Lê a SPEC. `None` = arquivo ausente: a checagem é pulada (com aviso), salvo se
/// `GPON_SPEC_OBRIGATORIA=1` estiver definido — aí é falha, para o teste não passar calado.
fn load_spec(nome_da_checagem: &str) -> Option<String> {
    let p = spec_path();
    match std::fs::read_to_string(&p) {
        Ok(s) => {
            println!("SPEC lida: {} ({} bytes)", p.display(), s.len());
            Some(s)
        }
        Err(e) => {
            let obrigatoria = std::env::var("GPON_SPEC_OBRIGATORIA").map(|v| v == "1").unwrap_or(false);
            let msg = format!(
                "checagem '{nome_da_checagem}' PULADA: SPEC não encontrada em {} ({e}) — rode com GPON_SPEC=<caminho>",
                p.display()
            );
            assert!(!obrigatoria, "GPON_SPEC_OBRIGATORIA=1 e a SPEC não foi achada: {msg}");
            println!("AVISO: {msg}");
            None
        }
    }
}

fn errata() -> String {
    std::fs::read_to_string(ERRATA).expect("docs/DECISOES.md é a errata viva: o arquivo tem de estar no repo")
}

/// Recorta o corpo de uma seção: do header `ini` até o header `fim` (exclusivo).
fn section<'a>(spec: &'a str, ini: &str, fim: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut dentro = false;
    for line in spec.lines() {
        if line.starts_with(ini) {
            dentro = true;
            continue;
        }
        if dentro && line.starts_with(fim) {
            break;
        }
        if dentro {
            out.push(line);
        }
    }
    out
}

/// Glifo de evidência de uma célula da tabela: o **primeiro token** da célula depois de
/// remover formatação (`**`, setas). Células como `**P ↓** (só VAP/SPFE)` ou
/// `E (\`REBOOT_ONT\`)` são o motivo de ser o primeiro token e não um `contains`.
fn cell_evidence(cell: &str) -> Option<Evidence> {
    let limpa = cell.replace('*', "").replace('↓', "").replace('↑', "");
    let tok = limpa.split_whitespace().next()?;
    Evidence::from_glyph(tok)
}

/// Campos de uma linha de tabela markdown (`| a | b |` → ["a", "b"]).
fn cells(line: &str) -> Vec<&str> {
    line.trim().trim_start_matches('|').trim_end_matches('|').split('|').map(str::trim).collect()
}

#[test]
fn spec_1_3_b_c_d_batem_com_a_tabela_do_codigo() {
    let Some(spec) = load_spec("spec_1_3 (colunas B/C/D)") else { return };

    let corpo = section(&spec, "### 1.3", "### 1.4");
    assert!(!corpo.is_empty(), "§1.3 não encontrada na SPEC");

    let linhas: Vec<Vec<&str>> = corpo
        .iter()
        .filter(|l| l.starts_with("| "))
        .map(|l| cells(l))
        .filter(|c| c.first().is_some_and(|n| n.chars().all(|ch| ch.is_ascii_digit())))
        .collect();

    assert_eq!(linhas.len(), OPS.len(), "a §1.3 tem {} linhas numeradas; o código tem {}", linhas.len(), OPS.len());

    for c in linhas {
        // | # | Operação | Pré-condições | A | B | C | D |
        let n: u8 = c[0].parse().expect("número da linha");
        let assinatura = c[1].trim_matches('`');
        let op = OPS.iter().find(|o| o.n == n).unwrap_or_else(|| panic!("operação {n} existe na SPEC e não no código"));

        // A célula da §1.3 carrega PARÂMETROS e agrupa operações compostas com um só par de
        // crases (`list_tasks(source)` / `get_task(id)`) — comparar a string inteira com o id
        // acusa falso positivo (foi o que aconteceu na primeira execução). Compara-se o
        // PRIMEIRO identificador dos dois lados, que é o que identifica a operação.
        let cell_first = assinatura.split(['(', ' ', '/']).next().unwrap_or("").trim();
        let id_first = op.id.split('/').next().unwrap_or("").trim();
        assert_eq!(cell_first, id_first, "linha {n}: SPEC diz `{assinatura}` e o código diz `{}`", op.id);

        // A coluna **A** da SPEC está superada pela errata (remedida em 23/12/2026): ela é
        // conferida contra `docs/DECISOES.md` em `errata_distribuicao_de_a_bate_com_o_codigo`.
        for (m, cell) in [(Module::B, c[4]), (Module::C, c[5]), (Module::D, c[6])] {
            let esperado = cell_evidence(cell)
                .unwrap_or_else(|| panic!("linha {n} coluna {}: célula sem glifo E/P/?/—: {cell:?}", m.tag()));
            assert_eq!(
                op.evidence.of(m),
                esperado,
                "linha {n} (`{}`) coluna {}: SPEC diz {esperado:?} e o código diz {:?}",
                op.id,
                m.tag(),
                op.evidence.of(m)
            );
        }
    }
}

#[test]
fn spec_7_2_bate_com_a_evidencia_da_fase_1_em_c() {
    let Some(spec) = load_spec("spec_7_2 (evidência em C)") else { return };

    let corpo = section(&spec, "### 7.2", "### 7.3");
    let linhas: Vec<Vec<&str>> = corpo
        .iter()
        .filter(|l| l.starts_with("| "))
        .map(|l| cells(l))
        .filter(|c| c.first().is_some_and(|n| n.chars().all(|ch| ch.is_ascii_digit())))
        .collect();

    assert_eq!(linhas.len(), 16, "§7.2 lista as 16 operações da Fase 1");
    assert_eq!(linhas.len(), phase1_ops().len());

    for c in linhas {
        // | # | Operação da Fase 1 | Evidência real em C | Nível |
        let id = c[1].trim_matches('`');
        let nivel = cell_evidence(c[3]).unwrap_or_else(|| panic!("§7.2 linha de {id} sem nível"));
        let op = phase1_ops()
            .into_iter()
            .find(|o| o.id == id)
            .unwrap_or_else(|| panic!("§7.2 cita `{id}`, que não está no escopo da Fase 1 do código"));
        // A tabela §7.2 mediu **C**. Depois da errata o piloto é A — a régua da §7.2 continua
        // sendo a coluna C, e é isso que se compara aqui.
        assert_eq!(
            op.evidence.of(Module::C),
            nivel,
            "`{id}`: §7.2 diz {nivel:?} em C e o código diz {:?}",
            op.evidence.of(Module::C)
        );
    }
}

#[test]
fn spec_ainda_declara_33_operacoes_e_o_piloto_c_que_a_errata_trocou() {
    let Some(spec) = load_spec("spec: 33 operações e piloto") else { return };

    // §1.3 título e §9: o que não foi superseded continua valendo.
    assert!(
        spec.contains("### 1.3 Operações atômicas canônicas (33)"),
        "a §1.3 deixou de declarar 33 operações — o código precisa acompanhar"
    );
    assert!(spec.contains("Sem runtime dos legados"), "§9 mudou de conteúdo");

    // A SPEC ainda diz C; a errata diz A. O código segue a **errata** (é a regra do projeto:
    // errata > SPEC). Se a SPEC passar a dizer A, esta checagem avisa para revisar a errata.
    let diz_c = spec.contains("**C — Huawei U2000**");
    let diz_a = spec.contains("**A — Nokia 5520 AMS**");
    assert!(diz_c ^ diz_a, "a §0.2 da SPEC tem de declarar UM piloto (C antigo ou A novo)");
    assert_eq!(
        PHASE1_MODULE,
        Module::A,
        "piloto do código é A pela errata de 2026-10-30 (docs/DECISOES.md)"
    );
}

// ---------------------------------------------------------------------------------------------
// Errata viva (`docs/DECISOES.md`) — estas checagens rodam SEM a SPEC: o arquivo está no repo.
// ---------------------------------------------------------------------------------------------

#[test]
fn errata_declara_o_piloto_a() {
    let e = errata();
    assert!(
        e.contains("A — Nokia 5520 AMS"),
        "a errata precisa declarar o piloto A (docs/DECISOES.md)"
    );
    assert_eq!(PHASE1_MODULE, Module::A, "PHASE1_MODULE segue a errata, não a SPEC");
}

#[test]
fn errata_distribuicao_de_a_bate_com_o_codigo() {
    // Linha da errata: "Distribuição de A: **10/9/2/12 → 15/14/1/3** (E/P/?/—)." — a segunda
    // quádrupla é a medição de 23/12/2026 que promoveu a coluna A.
    let e = errata();
    let linha = e
        .lines()
        .find(|l| l.contains("Distribuição de A:"))
        .expect("a errata tem de registrar a distribuição de A");
    let depois = linha.split('→').nth(1).expect("a linha tem a seta → com o valor remedido");
    let numeros: Vec<usize> = depois
        .split_whitespace()
        .find(|t| t.matches('/').count() == 3)
        .expect("quádruplo E/P/?/—")
        .trim_matches('*')
        .split('/')
        .map(|n| n.trim().parse().expect("número da distribuição"))
        .collect();
    assert_eq!(numeros.len(), 4, "distribuição E/P/?/—");

    let conta = |ev: Evidence| OPS.iter().filter(|o| o.evidence.of(Module::A) == ev).count();
    let do_codigo = [
        conta(Evidence::Direct),
        conta(Evidence::Probable),
        conta(Evidence::Unknown),
        conta(Evidence::None),
    ];
    assert_eq!(
        numeros, do_codigo,
        "coluna A: errata diz {numeros:?} (E/P/?/—) e o código tem {do_codigo:?}"
    );
}
