//! Fonte **ao vivo** (NE Nokia 7360): cadastro, cofre e as duas sessões.
//!
//! Regras que este módulo faz valer:
//! - **segredo só no cofre** (`gpon-cofre`): o arquivo em disco guarda host, usuário e ids — nunca
//!   a senha. As referências são `cofre://nokia-cli/<id>/cli` e `…/tl1`.
//! - **um login por sessão, não por comando**: cada login CLI gera alarme major no AMS
//!   (`Successful Management login … Type: CLI`, medido em 23/12/2026) e login errado impõe
//!   cool-down de ~4 min. As sessões abrem no cadastro e são reusadas.
//! - **CLI (telnet 23) para listar; TL1 (telnet 1023) para `get_onu` e `list_alarms`** — o
//!   "um canal por operação" da decisão de 23/12/2026. Sem credencial TL1, essas duas operações
//!   degradam para `NaoSuportado` em vez de cair em comando sem evidência.

use crate::ne::Ne;
use gpon_cofre::Cofre;
use gpon_nokia_cli::adaptador::AdaptadorA;
use gpon_nokia_cli::sessao::{SessaoCli, TelnetCli};
use gpon_nokia_cli::transport::{CliConfig, CliTransport};
use gpon_tl1::sessao::{SessaoTl1, TelnetTl1};
use gpon_tl1::transport::{Tl1Config, Tl1Transport};
use gpon_transport::{OltId, SourceId};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Portas medidas em 23/12/2026 no 7360 FX-8 de campo (SSH 22 morre em `no acceptable host key`).
pub const PORTA_CLI: u16 = 23;
pub const PORTA_TL1: u16 = 1023;

const TIMEOUT_LOGIN: Duration = Duration::from_secs(20);

/// O que fica em disco (`fontes_ao_vivo.json`) — **sem segredo**.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConfigAoVivo {
    pub id: String,
    pub rotulo: String,
    pub host: String,
    pub olt_id: String,
    pub olt_modelo: String,
    pub cli_usuario: String,
    /// `None` = fonte cadastrada só com CLI: `get_onu`/`list_alarms` ficam `NaoSuportado`.
    #[serde(default)]
    pub tl1_usuario: Option<String>,
}

impl ConfigAoVivo {
    pub fn ref_cli(&self) -> String {
        format!("cofre://nokia-cli/{}/cli", self.id)
    }

    pub fn ref_tl1(&self) -> String {
        format!("cofre://nokia-cli/{}/tl1", self.id)
    }
}

/// Entrada da tela de cadastro — carrega os segredos em texto e **não** é serializada para disco.
#[derive(Debug, Deserialize)]
pub struct FonteAoVivoEntrada {
    pub id: String,
    pub rotulo: String,
    pub host: String,
    pub olt_id: String,
    #[serde(default)]
    pub olt_modelo: Option<String>,
    pub cli_usuario: String,
    pub cli_senha: String,
    #[serde(default)]
    pub tl1_usuario: Option<String>,
    #[serde(default)]
    pub tl1_senha: Option<String>,
}

/// `id` de fonte: entra na referência do cofre, por isso só aceita `[a-z0-9-_.]`.
/// Maiúscula vira minúscula; qualquer outro caractere é **recusado** (não "corrigido").
pub fn normalizar_id(bruto: &str) -> Result<String, String> {
    let id = bruto.trim().to_lowercase();
    if id.is_empty() {
        return Err("id da fonte vazio".into());
    }
    if id.len() > 40 {
        return Err("id da fonte longo demais (máx. 40 caracteres)".into());
    }
    if !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.')) {
        return Err(format!(
            "id inválido: {id:?} — use letras, números, '-', '_' ou '.' (vira referência do cofre)"
        ));
    }
    Ok(id)
}

fn texto_ou_erro(valor: &str, campo: &str) -> Result<String, String> {
    let v = valor.trim();
    if v.is_empty() {
        return Err(format!("campo obrigatório vazio: {campo}"));
    }
    Ok(v.to_string())
}

impl FonteAoVivoEntrada {
    /// Valida e devolve a config que vai para disco (sem segredo).
    pub fn config(&self) -> Result<ConfigAoVivo, String> {
        let tl1_usuario = self.tl1_usuario.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if tl1_usuario.is_some() && self.tl1_senha.as_deref().unwrap_or("").trim().is_empty() {
            return Err("TL1 tem usuário mas está sem senha".into());
        }
        if tl1_usuario.is_none() && !self.tl1_senha.as_deref().unwrap_or("").trim().is_empty() {
            return Err("TL1 tem senha mas está sem usuário".into());
        }
        Ok(ConfigAoVivo {
            id: normalizar_id(&self.id)?,
            rotulo: texto_ou_erro(&self.rotulo, "rótulo")?,
            host: texto_ou_erro(&self.host, "host")?,
            olt_id: texto_ou_erro(&self.olt_id, "id da OLT")?,
            olt_modelo: self
                .olt_modelo
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("7360 ISAM FX")
                .to_string(),
            cli_usuario: texto_ou_erro(&self.cli_usuario, "usuário do CLI")?,
            tl1_usuario: tl1_usuario.map(|s| s.to_string()),
        })
    }
}

