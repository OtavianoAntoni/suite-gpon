//! **Manifesto de capacidades** do módulo (SPEC §3.1) — o `capabilities.toml` versionado no repo.
//!
//! Dois eixos diferentes, de propósito (SPEC §3.1 x §1.3):
//! - **evidência** (`E`/`P`/`?`/`—`) mora em [`crate::ops`] — é medição, não muda por decisão;
//! - **nível de capacidade** (`read_only` | `read_write` | `experimental`) mora aqui — é declaração
//!   do adaptador, revisável em code review.
//!
//! O parser é próprio e **std-only**: o crate não ganha dependência (`toml`/`serde`) só para ler um
//! arquivo de ~30 seções — o teste continua rodando offline. O subconjunto aceito é o que o
//! arquivo usa: `[seção]`, `chave = "texto"`, `chave = ["a", "b"]` e `# comentário`. Qualquer coisa
//! fora disso é **erro**, não é ignorada: chave desconhecida em seção conhecida também falha.

use crate::ops::{Module, OPS};
use std::collections::BTreeMap;

/// Nível de capacidade declarado (SPEC §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nivel {
    /// Só leitura: a operação não altera o NE.
    ReadOnly,
    /// Escrita validada em campo.
    ReadWrite,
    /// Existe, mas **não validada em campo** → selo + confirmação dupla na UI (§3.1, regra 2).
    Experimental,
}

impl Nivel {
    pub fn parse(s: &str) -> Result<Nivel, String> {
        match s.trim() {
            "read_only" => Ok(Nivel::ReadOnly),
            "read_write" => Ok(Nivel::ReadWrite),
            "experimental" => Ok(Nivel::Experimental),
            outro => Err(format!("nível desconhecido: {outro:?} (use read_only|read_write|experimental)")),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Nivel::ReadOnly => "read_only",
            Nivel::ReadWrite => "read_write",
            Nivel::Experimental => "experimental",
        }
    }
}

/// Seção `[module]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuloDecl {
    pub id: String,
    pub vendor: String,
    pub family: String,
    pub level: Nivel,
    pub evidence: String,
}

/// Seção `[operations.<id>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpDecl {
    pub level: Nivel,
    pub evidence: String,
    pub preconditions: Vec<String>,
}

/// Manifesto completo de um módulo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifesto {
    pub modulo: ModuloDecl,
    pub operacoes: BTreeMap<String, OpDecl>,
}

impl Manifesto {
    /// Manifesto embutido do módulo piloto (A, Nokia 5520 AMS).
    ///
    /// `expect` é intencional: manifesto que não parseia é bug de build, não de ambiente — e o
    /// teste `manifesto_embutido_parseia` roda no CI.
    pub fn embutido() -> Manifesto {
        Manifesto::parse(include_str!("../capabilities.toml"))
            .expect("capabilities.toml do módulo A inválido")
    }

    pub fn de(&self, op: &str) -> Option<&OpDecl> {
        self.operacoes.get(op)
    }

    /// `true` se a operação é declarada como escrita nesta módulo.
    pub fn e_escrita(&self, op: &str) -> bool {
        matches!(self.de(op).map(|d| d.level), Some(Nivel::ReadWrite | Nivel::Experimental))
    }

    pub fn e_experimental(&self, op: &str) -> bool {
        matches!(self.de(op).map(|d| d.level), Some(Nivel::Experimental))
    }

    /// Módulo do manifesto, resolvido contra o enum do domínio (`None` = tag desconhecida).
    pub fn module(&self) -> Option<Module> {
        Module::ALL.into_iter().find(|m| m.tag() == self.modulo.id)
    }

    /// Operações declaradas, em ordem de tabela canônica (é a ordem da UI/matriz).
    pub fn operacoes_ordenadas(&self) -> Vec<(&'static str, &OpDecl)> {
        OPS.iter()
            .filter_map(|o| self.operacoes.get(o.id).map(|d| (o.id, d)))
            .collect()
    }

