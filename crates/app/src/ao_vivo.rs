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
//! - **reconexão automática com freio**: só a queda de uma sessão **já autenticada** arma a
//!   reconexão, feita na próxima operação e **uma** vez. Falha de login (start, cadastro,
//!   "reconectar" ou a própria tentativa automática) nunca arma — login errado não se repete.

use crate::ne::{Aplicacao, Ne};
use gpon_cofre::{Cofre, ErroCofre, Segredo};
use gpon_nokia_cli::adaptador::AdaptadorA;
use gpon_nokia_cli::sessao::{comando_permitido, ErroCli, SessaoCli, TelnetCli};
use gpon_nokia_cli::transport::{CliConfig, CliTransport};
use gpon_tl1::sessao::{ErroTl1, SessaoTl1, TelnetTl1};
use gpon_tl1::transport::{Tl1Config, Tl1Transport};
use gpon_transport::{OltId, SourceId};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard};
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

/// As duas sessões autenticadas de um NE.
pub(crate) type Sessoes = (Box<dyn SessaoCli>, Option<Box<dyn SessaoTl1>>);

/// Abre as sessões: `(config, senha CLI, senha TL1)`. Os testes usam um de mentira.
pub(crate) type Abridor =
    Box<dyn Fn(&ConfigAoVivo, &str, Option<&str>) -> Result<Sessoes, String> + Send + Sync>;

pub(crate) fn abridor_real() -> Abridor {
    Box::new(|cfg, cli_senha, tl1_senha| {
        let cli =
            TelnetCli::conectar(&cfg.host, PORTA_CLI, &cfg.cli_usuario, cli_senha, TIMEOUT_LOGIN)
                .map_err(|e| format!("login CLI (telnet {PORTA_CLI}) falhou em {}: {e}", cfg.host))?;
        let tl1 = match (&cfg.tl1_usuario, tl1_senha) {
            (Some(usuario), Some(senha)) => {
                Some(Box::new(abrir_tl1(cfg, usuario, senha)?) as Box<dyn SessaoTl1>)
            }
            _ => None,
        };
        Ok((Box::new(cli) as Box<dyn SessaoCli>, tl1))
    })
}

/// Conecta com segredos em texto (usado no cadastro, antes de gravar no cofre).
pub(crate) fn conectar_com(
    abrir: &Abridor,
    cfg: &ConfigAoVivo,
    cli_senha: &str,
    tl1_senha: Option<&str>,
) -> Result<Ne, String> {
    let (cli, tl1) = abrir(cfg, cli_senha, tl1_senha)?;
    Ok(montar_ne(cfg, cli, tl1))
}

/// Conecta lendo os segredos do cofre (start do app e reconexões).
pub(crate) fn conectar(abrir: &Abridor, cfg: &ConfigAoVivo, cofre: &dyn Cofre) -> Result<Ne, String> {
    let cli_senha = cofre.ler(&cfg.ref_cli()).map_err(|e| e.to_string())?;
    let tl1_senha = match &cfg.tl1_usuario {
        Some(_) => Some(cofre.ler(&cfg.ref_tl1()).map_err(|e| e.to_string())?),
        None => None,
    };
    conectar_com(abrir, cfg, cli_senha.expor(), tl1_senha.as_ref().map(|s| s.expor()))
}

/// Estado de queda de **uma geração** de sessões de uma fonte.
#[derive(Default)]
pub(crate) struct Queda {
    /// `Some` = a sessão autenticada caiu e a tentativa automática ainda não foi gasta.
    pendente: Mutex<Option<String>>,
    /// Uma reconexão por vez: quem chega junto espera o resultado em vez de abrir outro login.
    vez: Mutex<()>,
}

fn travar<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Queda {
    fn marcar(&self, motivo: String) {
        travar(&self.pendente).get_or_insert(motivo);
    }

    fn pendente(&self) -> Option<String> {
        travar(&self.pendente).clone()
    }

    pub(crate) fn vez(&self) -> MutexGuard<'_, ()> {
        travar(&self.vez)
    }
}

/// Sessão CLI que avisa quando o transporte cai.
struct CliVigiada {
    sessao: Box<dyn SessaoCli>,
    queda: Arc<Queda>,
}