/// Conecta com segredos em texto (usado no cadastro, antes de gravar no cofre).
pub fn conectar_com(cfg: &ConfigAoVivo, cli_senha: &str, tl1_senha: Option<&str>) -> Result<Ne, String> {
    let cli = TelnetCli::conectar(&cfg.host, PORTA_CLI, &cfg.cli_usuario, cli_senha, TIMEOUT_LOGIN)
        .map_err(|e| format!("login CLI (telnet {PORTA_CLI}) falhou em {}: {e}", cfg.host))?;
    let tl1 = match (&cfg.tl1_usuario, tl1_senha) {
        (Some(usuario), Some(senha)) => Some(abrir_tl1(cfg, usuario, senha)?),
        _ => None,
    };
    Ok(montar_ne(cfg, Box::new(cli), tl1.map(|s| Box::new(s) as Box<dyn SessaoTl1>)))
}

/// Conecta lendo os segredos do cofre (start do app e "reconectar").
pub fn conectar(cfg: &ConfigAoVivo, cofre: &dyn Cofre) -> Result<Ne, String> {
    let cli_senha = cofre.ler(&cfg.ref_cli()).map_err(|e| e.to_string())?;
    let tl1_senha = match &cfg.tl1_usuario {
        Some(_) => Some(cofre.ler(&cfg.ref_tl1()).map_err(|e| e.to_string())?),
        None => None,
    };
    conectar_com(cfg, cli_senha.expor(), tl1_senha.as_ref().map(|s| s.expor()))
}

fn abrir_tl1(cfg: &ConfigAoVivo, usuario: &str, senha: &str) -> Result<TelnetTl1, String> {
    let mut s = TelnetTl1::conectar(&cfg.host, PORTA_TL1, usuario, senha, TIMEOUT_LOGIN)
        .map_err(|e| format!("login TL1 (telnet {PORTA_TL1}) falhou em {}: {e}", cfg.host))?;
    // `ACT-USER` é o que habilita `RTRV-ONT` (sem ele: DENY PLNA, medido).
    s.logar(usuario, senha).map_err(|e| format!("sessão TL1 não autenticada em {}: {e}", cfg.host))?;
    Ok(s)
}

fn cli_config(cfg: &ConfigAoVivo) -> CliConfig {
    CliConfig {
        fonte: SourceId::novo(&cfg.id),
        olt: OltId::novo(&cfg.olt_id),
        rotulo_fonte: cfg.rotulo.clone(),
        host: cfg.host.clone(),
        vendor: "Nokia".into(),
        modelo: cfg.olt_modelo.clone(),
        sw_version: String::new(),
    }
}

fn montar_ne(cfg: &ConfigAoVivo, cli: Box<dyn SessaoCli>, tl1: Option<Box<dyn SessaoTl1>>) -> Ne {
    let tl1 = tl1.map(|s| Tl1Transport::novo(Tl1Config::novo(&cfg.id, &cfg.olt_id, &cfg.host), s));
    let transporte = AdaptadorA::novo(CliTransport::novo(cli_config(cfg), cli), tl1);
    Ne {
        fonte: SourceId::novo(&cfg.id),
        rotulo: cfg.rotulo.clone(),
        perfil: "nokia-7360-cli".into(),
        modelo: cfg.olt_modelo.clone(),
        host: cfg.host.clone(),
        protocolo: format!("telnet {PORTA_CLI} (CLI) + telnet {PORTA_TL1} (TL1)"),
        credencial_ref: cfg.ref_cli(),
        olt_ids: vec![OltId::novo(&cfg.olt_id)],
        ao_vivo: true,
        config: Some(cfg.clone()),
        transporte: Some(Box::new(transporte)),
        motivo_sem_sessao: None,
    }
}

