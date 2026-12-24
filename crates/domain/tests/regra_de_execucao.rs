//! Gate da regra de execução R1 (`docs/REGRAS-EXECUCAO.md`): **proibido comando de busca
//! extensiva / de alto consumo**.
//!
//! Não é decoração: o teste falha se o documento da regra sumir ou se algum código do workspace
//! voltar a conter um dos comandos de varredura total no NE que já travaram a OLT (22/12/2026:
//! `RTRV-ONT::ALL` deixou o NE em `SARB` por ~10 min). A exceção medida é `RTRV-ALM-ALL`.

use std::fs;
use std::path::{Path, PathBuf};

/// Comandos de varredura total já medidos como perigosos (ou da mesma família).
const PROIBIDOS: [&str; 6] = [
    "RTRV-ONT::ALL",
    "RTRV-COND-PON::ALL",
    "RTRV-ONT-ALL",
    "RTRV-ONTCARD::ALL",
    "RTRV-PON::ALL",
    // AMS (porta 9999): devolve todas as ONTs de um NE, sem filtro e sem teto.
    "queryByNeId",
];

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("raiz do workspace")
}

fn coletar(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entradas) = fs::read_dir(dir) else { return };
    for e in entradas.flatten() {
        let p = e.path();
        if p.is_dir() {
            let nome = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if nome == "node_modules" || nome == "target" || nome == "build" || nome.starts_with('.') {
                continue;
            }
            coletar(&p, out);
        } else if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
            if matches!(ext, "rs" | "ts" | "js" | "svelte") {
                out.push(p);
            }
        }
    }
}

#[test]
fn documento_da_regra_existe_e_tem_a_frase() {
    let doc = raiz().join("docs/REGRAS-EXECUCAO.md");
    let txt = fs::read_to_string(&doc)
        .unwrap_or_else(|e| panic!("docs/REGRAS-EXECUCAO.md sumiu ({}): {e}", doc.display()));
    assert!(
        txt.contains("Proibido comando de busca extensiva"),
        "o documento da regra R1 perdeu a frase da regra"
    );
    assert!(
        txt.contains("RTRV-ALM-ALL"),
        "o documento da regra R1 perdeu a exceção medida (RTRV-ALM-ALL)"
    );
}

#[test]
fn codigo_nao_usa_comando_de_varredura_proibido() {
    let r = raiz();
    let mut arquivos = Vec::new();
    for sub in ["crates", "src-tauri/src", "ui/src"] {
        coletar(&r.join(sub), &mut arquivos);
    }

    let mut violacoes = Vec::new();
    for f in &arquivos {
        if f.file_name().and_then(|s| s.to_str()) == Some("regra_de_execucao.rs") {
            continue; // este próprio teste
        }
        let Ok(txt) = fs::read_to_string(f) else { continue };
        // Teste inline (`#[cfg(test)]`) não vai para produção: é onde se prova que a recusa
        // funciona, então pode citar o comando proibido como dado. Fora disso, não pode.
        let codigo = txt.split("#[cfg(test)]").next().unwrap_or("");
        for (i, linha) in codigo.lines().enumerate() {
            if linha.trim_start().starts_with("//") {
                continue; // documentação que explica a regra pode citar o comando
            }
            if linha.contains("ALM-ALL") {
                continue; // exceção medida: leitura de alarmes é leve
            }
            for p in PROIBIDOS {
                if linha.contains(p) {
                    violacoes.push(format!("{}:{}: {p}", f.display(), i + 1));
                }
            }
        }
    }

    assert!(
        violacoes.is_empty(),
        "regra R1 violada — comando de varredura proibido no código:\n{}",
        violacoes.join("\n")
    );
}

/// R2 é conduta de sessão (consultar a web antes de executar qualquer comando; sem pista, perguntar
/// ao dono). Não dá para provar por teste de código: o gate cobra que o texto permaneça nos dois
/// lugares lidos em toda sessão — o documento da regra e o `AGENTS.md`.
#[test]
fn regra_r2_esta_no_documento_e_no_agents() {
    let r = raiz();
    let doc = fs::read_to_string(r.join("docs/REGRAS-EXECUCAO.md")).expect("docs/REGRAS-EXECUCAO.md");
    let agents = fs::read_to_string(r.join("AGENTS.md")).expect("AGENTS.md na raiz do repo");

    for (nome, txt) in [("docs/REGRAS-EXECUCAO.md", &doc), ("AGENTS.md", &agents)] {
        assert!(
            txt.contains("R2 — Consultar na web antes de executar"),
            "{nome}: a regra R2 perdeu o título"
        );
        assert!(
            txt.contains("a web não der dica nem pista"),
            "{nome}: a regra R2 perdeu a condição de parar e perguntar ao dono"
        );
        assert!(
            txt.contains("prever"),
            "{nome}: a regra R2 perdeu o objetivo (prever o resultado do comando)"
        );
    }
}