impl SessaoCli for CliVigiada {
    fn executar(&mut self, comando: &str) -> Result<String, ErroCli> {
        // Recusa da R1 não é queda; passado este filtro, erro da sessão é de entrada/saída.
        comando_permitido(comando)?;
        let erro = match self.sessao.executar(comando) {
            // O CLI sempre ecoa o comando: saída vazia é conexão encerrada ou muda.
            Ok(t) if !t.trim().is_empty() => return Ok(t),
            Ok(_) => ErroCli("o NE não respondeu (conexão encerrada ou muda)".into()),
            Err(e) => e,
        };
        self.queda.marcar(format!("a sessão CLI caiu ({erro})"));
        Err(erro)
    }
}

/// Sessão TL1 que avisa quando o transporte cai.
struct Tl1Vigiada {
    sessao: Box<dyn SessaoTl1>,
    queda: Arc<Queda>,
}

impl SessaoTl1 for Tl1Vigiada {
    fn executar(&mut self, linha: &str) -> Result<String, ErroTl1> {
        gpon_tl1::comando::recusar_varredura(linha).map_err(|e| ErroTl1(e.to_string()))?;
        let erro = match self.sessao.executar(linha) {
            Ok(t) if !t.trim().is_empty() => return Ok(t),
            Ok(_) => ErroTl1("o NE não respondeu (conexão encerrada ou muda)".into()),
            Err(e) => e,
        };
        self.queda.marcar(format!("a sessão TL1 caiu ({erro})"));
        Err(erro)
    }

    fn logar(&mut self, uid: &str, senha: &str) -> Result<(), ErroTl1> {
        self.sessao.logar(uid, senha)
    }

    fn encerrar(&mut self) {
        self.sessao.encerrar();
    }
}

/// O que o cofre tinha antes de uma troca (para desfazer).
pub(crate) type SegredosAnteriores = Vec<(String, Option<Segredo>)>;

/// Grava (`Some`) ou remove (`None`) cada referência, **tudo ou nada**: falhou uma, as já
/// alteradas voltam ao que eram. Remover o que não existe não é erro.
pub(crate) fn trocar_segredos(
    cofre: &dyn Cofre,
    novos: &[(String, Option<&str>)],
) -> Result<SegredosAnteriores, String> {
    let mut antes = SegredosAnteriores::new();
    for (referencia, _) in novos {
        match cofre.ler(referencia) {
            Ok(s) => antes.push((referencia.clone(), Some(s))),
            Err(ErroCofre::NaoEncontrado { .. }) => antes.push((referencia.clone(), None)),
            Err(e) => return Err(format!("cofre indisponível para {referencia}: {e}")),
        }
    }
    for (i, (referencia, novo)) in novos.iter().enumerate() {
        let feito = match novo {
            Some(senha) => cofre.guardar(referencia, &Segredo::novo(*senha)),
            None => match cofre.remover(referencia) {
                Err(ErroCofre::NaoEncontrado { .. }) => Ok(()),
                outro => outro,
            },
        };
        if let Err(e) = feito {
            repor_segredos(cofre, &antes[..i]);
            return Err(format!("cofre recusou {referencia}: {e}"));
        }
    }
    Ok(antes)
}

/// Desfaz [`trocar_segredos`] (melhor esforço: o cofre acabou de falhar ou o disco recusou).
pub(crate) fn repor_segredos(cofre: &dyn Cofre, antes: &[(String, Option<Segredo>)]) {
    for (referencia, segredo) in antes {
        let _ = match segredo {
            Some(s) => cofre.guardar(referencia, s),
            None => cofre.remover(referencia),
        };
    }
}