    pub fn parse(texto: &str) -> Result<Manifesto, String> {
        let mut modulo: Option<ModuloDecl> = None;
        let mut operacoes: BTreeMap<String, OpDecl> = BTreeMap::new();
        let mut secao: Secao = Secao::Nenhuma;

        for (n, bruta) in texto.lines().enumerate() {
            let linha = sem_comentario(bruta).trim().to_string();
            if linha.is_empty() {
                continue;
            }
            let erro = |msg: String| format!("linha {}: {msg} (conteúdo: {bruta:?})", n + 1);

            if let Some(resto) = linha.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                let resto = resto.trim();
                if resto == "module" {
                    secao = Secao::Modulo;
                } else if let Some(id) = resto.strip_prefix("operations.") {
                    let id = desaspas(id.trim());
                    if id.is_empty() {
                        return Err(erro("seção [operations.] sem id de operação".into()));
                    }
                    if operacoes.contains_key(&id) {
                        return Err(erro(format!("operação repetida no manifesto: {id}")));
                    }
                    operacoes.insert(
                        id.clone(),
                        OpDecl { level: Nivel::ReadOnly, evidence: String::new(), preconditions: Vec::new() },
                    );
                    secao = Secao::Operacao(id);
                } else {
                    return Err(erro(format!("seção desconhecida: [{resto}]")));
                }
                continue;
            }

            let Some((chave, valor)) = linha.split_once('=') else {
                return Err(erro("linha sem '=' e fora de seção".into()));
            };
            let chave = chave.trim();
            let valor = valor.trim();

            match &secao {
                Secao::Nenhuma => {
                    return Err(erro(format!("chave {chave:?} antes de qualquer seção")));
                }
                Secao::Modulo => {
                    let m = modulo.get_or_insert(ModuloDecl {
                        id: String::new(),
                        vendor: String::new(),
                        family: String::new(),
                        level: Nivel::ReadOnly,
                        evidence: String::new(),
                    });
                    match chave {
                        "id" => m.id = texto_de(valor).map_err(|e| erro(e))?,
                        "vendor" => m.vendor = texto_de(valor).map_err(|e| erro(e))?,
                        "family" => m.family = texto_de(valor).map_err(|e| erro(e))?,
                        "evidence" => m.evidence = texto_de(valor).map_err(|e| erro(e))?,
                        "level" => {
                            m.level = Nivel::parse(&texto_de(valor).map_err(|e| erro(e))?)
                                .map_err(|e| erro(e))?
                        }
                        outra => return Err(erro(format!("chave desconhecida em [module]: {outra}"))),
                    }
                }
                Secao::Operacao(id) => {
                    let decl = operacoes.get_mut(id).expect("seção de operação sempre existe");
                    match chave {
                        "level" => {
                            decl.level = Nivel::parse(&texto_de(valor).map_err(|e| erro(e))?)
                                .map_err(|e| erro(e))?
                        }
                        "evidence" => decl.evidence = texto_de(valor).map_err(|e| erro(e))?,
                        "preconditions" => decl.preconditions = lista_de(valor).map_err(|e| erro(e))?,
                        outra => return Err(erro(format!("chave desconhecida em [operations.{id}]: {outra}"))),
                    }
                }
            }
        }

        let modulo = modulo.ok_or_else(|| "manifesto sem seção [module]".to_string())?;
        if modulo.id.is_empty() {
            return Err("manifesto sem [module].id".into());
        }
        Ok(Manifesto { modulo, operacoes })
    }
}

enum Secao {
    Nenhuma,
    Modulo,
    Operacao(String),
}

/// Tira `# comentário` que esteja **fora** de aspas.
fn sem_comentario(linha: &str) -> &str {
    let mut dentro = false;
    for (i, c) in linha.char_indices() {
        match c {
            '"' => dentro = !dentro,
            '#' if !dentro => return &linha[..i],
            _ => {}
        }
    }
    linha
}

fn desaspas(s: &str) -> String {
    s.strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .unwrap_or(s)
        .to_string()
}

fn texto_de(valor: &str) -> Result<String, String> {
    valor
        .strip_prefix('"')
        .and_then(|r| r.strip_suffix('"'))
        .map(|s| s.to_string())
        .ok_or_else(|| format!("esperava texto entre aspas, veio {valor:?}"))
}