/// NE cadastrado **sem sessão** (login falhou no start ou a sessão caiu): a tela mostra o motivo
/// e oferece reconectar — o cadastro não se perde por causa de um login.
pub fn ne_sem_sessao(cfg: &ConfigAoVivo, motivo: String) -> Ne {
    Ne {
        fonte: SourceId::novo(&cfg.id),
        rotulo: cfg.rotulo.clone(),
        perfil: "nokia-7360-cli".into(),
        modelo: cfg.olt_modelo.clone(),
        host: cfg.host.clone(),
        protocolo: format!("telnet {PORTA_CLI} (CLI) + telnet {PORTA_TL1} (TL1)"),
        credencial_ref: cfg.ref_cli(),
        olt_ids: vec![OltId::novo(&cfg.olt_id)],
        ao_vivo: true,
        config: Some(cfg.clone()),
        transporte: None,
        motivo_sem_sessao: Some(motivo),
    }
}

/// Lê `fontes_ao_vivo.json`. Arquivo ausente = lista vazia; JSON inválido = erro (não se
/// adivinha cadastro).
pub fn ler_arquivo(caminho: &std::path::Path) -> Result<Vec<ConfigAoVivo>, String> {
    match std::fs::read_to_string(caminho) {
        Ok(txt) => serde_json::from_str::<Vec<ConfigAoVivo>>(&txt)
            .map_err(|e| format!("{}: JSON inválido: {e}", caminho.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("não consegui ler {}: {e}", caminho.display())),
    }
}

/// Grava a lista (só config, sem segredo).
pub fn gravar_arquivo(caminho: &std::path::Path, cfgs: &[ConfigAoVivo]) -> Result<(), String> {
    if let Some(pai) = caminho.parent() {
        std::fs::create_dir_all(pai).map_err(|e| format!("criar {}: {e}", pai.display()))?;
    }
    let json = serde_json::to_string_pretty(cfgs).map_err(|e| e.to_string())?;
    std::fs::write(caminho, json).map_err(|e| format!("gravar {}: {e}", caminho.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entrada() -> FonteAoVivoEntrada {
        FonteAoVivoEntrada {
            id: "  NE-LAB-1 ".into(),
            rotulo: "NE lab".into(),
            host: "10.0.0.11".into(),
            olt_id: "olt-7360-1".into(),
            olt_modelo: None,
            cli_usuario: "isadmin".into(),
            cli_senha: "segredo-cli".into(),
            tl1_usuario: Some("SUPERUSER".into()),
            tl1_senha: Some("segredo-tl1".into()),
        }
    }

    #[test]
    fn id_vira_minusculo_e_entra_na_referencia_do_cofre() {
        let cfg = entrada().config().unwrap();
        assert_eq!(cfg.id, "ne-lab-1");
        assert_eq!(cfg.ref_cli(), "cofre://nokia-cli/ne-lab-1/cli");
        assert_eq!(cfg.ref_tl1(), "cofre://nokia-cli/ne-lab-1/tl1");
        assert!(gpon_cofre::referencia_valida(&cfg.ref_cli()));
        assert!(gpon_cofre::referencia_valida(&cfg.ref_tl1()));
    }

    #[test]
    fn id_com_caractere_estranho_e_recusado() {
        assert!(normalizar_id("ne lab").is_err());
        assert!(normalizar_id("ne/lab").is_err());
        assert!(normalizar_id("").is_err());
        assert_eq!(normalizar_id("ne.lab-2_a").unwrap(), "ne.lab-2_a");
    }

    #[test]
    fn tl1_meio_preenchido_e_recusado() {
        let mut e = entrada();
        e.tl1_usuario = Some("SUPERUSER".into());
        e.tl1_senha = Some("  ".into());
        assert!(e.config().unwrap_err().contains("sem senha"));

        let mut e = entrada();
        e.tl1_usuario = None;
        e.tl1_senha = Some("x".into());
        assert!(e.config().unwrap_err().contains("sem usuário"));
    }

    #[test]
    fn a_config_nao_carrega_segredo_em_arquivo() {
        let cfg = entrada().config().unwrap();
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(!json.contains("segredo"), "segredo vazou para o JSON: {json}");
        assert!(json.contains("\"host\":\"10.0.0.11\""));
    }

    #[test]
    fn arquivo_ida_e_volta() {
        let dir = std::env::temp_dir().join(format!("gpon-app-teste-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let caminho = dir.join("fontes_ao_vivo.json");
        assert!(ler_arquivo(&caminho).unwrap().is_empty(), "arquivo ausente = lista vazia");

        let cfg = entrada().config().unwrap();
        gravar_arquivo(&caminho, &[cfg.clone()]).unwrap();
        assert_eq!(ler_arquivo(&caminho).unwrap(), vec![cfg]);

        std::fs::write(&caminho, "{ isso não é json").unwrap();
        assert!(ler_arquivo(&caminho).unwrap_err().contains("JSON inválido"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