impl Aplicacao {
    /// Remove uma fonte ao vivo: segredos do cofre, cadastro em disco e sessões abertas.
    ///
    /// Falha no cofre ou no disco não altera nada (fonte, segredos e sessão ficam como estavam),
    /// então dá para repetir a remoção.
    pub fn remover_fonte_ao_vivo(&self, id: &str) -> Result<(), String> {
        let removida = {
            let mut lista =
                self.nes.write().map_err(|_| "lista de fontes envenenada".to_string())?;
            let pos = lista
                .iter()
                .position(|n| n.fonte.as_str() == id)
                .ok_or_else(|| format!("fonte desconhecida: {id}"))?;
            let cfg = lista[pos]
                .config
                .clone()
                .ok_or_else(|| format!("fonte '{id}' não é ao vivo (fixture embutida)"))?;
            let cofre = self.cofre.as_ref();
            let antes = trocar_segredos(cofre, &[(cfg.ref_cli(), None), (cfg.ref_tl1(), None)])?;
            if let Some(caminho) = self.caminho_fontes() {
                let restantes: Vec<ConfigAoVivo> = lista
                    .iter()
                    .filter(|n| n.fonte.as_str() != id)
                    .filter_map(|n| n.config.clone())
                    .collect();
                if let Err(e) = gravar_arquivo(&caminho, &restantes) {
                    repor_segredos(cofre, &antes);
                    return Err(e);
                }
            }
            lista.remove(pos)
        };
        // Fora da trava da lista. Operação em curso segura o `Arc` e fecha ao terminar.
        drop(removida);
        Ok(())
    }

    /// Fonte cuja sessão caiu passa a `conectada=false` (solta as sessões; **não** toca na rede).
    pub(crate) fn rebaixar_caidas(&self) {
        let caiu = |n: &Arc<Ne>| n.conectada() && n.queda.pendente().is_some();
        if !self.nes.read().is_ok_and(|l| l.iter().any(caiu)) {
            return;
        }
        let Ok(mut lista) = self.nes.write() else {
            return;
        };
        for ne in lista.iter_mut() {
            let (Some(cfg), Some(motivo)) = (&ne.config, ne.queda.pendente()) else {
                continue;
            };
            if ne.conectada() {
                let mut sem = ne_sem_sessao(cfg, motivo);
                sem.queda = Arc::clone(&ne.queda);
                *ne = Arc::new(sem);
            }
        }
    }

    /// Gasta a tentativa automática, se houver, e devolve o estado atual da fonte.
    pub(crate) fn religar_se_caiu(&self, ne: Arc<Ne>) -> Result<Arc<Ne>, String> {
        let Some(cfg) = ne.config.as_ref().filter(|_| !ne.conectada()) else {
            return Ok(ne);
        };
        let _vez = ne.queda.vez();
        let pendente = travar(&ne.queda.pendente).take();
        if let Some(queda) = pendente {
            let novo = conectar(&self.abridor, cfg, self.cofre.as_ref()).unwrap_or_else(|e| {
                ne_sem_sessao(cfg, format!("{queda}; a reconexão automática falhou: {e}"))
            });
            // Só substitui a mesma geração: fonte removida ou recadastrada no meio fica como está.
            if let Ok(mut lista) = self.nes.write() {
                if let Some(atual) = lista.iter_mut().find(|n| Arc::ptr_eq(&n.queda, &ne.queda)) {
                    *atual = Arc::new(novo);
                }
            }
        }
        self.ne_atual(ne.fonte.as_str())
    }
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
    let queda: Arc<Queda> = Arc::default();
    let cli = Box::new(CliVigiada { sessao: cli, queda: Arc::clone(&queda) });
    let tl1 = tl1.map(|sessao| {
        let vigiada = Box::new(Tl1Vigiada { sessao, queda: Arc::clone(&queda) });
        Tl1Transport::novo(Tl1Config::novo(&cfg.id, &cfg.olt_id, &cfg.host), vigiada)
    });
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
        queda,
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
        queda: Arc::default(),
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

    // ---------- sessões de mentira: cadastro, remoção e reconexão ----------