fn lista_de(valor: &str) -> Result<Vec<String>, String> {
    let dentro = valor
        .strip_prefix('[')
        .and_then(|r| r.strip_suffix(']'))
        .ok_or_else(|| format!("esperava lista [..], veio {valor:?}"))?;
    if dentro.trim().is_empty() {
        return Ok(Vec::new());
    }
    dentro.split(',').map(|p| texto_de(p.trim())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{by_id, serviceable_by, Evidence};
    use std::collections::BTreeSet;

    /// Operações de **escrita** declaradas em A. Nenhuma foi executada em NE real
    /// (docs/DECISOES.md, 23/12/2026) — por isso todas são `experimental`.
    const ESCRITAS_EM_A: [&str; 9] = [
        "ack_alarm/clear_alarm",
        "authorize_onu",
        "deauthorize_onu",
        "reset_onu",
        "set_onu_description",
        "add_service",
        "upgrade_ont_firmware",
        "batch_upgrade",
        "backup_ne/restore_ne",
    ];

    #[test]
    fn manifesto_embutido_parseia_e_e_do_modulo_a() {
        let m = Manifesto::embutido();
        assert_eq!(m.modulo.id, "A");
        assert_eq!(m.modulo.vendor, "Nokia");
        assert_eq!(m.module(), Some(Module::A));
        assert_eq!(m.modulo.level, Nivel::ReadOnly, "v1 é leitura: nada validado como read_write");
        assert!(!m.modulo.evidence.is_empty());
    }

    #[test]
    fn cobertura_do_manifesto_iguala_o_que_a_evidencia_de_a_permite() {
        // Critério §7.3 (`capabilities_coverage_test.rs`): o manifesto cobre exatamente as
        // operações que a coluna A da §1.3 declara utilizáveis — nem uma a mais, nem a menos.
        let m = Manifesto::embutido();
        let do_manifesto: BTreeSet<&str> = m.operacoes.keys().map(String::as_str).collect();
        let utilizaveis: BTreeSet<&str> = serviceable_by(Module::A).map(|o| o.id).collect();
        assert_eq!(do_manifesto, utilizaveis, "manifesto x evidência de A (SPEC §3.1)");
        assert_eq!(do_manifesto.len(), 30, "33 canônicas − 3 sem evidência em A");
    }

    #[test]
    fn nenhuma_operacao_do_manifesto_vem_sem_evidencia_medida() {
        // `capabilities_evidence_test.rs` (§3.1): citar operação sem evidência é venda casada.
        let m = Manifesto::embutido();
        for (id, decl) in &m.operacoes {
            let op = by_id(id).unwrap_or_else(|| panic!("manifesto cita operação fora da §1.3: {id}"));
            assert_ne!(
                op.evidence.of(Module::A),
                Evidence::None,
                "{id}: manifesto declara capacidade que a coluna A não tem"
            );
            assert!(!decl.evidence.trim().is_empty(), "{id}: evidência vazia no manifesto");
        }
        // As 3 sem evidência em A continuam fora do manifesto.
        for id in ["create_profile/delete_profile/apply_profile", "remove_service", "cancel_task"] {
            assert!(m.de(id).is_none(), "{id} não tem evidência em A — não pode estar no manifesto");
        }
    }

    #[test]
    fn toda_escrita_declarada_e_experimental_e_nenhuma_leitura_e() {
        let m = Manifesto::embutido();
        let escritas: BTreeSet<&str> = m
            .operacoes
            .iter()
            .filter(|(_, d)| d.level != Nivel::ReadOnly)
            .map(|(id, _)| id.as_str())
            .collect();
        let esperado: BTreeSet<&str> = ESCRITAS_EM_A.into_iter().collect();
        assert_eq!(escritas, esperado, "conjunto de escritas declaradas em A");
        for id in ESCRITAS_EM_A {
            assert!(m.e_experimental(id), "{id}: escrita não executada em campo é experimental (§3.1)");
        }
    }

    #[test]
    fn parser_recusa_chave_desconhecida_e_nivel_invalido() {
        let base = "[module]\nid = \"A\"\n";
        assert!(Manifesto::parse(base).is_ok());
        assert!(Manifesto::parse(&format!("{base}cor = \"azul\"\n")).is_err());
        assert!(Manifesto::parse(&format!("{base}level = \"leitura\"\n")).is_err());
        assert!(Manifesto::parse("id = \"A\"\n").is_err(), "chave antes de seção");
        assert!(Manifesto::parse("[modulo]\nid = \"A\"\n").is_err(), "seção desconhecida");
    }

    #[test]
    fn parser_le_operacao_com_barra_entre_aspas_e_preconditions() {
        let t = "[module]\nid = \"A\"\n[operations.\"ack_alarm/clear_alarm\"]\nlevel = \"experimental\"\nevidence = \"provavel\"\npreconditions = [\"permissao\", \"alarme ativo\"]\n";
        let m = Manifesto::parse(t).expect("parse");
        let d = m.de("ack_alarm/clear_alarm").expect("op");
        assert_eq!(d.level, Nivel::Experimental);
        assert_eq!(d.preconditions, vec!["permissao".to_string(), "alarme ativo".to_string()]);
        assert!(m.de("alarm").is_none());
    }

    #[test]
    fn ordem_das_operacoes_do_manifesto_segue_a_tabela_canonica() {
        let m = Manifesto::embutido();
        let ids: Vec<&str> = m.operacoes_ordenadas().iter().map(|(id, _)| *id).collect();
        let mut ordenado = ids.clone();
        ordenado.sort_by_key(|id| by_id(id).map(|o| o.n).unwrap_or(u8::MAX));
        assert_eq!(ids, ordenado, "a matriz/UI mostra na ordem da §1.3");
    }
}