    use crate::ne::{pons_de, FonteDto};
    use gpon_cofre::CofreEmMemoria;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Default)]
    struct Roteiro {
        chamadas: Vec<String>,
        /// Login falha com este texto.
        falha_login: Option<String>,
        /// A próxima leitura falha como se a conexão tivesse caído.
        derrubar: bool,
        /// A próxima leitura volta vazia (EOF no `TelnetCli`).
        vazio: bool,
    }

    type Compartilhado = Arc<Mutex<Roteiro>>;

    struct CliFalsa(Compartilhado);

    impl SessaoCli for CliFalsa {
        fn executar(&mut self, comando: &str) -> Result<String, ErroCli> {
            let mut r = travar(&self.0);
            r.chamadas.push("ler".into());
            if std::mem::take(&mut r.derrubar) {
                return Err(ErroCli("ler: conexão reiniciada".into()));
            }
            if std::mem::take(&mut r.vazio) {
                return Ok(String::new());
            }
            Ok(format!("{comando}\nOLT>#"))
        }
    }

    impl Drop for CliFalsa {
        fn drop(&mut self) {
            travar(&self.0).chamadas.push("fechou".into());
        }
    }

    /// Cofre em memória que pode recusar a remoção da referência TL1.
    #[derive(Default)]
    struct CofreTeimoso {
        dentro: CofreEmMemoria,
        recusar_tl1: Arc<AtomicBool>,
    }

    impl Cofre for CofreTeimoso {
        fn guardar(&self, r: &str, s: &Segredo) -> Result<(), ErroCofre> {
            self.dentro.guardar(r, s)
        }
        fn ler(&self, r: &str) -> Result<Segredo, ErroCofre> {
            self.dentro.ler(r)
        }
        fn existe(&self, r: &str) -> bool {
            self.dentro.existe(r)
        }
        fn remover(&self, r: &str) -> Result<(), ErroCofre> {
            if r.ends_with("/tl1") && self.recusar_tl1.load(Ordering::SeqCst) {
                return Err(ErroCofre::FalhaDoSistema {
                    referencia: r.into(),
                    motivo: "política".into(),
                });
            }
            self.dentro.remover(r)
        }
    }

    const ID: &str = "ne-lab-1";
    const REF_CLI: &str = "cofre://nokia-cli/ne-lab-1/cli";
    const REF_TL1: &str = "cofre://nokia-cli/ne-lab-1/tl1";

    struct Banca {
        app: Aplicacao,
        roteiro: Compartilhado,
        recusar_tl1: Arc<AtomicBool>,
        pasta: PathBuf,
    }

    impl Drop for Banca {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.pasta);
        }
    }

    impl Banca {
        fn nova(nome: &str) -> Self {
            let pasta =
                std::env::temp_dir().join(format!("gpon-vivo-{nome}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&pasta);
            let cofre = CofreTeimoso::default();
            let recusar_tl1 = Arc::clone(&cofre.recusar_tl1);
            let roteiro: Compartilhado = Arc::default();
            let mut app = Aplicacao::carregar(Box::new(cofre));
            let r = Arc::clone(&roteiro);
            app.abridor = Box::new(move |_cfg, _cli, _tl1| {
                let mut dentro = travar(&r);
                dentro.chamadas.push("login".into());
                if let Some(e) = dentro.falha_login.clone() {
                    return Err(e);
                }
                Ok((Box::new(CliFalsa(Arc::clone(&r))) as Box<dyn SessaoCli>, None))
            });
            app.definir_dir_dados(pasta.clone());
            Banca { app, roteiro, recusar_tl1, pasta }
        }

        fn cadastrar(&self, e: FonteAoVivoEntrada) -> FonteDto {
            self.app.adicionar_fonte_ao_vivo(e).unwrap()
        }

        fn ler_do_ne(&self) -> Result<usize, String> {
            pons_de(&self.app, ID, "olt-7360-1").map(|p| p.len())
        }

        fn estado(&self) -> (bool, String) {
            let ne = self.app.nes().into_iter().find(|n| n.fonte.as_str() == ID).unwrap();
            (ne.conectada(), ne.motivo_sem_sessao.clone().unwrap_or_default())
        }

        /// Devolve e zera o registro.
        fn chamadas(&self) -> Vec<String> {
            std::mem::take(&mut travar(&self.roteiro).chamadas)
        }

        fn no_disco(&self) -> Vec<ConfigAoVivo> {
            ler_arquivo(&self.pasta.join("fontes_ao_vivo.json")).unwrap()
        }

        fn segredo(&self, referencia: &str) -> Option<String> {
            self.app.cofre.ler(referencia).ok().map(|s| s.expor().to_string())
        }
    }

    /// R1: a busca em todas as OLTs não gasta login, nem a reconexão automática pendente.
    #[test]
    fn busca_geral_com_sessao_caida_nao_abre_login() {
        let b = Banca::nova("busca-geral");
        b.cadastrar(entrada());
        travar(&b.roteiro).derrubar = true;
        assert!(b.ler_do_ne().is_err());
        b.chamadas();

        let r = crate::ne::busca_em_todas_de(&b.app, "sn", "ALCL:0000AAAA").unwrap();
        let fora = r.nao_consultadas.iter().find(|n| n.fonte.id == ID).expect("listada à parte");
        assert!(fora.motivo.contains("a sessão CLI caiu"), "{}", fora.motivo);
        let chamadas = b.chamadas();
        assert!(!chamadas.iter().any(|c| c == "login" || c == "ler"), "{chamadas:?}");
    }

    #[test]
    fn remover_fonte_tira_config_segredos_e_sessao() {
        let b = Banca::nova("remover");
        b.cadastrar(entrada());
        assert_eq!(b.chamadas(), ["login"]);

        b.app.remover_fonte_ao_vivo(ID).unwrap();
        assert_eq!(b.chamadas(), ["fechou"]);
        assert!(b.app.nes().iter().all(|n| n.fonte.as_str() != ID));
        assert!(b.no_disco().is_empty());
        assert_eq!((b.segredo(REF_CLI), b.segredo(REF_TL1)), (None, None));

        let e = b.app.remover_fonte_ao_vivo(ID).unwrap_err();
        assert!(e.contains("desconhecida"), "{e}");
        let fixture = b.app.nes()[0].fonte.as_str().to_string();
        let e = b.app.remover_fonte_ao_vivo(&fixture).unwrap_err();
        assert!(e.contains("fixture"), "{e}");
    }

    #[test]
    fn remocao_recusada_pelo_cofre_nao_muda_nada() {
        let b = Banca::nova("teimoso");
        b.cadastrar(entrada());
        b.chamadas();
        b.recusar_tl1.store(true, Ordering::SeqCst);

        let e = b.app.remover_fonte_ao_vivo(ID).unwrap_err();
        assert!(e.contains("cofre recusou"), "{e}");
        // O segredo CLI, já removido, voltou; config e sessão intactas.
        assert_eq!(b.segredo(REF_CLI).as_deref(), Some("segredo-cli"));
        assert_eq!(b.segredo(REF_TL1).as_deref(), Some("segredo-tl1"));
        assert_eq!(b.no_disco().len(), 1);
        assert!(b.estado().0);
        assert!(b.chamadas().is_empty());

        b.recusar_tl1.store(false, Ordering::SeqCst);
        b.app.remover_fonte_ao_vivo(ID).unwrap();
        assert!(b.no_disco().is_empty());
    }

    #[test]
    fn recadastrar_o_mesmo_id_substitui_config_e_segredos() {
        let b = Banca::nova("editar");
        b.cadastrar(entrada());
        b.chamadas();

        let nova = || FonteAoVivoEntrada {
            host: "10.0.0.12".into(),
            cli_senha: "nova-cli".into(),
            tl1_usuario: None,
            tl1_senha: None,
            ..entrada()
        };
        travar(&b.roteiro).falha_login = Some("login recusado".into());
        assert!(b.app.adicionar_fonte_ao_vivo(nova()).is_err());
        assert_eq!(b.segredo(REF_CLI).as_deref(), Some("segredo-cli"));
        assert_eq!(b.no_disco()[0].host, "10.0.0.11");
        assert_eq!(b.chamadas(), ["login"]);

        travar(&b.roteiro).falha_login = None;
        assert!(b.cadastrar(nova()).conectada);
        // Autentica antes de soltar a sessão antiga.
        assert_eq!(b.chamadas(), ["login", "fechou"]);
        let disco = b.no_disco();
        assert_eq!((disco.len(), disco[0].host.as_str()), (1, "10.0.0.12"));
        assert_eq!(b.app.nes().iter().filter(|n| n.fonte.as_str() == ID).count(), 1);
        assert_eq!(b.segredo(REF_CLI).as_deref(), Some("nova-cli"));
        assert_eq!(b.segredo(REF_TL1), None);
    }

    #[test]
    fn queda_reconecta_uma_vez_na_proxima_operacao() {
        let b = Banca::nova("queda");
        b.cadastrar(entrada());
        b.chamadas();

        travar(&b.roteiro).derrubar = true;
        let e = b.ler_do_ne().unwrap_err();
        assert!(e.contains("conexão reiniciada"), "{e}");
        // Listar o estado não abre sessão: só solta a que caiu.
        let (conectada, motivo) = b.estado();
        assert!(!conectada && motivo.contains("CLI caiu"), "{motivo}");
        assert_eq!(b.chamadas(), ["ler", "fechou"]);

        b.ler_do_ne().unwrap();
        assert_eq!(b.chamadas(), ["login", "ler"]);
        assert_eq!(b.estado(), (true, String::new()));

        // Saída vazia (conexão encerrada pelo NE) também é queda.
        travar(&b.roteiro).vazio = true;
        assert!(b.ler_do_ne().is_err());
        b.ler_do_ne().unwrap();
        assert_eq!(b.chamadas(), ["ler", "fechou", "login", "ler"]);
    }

    #[test]
    fn reconexao_que_falha_nao_se_repete() {
        // Vale para transporte e para senha que passou a ser recusada.
        for (nome, falha) in [("rede", "conectar: sem rota"), ("senha", "login recusado pelo NE")] {
            let b = Banca::nova(nome);
            b.cadastrar(entrada());
            travar(&b.roteiro).derrubar = true;
            assert!(b.ler_do_ne().is_err());
            travar(&b.roteiro).falha_login = Some(falha.into());
            b.chamadas();

            let e = b.ler_do_ne().unwrap_err();
            assert!(e.contains("sem sessão") && e.contains(falha), "{e}");
            assert!(b.ler_do_ne().is_err());
            assert!(b.ler_do_ne().is_err());
            let (conectada, motivo) = b.estado();
            assert!(!conectada && motivo.contains(falha), "{motivo}");
            assert_eq!(b.chamadas(), ["fechou", "login"]);

            // "reconectar" continua valendo: um login.
            travar(&b.roteiro).falha_login = None;
            assert!(b.app.reconectar_fonte_ao_vivo(ID).unwrap().conectada);
            assert_eq!(b.chamadas(), ["login"]);
        }
    }

    #[test]
    fn vigia_marca_queda_de_entrada_e_saida_e_ignora_recusa_da_r1() {
        let queda: Arc<Queda> = Arc::default();
        let mut cli = CliVigiada { sessao: Box::new(CliFalsa(Arc::default())), queda: queda.clone() };
        assert!(cli.executar("show equipment ont status pon 1/1/1/*").is_err());
        assert_eq!(queda.pendente(), None);

        // Sem resposta roteirizada, a sessão TL1 de teste falha como uma conexão perdida.
        let sessao = Box::new(gpon_tl1::sessao::SessaoTl1Roteirizada::nova(&[]));
        let mut tl1 = Tl1Vigiada { sessao, queda: queda.clone() };
        assert!(tl1.executar("RTRV-HDR:::1;").is_err());
        assert!(queda.pendente().unwrap().contains("TL1 caiu"));
    }

    #[test]
    fn login_recusado_no_start_nao_tenta_sozinho() {
        let b = Banca::nova("start");
        gravar_arquivo(&b.pasta.join("fontes_ao_vivo.json"), &[entrada().config().unwrap()])
            .unwrap();
        b.app.cofre.guardar(REF_CLI, &Segredo::novo("x")).unwrap();
        b.app.cofre.guardar(REF_TL1, &Segredo::novo("y")).unwrap();
        travar(&b.roteiro).falha_login = Some("login recusado pelo NE".into());
        b.app.carregar_fontes_ao_vivo();

        assert!(b.ler_do_ne().is_err());
        assert!(b.ler_do_ne().is_err());
        assert!(!b.estado().0);
        assert_eq!(b.chamadas(), ["login"]);
    }
}
