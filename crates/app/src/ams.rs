//! Fonte **AMS** (servidor Nokia 5520, porta 9999): cadastro, cofre, sessão e as três leituras.
//!
//! Canal separado da fonte ao vivo por telnet ([`crate::ao_vivo`]): aqui a resposta vem do
//! **inventário do AMS**, não do NE, e a tela mostra a origem.
//!
//! Regras que este módulo faz valer:
//! - **segredo só no cofre** (`cofre://nokia-ams/<id>/senha`); `fontes_ams.json` guarda host,
//!   porta, usuário e a impressão do certificado — nunca a senha;
//! - **autentica antes de gravar**; credencial recusada não grava nada e **não se repete** (o AMS
//!   bloqueia a conta). Senha salva que passe a ser recusada fica marcada e só um novo cadastro
//!   (mesmo id) a destrava;
//! - **uma sessão por AMS** por execução: abre no cadastro ou no start e é reusada. Sem sessão,
//!   cada operação do operador faz **uma** tentativa de login com a senha do cofre (sem laço);
//!   recusa de senha bloqueia as próximas, recusa por limite de sessões não;
//! - **R1:** busca de ONT só dentro de uma OLT escolhida (`neId`), salvo serial exato; as ONTs e o
//!   FDB de um NE saem de **uma** consulta com teto, presa àquele `neId`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, TryLockError};
use std::time::{Duration, Instant};

use ams_jmx::cliente::{self, Cliente, NeAms};
use ams_jmx::consulta::Achado;
use ams_jmx::lista::{LeituraNe, MacDoNe, OntDoNe, Posicao};
use ams_jmx::Erro;
use gpon_cofre::{Cofre, Segredo};
use serde::{Deserialize, Serialize};

use crate::ao_vivo::{normalizar_id, repor_segredos, trocar_segredos};
use crate::ne::Aplicacao;

pub const PORTA_AMS: u16 = cliente::PORTA;
const ARQUIVO: &str = "fontes_ams.json";
const ORIGEM: &str = "AMS";
/// Quanto a saída do app espera uma chamada em curso para ainda conseguir avisar o AMS.
const PRAZO_ENCERRAR: Duration = Duration::from_secs(3);

/// O que fica em disco — **sem segredo**.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConfigAms {
    pub id: String,
    pub rotulo: String,
    pub host: String,
    pub porta: u16,
    pub usuario: String,
    /// SHA-256 do certificado visto no cadastro; nas próximas conexões tem de ser o mesmo.
    #[serde(default)]
    pub certificado: Option<String>,
    /// O AMS recusou a senha guardada: não tentar de novo.
    #[serde(default)]
    pub recusada: bool,
    /// O que o AMS respondeu quando recusou a senha, para o diagnóstico sobreviver ao app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recusa: Option<String>,
}

impl ConfigAms {
    pub fn ref_senha(&self) -> String {
        format!("cofre://nokia-ams/{}/senha", self.id)
    }
}

/// Entrada da tela. Carrega a senha: **sem** `Debug`/`Serialize`, para não vazar em log.
#[derive(Deserialize)]
pub struct FonteAmsEntrada {
    pub id: String,
    pub rotulo: String,
    pub host: String,
    #[serde(default)]
    pub porta: Option<u16>,
    pub usuario: String,
    pub senha: String,
    /// Marcado pelo popup "Credenciais". Id repetido substitui o cadastro com ou sem ele.
    #[serde(default)]
    pub regravar: bool,
}

impl FonteAmsEntrada {
    fn config(&self) -> Result<ConfigAms, String> {
        let texto = |v: &str, campo: &str| {
            let v = v.trim();
            if v.is_empty() {
                Err(format!("campo obrigatório vazio: {campo}"))
            } else {
                Ok(v.to_string())
            }
        };
        if self.senha.is_empty() {
            return Err("campo obrigatório vazio: senha".into());
        }
        let porta = self.porta.unwrap_or(PORTA_AMS);
        if porta == 0 {
            return Err("porta inválida".into());
        }
        Ok(ConfigAms {
            id: normalizar_id(&self.id)?,
            rotulo: texto(&self.rotulo, "rótulo")?,
            host: texto(&self.host, "host")?,
            porta,
            usuario: texto(&self.usuario, "usuário")?,
            certificado: None,
            recusada: false,
            recusa: None,
        })
    }
}

/// O que o núcleo precisa de uma sessão AMS (os testes usam uma de mentira).
pub trait SessaoAms: Send {
    fn listar_nes(&mut self) -> Result<Vec<NeAms>, Erro>;
    fn buscar_serial(&mut self, ne_id: i64, serial: &str) -> Result<Vec<Achado>, Erro>;
    /// Serial exato em todo o servidor (sem escolher OLT): `findCustomers` sem `neIds`.
    fn buscar_serial_servidor(&mut self, serial: &str) -> Result<Vec<Achado>, Erro>;
    fn buscar_alias(&mut self, ne_id: i64, trecho: &str) -> Result<Vec<Achado>, Erro>;
    fn detalhar_ont(&mut self, moid: &str) -> Result<Vec<Achado>, Erro>;
    fn listar_onts_do_ne(&mut self, ne_id: i64) -> Result<LeituraNe<OntDoNe>, Erro>;
    fn listar_fdb_do_ne(&mut self, ne_id: i64) -> Result<LeituraNe<MacDoNe>, Erro>;
    /// `neId` do NE dono do agente (`elementNr` do `moid`).
    fn ne_do_agente(&mut self, element_nr: u32) -> Result<Option<i64>, Erro>;
    /// `false` = a conexão caiu; a sessão tem de ser descartada.
    fn viva(&self) -> bool;
    fn certificado(&self) -> String;
}

impl SessaoAms for Cliente {
    fn listar_nes(&mut self) -> Result<Vec<NeAms>, Erro> {
        Cliente::listar_nes(self)
    }
    fn buscar_serial(&mut self, ne_id: i64, serial: &str) -> Result<Vec<Achado>, Erro> {
        Cliente::buscar_serial(self, ne_id, serial)
    }
    fn buscar_serial_servidor(&mut self, serial: &str) -> Result<Vec<Achado>, Erro> {
        Cliente::buscar_serial_servidor(self, serial)
    }
    fn buscar_alias(&mut self, ne_id: i64, trecho: &str) -> Result<Vec<Achado>, Erro> {
        Cliente::buscar_alias(self, ne_id, trecho)
    }
    fn detalhar_ont(&mut self, moid: &str) -> Result<Vec<Achado>, Erro> {
        Cliente::detalhar_ont(self, moid)
    }
    fn listar_onts_do_ne(&mut self, ne_id: i64) -> Result<LeituraNe<OntDoNe>, Erro> {
        Cliente::listar_onts_do_ne(self, ne_id)
    }
    fn listar_fdb_do_ne(&mut self, ne_id: i64) -> Result<LeituraNe<MacDoNe>, Erro> {
        Cliente::listar_fdb_do_ne(self, ne_id)
    }
    fn ne_do_agente(&mut self, element_nr: u32) -> Result<Option<i64>, Erro> {
        Cliente::ne_do_agente(self, element_nr)
    }
    fn viva(&self) -> bool {
        Cliente::viva(self)
    }
    fn certificado(&self) -> String {
        Cliente::certificado(self).to_string()
    }
}

/// Abre uma sessão: `(config, senha)` → sessão autenticada.
pub type Conector =
    Box<dyn Fn(&ConfigAms, &str) -> Result<Box<dyn SessaoAms>, Erro> + Send + Sync>;

fn conector_real() -> Conector {
    Box::new(|cfg, senha| {
        let c = Cliente::conectar(
            &cfg.host,
            cfg.porta,
            &cfg.usuario,
            senha,
            cfg.certificado.as_deref(),
        )?;
        Ok(Box::new(c) as Box<dyn SessaoAms>)
    })
}

struct Situacao {
    cfg: ConfigAms,
    conectada: bool,
    motivo: Option<String>,
    /// Removida ou substituída: quem ainda a segurar não abre outra sessão.
    descartada: bool,
}

#[derive(Default)]
struct Conexao {
    sessao: Option<Box<dyn SessaoAms>>,
    /// Lista de OLTs da sessão atual (uma leitura por sessão).
    nes: Option<Vec<NeAms>>,
    /// `elementNr` → `neId` já perguntados nesta sessão.
    agentes: HashMap<u32, Option<i64>>,
    /// A sessão caiu e ainda não houve tentativa de reabrir (só muda o texto do erro).
    caiu: bool,
}

struct FonteAms {
    /// Trava curta: a tela lê o estado sem esperar uma chamada de rede em curso.
    situacao: RwLock<Situacao>,
    /// Uma chamada por vez na sessão.
    conexao: Mutex<Conexao>,
}

impl FonteAms {
    fn nova(cfg: ConfigAms, conexao: Conexao) -> Self {
        let conectada = conexao.sessao.is_some();
        FonteAms {
            situacao: RwLock::new(Situacao {
                cfg,
                conectada,
                motivo: None,
                descartada: false,
            }),
            conexao: Mutex::new(conexao),
        }
    }

    fn cfg(&self) -> ConfigAms {
        ler(&self.situacao).cfg.clone()
    }

    fn marcar(&self, conectada: bool, motivo: Option<String>) {
        let mut s = escrever(&self.situacao);
        s.conectada = conectada;
        s.motivo = motivo;
    }

    fn conexao(&self) -> MutexGuard<'_, Conexao> {
        self.conexao.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn dto(&self) -> FonteAmsDto {
        let s = ler(&self.situacao);
        FonteAmsDto {
            id: s.cfg.id.clone(),
            rotulo: s.cfg.rotulo.clone(),
            host: s.cfg.host.clone(),
            porta: s.cfg.porta,
            usuario: s.cfg.usuario.clone(),
            conectada: s.conectada,
            motivo: s.motivo.clone(),
        }
    }
}

fn ler<T>(t: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    t.read().unwrap_or_else(|e| e.into_inner())
}

fn escrever<T>(t: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    t.write().unwrap_or_else(|e| e.into_inner())
}

/// As fontes AMS do app.
pub struct FontesAms {
    fontes: RwLock<Vec<Arc<FonteAms>>>,
    /// Um cadastro por vez: dois juntos abririam duas sessões no mesmo AMS.
    cadastro: Mutex<()>,
    conector: Conector,
    /// O app está saindo: não se abre mais sessão.
    encerrado: AtomicBool,
}

impl Default for FontesAms {
    fn default() -> Self {
        Self::com_conector(conector_real())
    }
}

impl FontesAms {
    pub fn com_conector(conector: Conector) -> Self {
        FontesAms {
            fontes: RwLock::new(Vec::new()),
            cadastro: Mutex::new(()),
            conector,
            encerrado: AtomicBool::new(false),
        }
    }

    fn todas(&self) -> Vec<Arc<FonteAms>> {
        ler(&self.fontes).clone()
    }

    fn achar(&self, id: &str) -> Result<Arc<FonteAms>, String> {
        self.todas()
            .into_iter()
            .find(|f| ler(&f.situacao).cfg.id == id)
            .ok_or_else(|| format!("fonte AMS desconhecida: {id}"))
    }

    fn configs(&self) -> Vec<ConfigAms> {
        self.todas().iter().map(|f| f.cfg()).collect()
    }

    /// Abre a sessão de uma fonte já cadastrada, com a senha do cofre. **Uma** tentativa.
    fn abrir(&self, f: &FonteAms, conexao: &mut Conexao, cofre: &dyn Cofre) -> Result<(), String> {
        if ler(&f.situacao).descartada {
            return Err("fonte removida ou substituída".into());
        }
        let cfg = f.cfg();
        let tentativa = if cfg.recusada {
            let resposta = match &cfg.recusa {
                Some(r) => format!(". Resposta do AMS: {r}"),
                None => String::new(),
            };
            Err(format!(
                "o AMS já recusou a senha guardada; informe a senha certa em \"Credenciais\" \
                 (repetir bloqueia a conta){resposta}"
            ))
        } else {
            match cofre.ler(&cfg.ref_senha()) {
                Err(e) => Err(e.to_string()),
                Ok(senha) => (self.conector)(&cfg, senha.expor()).map_err(|e| {
                    // Limite de sessões não é senha errada: não marca, a próxima operação tenta.
                    match &e {
                        Erro::Recusado(m) if !e.limite_de_sessoes() => {
                            let mut s = escrever(&f.situacao);
                            s.cfg.recusada = true;
                            s.cfg.recusa = Some(m.clone());
                        }
                        _ => {}
                    }
                    mensagem_de_conexao(&cfg, &e)
                }),
            }
        };
        match tentativa {
            // A saída do app começou durante o login: soltar a sessão já avisa o AMS.
            Ok(_) if self.encerrado.load(Ordering::SeqCst) => Err("o app está fechando".into()),
            Ok(sessao) => {
                escrever(&f.situacao)
                    .cfg
                    .certificado
                    .get_or_insert_with(|| sessao.certificado());
                conexao.sessao = Some(sessao);
                f.marcar(true, None);
                Ok(())
            }
            Err(motivo) => {
                f.marcar(false, Some(motivo.clone()));
                Err(motivo)
            }
        }
    }

    /// Roda uma leitura na sessão aberta. Sem sessão, faz **uma** tentativa de login (um motivo
    /// antigo não impede); falhou, devolve o erro — nada repete sozinho. Sessão que caiu é
    /// descartada.
    fn na_sessao<T>(
        &self,
        f: &FonteAms,
        conexao: &mut Conexao,
        cofre: &dyn Cofre,
        leitura: impl FnOnce(&mut dyn SessaoAms) -> Result<T, Erro>,
    ) -> Result<T, String> {
        if conexao.sessao.is_none() {
            let queda = std::mem::take(&mut conexao.caiu)
                .then(|| ler(&f.situacao).motivo.clone())
                .flatten();
            if let Err(e) = self.abrir(f, conexao, cofre) {
                let motivo = match queda {
                    Some(queda) => format!("{queda}; a reconexão automática falhou: {e}"),
                    None => format!("o login automático falhou: {e}"),
                };
                f.marcar(false, Some(motivo.clone()));
                return Err(format!("AMS sem sessão — {motivo}"));
            }
        }
        let Some(sessao) = conexao.sessao.as_mut() else {
            return Err("AMS sem sessão — use \"reconectar\"".into());
        };
        match leitura(sessao.as_mut()) {
            Ok(v) => Ok(v),
            Err(e) if sessao.viva() && e.limite_de_sessoes() => Err(texto_do_limite(&e)),
            Err(e) if sessao.viva() => Err(e.to_string()),
            Err(e) => {
                let motivo = format!("a sessão com o AMS caiu ou expirou ({e})");
                conexao.sessao = None;
                conexao.nes = None;
                conexao.agentes.clear();
                conexao.caiu = true;
                f.marcar(false, Some(motivo.clone()));
                Err(format!("{motivo} — repita a operação ou use \"reconectar\""))
            }
        }
    }

    fn nes(
        &self,
        f: &FonteAms,
        conexao: &mut Conexao,
        cofre: &dyn Cofre,
    ) -> Result<Vec<NeAms>, String> {
        if let (Some(nes), true) = (&conexao.nes, conexao.sessao.is_some()) {
            return Ok(nes.clone());
        }
        let nes = self.na_sessao(f, conexao, cofre, |s| s.listar_nes())?;
        conexao.nes = Some(nes.clone());
        Ok(nes)
    }

    /// Nome da OLT de cada achado da busca no servidor, na ordem deles: `elementNr` (id do agente)
    /// → `neId` → nome. Uma leitura por agente ainda não visto na sessão. É complemento: sem
    /// resposta o item fica como veio e a busca não falha; no primeiro erro para, para não reabrir
    /// sessão no meio da busca.
    fn olts_dos_achados(
        &self,
        f: &FonteAms,
        conexao: &mut Conexao,
        cofre: &dyn Cofre,
        achados: &mut [Achado],
    ) -> Vec<Option<String>> {
        let mut nomes = vec![None; achados.len()];
        for (achado, nome) in achados.iter_mut().zip(&mut nomes) {
            let Some(agente) = achado.moid.as_ref().map(|m| m.element_nr) else {
                continue;
            };
            let ne_id = match conexao.agentes.get(&agente) {
                Some(&conhecido) => conhecido,
                None => {
                    let lido = self.na_sessao(f, conexao, cofre, |s| s.ne_do_agente(agente));
                    let Ok(lido) = lido else { break };
                    conexao.agentes.insert(agente, lido);
                    lido
                }
            };
            let Some(ne_id) = ne_id else { continue };
            achado.ne_id = Some(ne_id.to_string());
            let Ok(nes) = self.nes(f, conexao, cofre) else {
                break;
            };
            *nome = nes.into_iter().find(|n| n.ne_id == ne_id).map(|n| n.nome);
        }
        nomes
    }

    /// Fecha as sessões de todos os servidores (saída do app), o que avisa o AMS e libera o slot.
    /// Fonte no meio de uma chamada é esperada até [`PRAZO_ENCERRAR`]; passou disso, fica para o SO
    /// fechar, para a saída não travar.
    pub fn encerrar(&self) {
        self.encerrado.store(true, Ordering::SeqCst);
        let prazo = Instant::now() + PRAZO_ENCERRAR;
        let mut pendentes = self.todas();
        loop {
            pendentes.retain(|f| match f.conexao.try_lock() {
                Ok(mut c) => {
                    *c = Conexao::default();
                    f.marcar(false, None);
                    false
                }
                Err(TryLockError::Poisoned(c)) => {
                    *c.into_inner() = Conexao::default();
                    false
                }
                Err(TryLockError::WouldBlock) => true,
            });
            if pendentes.is_empty() || Instant::now() >= prazo {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn texto_do_limite(e: &Erro) -> String {
    format!(
        "o AMS recusou por limite de sessões desta conta — feche outra sessão/app e tente de novo. \
         Resposta do AMS: {e}"
    )
}

fn mensagem_de_conexao(cfg: &ConfigAms, e: &Erro) -> String {
    let alvo = format!("{}:{}", cfg.host, cfg.porta);
    if e.limite_de_sessoes() {
        return format!("{} (AMS {alvo})", texto_do_limite(e));
    }
    match e {
        Erro::Recusado(m) => format!(
            "o AMS {alvo} recusou usuário/senha. Não repita sem conferir a senha: a conta pode ser \
             bloqueada. Resposta do AMS: {m}"
        ),
        Erro::Tls(m) if m.starts_with("certificado diferente") => format!(
            "o certificado do AMS {alvo} mudou desde o cadastro ({m}). A senha não foi enviada. Se \
             a troca é esperada, regrave a senha em \"Credenciais\" (com a sessão aberta, \
             \"reconectar\" antes)"
        ),
        outro => format!("não conectei no AMS {alvo}: {outro}"),
    }
}

pub fn ler_arquivo(caminho: &Path) -> Result<Vec<ConfigAms>, String> {
    match std::fs::read_to_string(caminho) {
        Ok(txt) => serde_json::from_str(&txt)
            .map_err(|e| format!("{}: JSON inválido: {e}", caminho.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("não consegui ler {}: {e}", caminho.display())),
    }
}

fn gravar_arquivo(caminho: &Path, cfgs: &[ConfigAms]) -> Result<(), String> {
    if let Some(pai) = caminho.parent() {
        std::fs::create_dir_all(pai).map_err(|e| format!("criar {}: {e}", pai.display()))?;
    }
    let json = serde_json::to_string_pretty(cfgs).map_err(|e| e.to_string())?;
    std::fs::write(caminho, json).map_err(|e| format!("gravar {}: {e}", caminho.display()))
}

// ---------- DTOs ----------

#[derive(Serialize, Debug, Clone)]
pub struct FonteAmsDto {
    pub id: String,
    pub rotulo: String,
    pub host: String,
    pub porta: u16,
    pub usuario: String,
    pub conectada: bool,
    pub motivo: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct OltAmsDto {
    pub origem: &'static str,
    pub ne_id: i64,
    pub nome: String,
    /// PAP (agrupamento do AMS); só o número é conhecido.
    pub regiao: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct OntAmsDto {
    pub origem: &'static str,
    pub ne_id: Option<i64>,
    /// Nome da OLT achado pelo `elementNr` (só na busca do servidor).
    pub olt: Option<String>,
    /// `friendlyName` do AMS, como veio.
    pub nome_amigavel: Option<String>,
    /// `LT4 · PON 1 · ONT 122 (1/1/4/1/122)`, tirado do `friendlyName`.
    pub caminho: Option<String>,
    pub moid: Option<String>,
    pub serial: Option<String>,
    pub alias1: Option<String>,
    pub alias2: Option<String>,
    pub loc_id: Option<String>,
    /// Os três abaixo só vêm se o AMS os mandar: a consulta do app não os pede.
    pub ip_gerencia: Option<String>,
    pub mac: Option<String>,
    pub auth_logico: Option<String>,
    /// Atributos sem campo nomeado, na ordem do AMS.
    pub outros: Vec<(String, String)>,
    /// Os mesmos de `outros`, por família (só as que têm algo).
    pub grupos: Vec<GrupoAmsDto>,
    /// O que este canal não entrega, dito na tela.
    pub aviso_operacional: &'static str,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct GrupoAmsDto {
    pub familia: &'static str,
    pub atributos: Vec<(String, String)>,
}

/// Frase para óptica, estado operacional e motivo de queda. Fala **desta consulta**: se o AMS os dá
/// por outro serviço ainda não foi medido (`docs/ONU-CAMPOS.md`).
pub const SEM_OPERACIONAL: &str = "Rx/Tx, estado operacional e motivo de queda: o AMS não tem isso \
     nesta consulta (cadastro SMA); esses dados vêm do NE (fonte ao vivo).";

#[derive(Serialize, Debug)]
pub struct BuscaAmsDto {
    pub origem: &'static str,
    /// `None` = busca no **servidor** (serial exato, sem OLT escolhida).
    pub ne_id: Option<i64>,
    /// Nome da OLT quando a busca foi dentro de uma; `None` na busca do servidor (cada item traz o
    /// seu `nome_amigavel`/`ne_id`).
    pub olt: Option<String>,
    pub criterio: String,
    pub valor: String,
    pub itens: Vec<OntAmsDto>,
    /// Bateu no teto de resultados: pode haver mais.
    pub no_teto: bool,
}

/// Uma ONT da árvore PON > ONU. `lt`/`pon` vêm do `friendlyName`; sem ele, do `moid`
/// ([`SLOTS_ANTES_DA_LT`]). `None` = nem um nem outro dá a posição.
#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct OntDoNeDto {
    pub moid: Option<String>,
    pub nome_amigavel: Option<String>,
    pub rack: Option<u32>,
    pub subrack: Option<u32>,
    pub lt: Option<u32>,
    pub pon: Option<u32>,
    /// Do `friendlyName`; na falta dele, o `ontNr` do `moid`.
    pub ont: Option<u32>,
    pub serial: Option<String>,
    pub alias1: Option<String>,
    pub alias2: Option<String>,
    pub loc_id: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct OntsDoNeDto {
    pub origem: &'static str,
    pub ne_id: i64,
    pub olt: String,
    /// Ordenadas por LT/PON/ONT; as sem posição no fim.
    pub onts: Vec<OntDoNeDto>,
    /// Árvore LT > PON; os números de `PonAmsDto::onts` são índices em `onts`.
    pub lts: Vec<LtAmsDto>,
    /// Índices em `onts` das que não têm LT e PON.
    pub sem_posicao: Vec<usize>,
    /// Alguma LT/PON saiu do `moid` (`slotNr` − 2), não do nome.
    pub lt_pelo_slot: bool,
    /// Bateu no teto de linhas: a árvore pode estar incompleta.
    pub no_teto: bool,
    /// Tamanho da resposta do AMS e campos do resultado (medição).
    pub bytes: usize,
    pub cabecalho: Vec<(String, String)>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct LtAmsDto {
    pub lt: u32,
    pub pons: Vec<PonAmsDto>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct PonAmsDto {
    pub pon: u32,
    pub estado: EstadoPon,
    pub onts: Vec<usize>,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EstadoPon {
    ComOnus,
    /// A lista veio inteira e nenhuma ONT dela é desta PON.
    SemOnu,
    /// A lista é parcial (ou há ONT sem posição): não dá para dizer que a PON está vazia.
    NaoCarregada,
}

/// No `moid`, `slotNr` − 2 = LT e `portNr` = PON (medido em 24/12/2026 no neId 81).
const SLOTS_ANTES_DA_LT: u32 = 2;
/// Até que número de PON os buracos de uma LT são listados (um `portNr` absurdo não vira laço).
const MAX_PON_PREENCHIDA: u32 = 64;

/// Agrupa as ONTs (já ordenadas) por LT e PON. Entre a PON 1 e a maior que veio em cada LT, as sem
/// ONT entram marcadas; LT que não veio não é inventada.
fn arvore_das_onts(onts: &[OntDoNeDto], no_teto: bool) -> (Vec<LtAmsDto>, Vec<usize>) {
    let mut grupos: BTreeMap<u32, BTreeMap<u32, Vec<usize>>> = BTreeMap::new();
    let mut sem_posicao = Vec::new();
    for (i, o) in onts.iter().enumerate() {
        match (o.lt, o.pon) {
            (Some(lt), Some(pon)) => grupos.entry(lt).or_default().entry(pon).or_default().push(i),
            _ => sem_posicao.push(i),
        }
    }
    let buraco = if no_teto || !sem_posicao.is_empty() {
        EstadoPon::NaoCarregada
    } else {
        EstadoPon::SemOnu
    };
    let lts = grupos
        .into_iter()
        .map(|(lt, mut pons)| {
            let maior = pons.keys().next_back().copied().unwrap_or(0);
            if maior <= MAX_PON_PREENCHIDA {
                for pon in 1..=maior {
                    pons.entry(pon).or_default();
                }
            }
            let pons = pons
                .into_iter()
                .map(|(pon, onts)| PonAmsDto {
                    pon,
                    estado: if onts.is_empty() {
                        buraco
                    } else {
                        EstadoPon::ComOnus
                    },
                    onts,
                })
                .collect();
            LtAmsDto { lt, pons }
        })
        .collect();
    (lts, sem_posicao)
}

fn ont_do_ne_dto(o: OntDoNe) -> OntDoNeDto {
    let p = o.posicao;
    let lt_do_slot = o
        .slot_nr
        .and_then(|s| s.checked_sub(SLOTS_ANTES_DA_LT))
        .filter(|&lt| lt > 0);
    OntDoNeDto {
        moid: o.moid,
        nome_amigavel: o.nome_amigavel,
        rack: p.map(|p| p.rack),
        subrack: p.map(|p| p.subrack),
        lt: p.map(|p| p.lt).or(lt_do_slot),
        pon: p.map(|p| p.pon).or(o.port_nr),
        ont: p.map(|p| p.ont).or(o.ont_nr),
        serial: o.serial,
        alias1: o.alias1,
        alias2: o.alias2,
        loc_id: o.loc_id,
    }
}

/// `…:R1.S1.LT4.PON1.ONT122` → `LT4 · PON 1 · ONT 122 (1/1/4/1/122)`. O caminho **não** sai do
/// `moid`: `slotNr` não é o número da LT.
pub fn caminho_legivel(nome_amigavel: &str) -> Option<String> {
    let Posicao {
        rack,
        subrack,
        lt,
        pon,
        ont,
    } = Posicao::do_nome(nome_amigavel)?;
    Some(format!(
        "LT{lt} · PON {pon} · ONT {ont} ({rack}/{subrack}/{lt}/{pon}/{ont})"
    ))
}

/// Posição pelo `moid` para o `findCustomers`, que não manda `friendlyName`: a mesma regra da
/// árvore (`slotNr` − 2 = LT, `portNr` = PON).
pub(crate) fn caminho_do_moid(moid: &str) -> Option<String> {
    let parte = |nome: &str| -> Option<u32> {
        moid.split('/')
            .find_map(|p| p.strip_prefix(nome)?.strip_prefix('='))?
            .parse()
            .ok()
    };
    let lt = parte("slotNr")?
        .checked_sub(SLOTS_ANTES_DA_LT)
        .filter(|&lt| lt > 0)?;
    let (pon, ont) = (parte("portNr")?, parte("ontNr")?);
    Some(format!("LT{lt} · PON {pon} · ONT {ont} (pelo moid)"))
}

fn ont_dto(a: &Achado) -> OntAmsDto {
    let util = |v: &str| !v.is_empty() && v != "null";
    // Cada campo nomeado: o primeiro valor útil, na ordem de preferência dos nomes.
    let campos: [&[&str]; 7] = [
        &[cliente::ATRIBUTO_SERIAL],
        &[cliente::ATRIBUTO_ALIAS1],
        &[cliente::ATRIBUTO_ALIAS2],
        &[cliente::ATRIBUTO_LOC_ID],
        &cliente::ATRIBUTOS_IP_GERENCIA,
        &cliente::ATRIBUTOS_MAC,
        &cliente::ATRIBUTOS_AUTH_LOGICO,
    ];
    let escolhidos = campos.map(|nomes| {
        nomes.iter().find_map(|nome| {
            a.atributos
                .iter()
                .find(|(n, v)| n == nome && util(v))
                .map(|(_, v)| v.clone())
        })
    });
    // Sai de `outros` só o que já está num campo (ou é vazio de um campo nomeado): um segundo
    // valor diferente continua visível.
    let outros: Vec<(String, String)> = a
        .atributos
        .iter()
        .filter(|(n, v)| {
            !campos.iter().zip(&escolhidos).any(|(nomes, escolhido)| {
                nomes.contains(&n.as_str()) && (!util(v) || escolhido.as_ref() == Some(v))
            })
        })
        .cloned()
        .collect();
    let grupos = cliente::Familia::TODAS
        .into_iter()
        .filter_map(|familia| {
            let atributos: Vec<_> = outros
                .iter()
                .filter(|(n, _)| cliente::Familia::de(n) == familia)
                .cloned()
                .collect();
            (!atributos.is_empty()).then(|| GrupoAmsDto {
                familia: familia.rotulo(),
                atributos,
            })
        })
        .collect();
    let [serial, alias1, alias2, loc_id, ip_gerencia, mac, auth_logico] = escolhidos;
    OntAmsDto {
        origem: ORIGEM,
        ne_id: a.ne_id.as_deref().and_then(|n| n.parse().ok()),
        olt: None,
        nome_amigavel: a.nome_amigavel.clone(),
        caminho: a.nome_amigavel.as_deref().and_then(caminho_legivel),
        moid: a.moid.as_ref().map(|m| m.texto.clone()),
        serial,
        alias1,
        alias2,
        loc_id,
        ip_gerencia,
        mac,
        auth_logico,
        outros,
        grupos,
        aviso_operacional: SEM_OPERACIONAL,
    }
}

// ---------- operações do app ----------

impl Aplicacao {
    fn caminho_ams(&self) -> Option<PathBuf> {
        self.caminho_em_dados(ARQUIVO)
    }

    fn guardar_ams(&self) {
        let Some(caminho) = self.caminho_ams() else {
            return;
        };
        if let Err(e) = gravar_arquivo(&caminho, &self.ams.configs()) {
            self.avisar(format!("cadastro das fontes AMS não gravado em disco: {e}"));
        }
    }

    /// Roda uma operação na fonte e regrava o cadastro se ela o mudou (uma reconexão automática
    /// pode marcar a senha como recusada, e isso tem de sobreviver ao fechamento do app).
    fn na_fonte<T>(
        &self,
        f: &FonteAms,
        operacao: impl FnOnce(&mut Conexao) -> Result<T, String>,
    ) -> Result<T, String> {
        let antes = f.cfg();
        let resultado = operacao(&mut f.conexao());
        if f.cfg() != antes {
            self.guardar_ams();
        }
        resultado
    }

    /// Remove uma fonte AMS: senha do cofre, cadastro em disco (com o certificado fixado) e a
    /// sessão. Falha no cofre ou no disco não altera nada, então dá para repetir.
    pub fn remover_fonte_ams(&self, id: &str) -> Result<(), String> {
        let _um_por_vez = self.ams.cadastro.lock().unwrap_or_else(|e| e.into_inner());
        let fonte = self.ams.achar(id)?;
        let cofre = self.cofre.as_ref();
        let antes = trocar_segredos(cofre, &[(fonte.cfg().ref_senha(), None)])?;
        if let Some(caminho) = self.caminho_ams() {
            let mut restantes = self.ams.configs();
            restantes.retain(|c| c.id != id);
            if let Err(e) = gravar_arquivo(&caminho, &restantes) {
                repor_segredos(cofre, &antes);
                return Err(e);
            }
        }
        escrever(&self.ams.fontes).retain(|f| !Arc::ptr_eq(f, &fonte));
        escrever(&fonte.situacao).descartada = true;
        // Espera a chamada em curso. Quem ainda segurar a fonte não consegue reabrir.
        let mut conexao = fonte.conexao();
        *conexao = Conexao::default();
        fonte.marcar(false, Some("fonte removida".into()));
        Ok(())
    }

    /// Start: relê `fontes_ams.json` e tenta abrir cada sessão uma vez.
    pub fn carregar_fontes_ams(&self) {
        let Some(caminho) = self.caminho_ams() else {
            return;
        };
        let cfgs = match ler_arquivo(&caminho) {
            Ok(c) => c,
            Err(e) => {
                self.avisar(format!("fontes AMS não carregadas: {e}"));
                return;
            }
        };
        if cfgs.is_empty() {
            return;
        }
        for cfg in cfgs {
            let id = cfg.id.clone();
            let fonte = Arc::new(FonteAms::nova(cfg, Conexao::default()));
            escrever(&self.ams.fontes).push(Arc::clone(&fonte));
            let aberta = self
                .ams
                .abrir(&fonte, &mut fonte.conexao(), self.cofre.as_ref());
            if let Err(motivo) = aberta {
                self.avisar(format!("fonte AMS '{id}' sem sessão: {motivo}"));
            }
        }
        // A marca de senha recusada e a impressão do certificado podem ter mudado.
        self.guardar_ams();
    }

    pub fn fontes_ams_de(&self) -> Vec<FonteAmsDto> {
        self.ams.todas().iter().map(|f| f.dto()).collect()
    }

    /// Cadastra ou, com um id que já existe, substitui o cadastro (conectado ou não): autentica
    /// **antes** de gravar e de soltar a sessão atual.
    pub fn adicionar_fonte_ams(&self, entrada: FonteAmsEntrada) -> Result<FonteAmsDto, String> {
        let cfg = entrada.config()?;
        let _um_por_vez = self.ams.cadastro.lock().unwrap_or_else(|e| e.into_inner());
        let mut anterior = None;
        // Editar com a sessão aberta, no mesmo endereço, mantém o certificado fixado.
        let mut fixado = None;
        for (i, f) in self.ams.todas().iter().enumerate() {
            let s = ler(&f.situacao);
            let mesmo_endereco =
                s.cfg.porta == cfg.porta && s.cfg.host.eq_ignore_ascii_case(&cfg.host);
            if s.cfg.id == cfg.id {
                if s.conectada && mesmo_endereco {
                    fixado = s.cfg.certificado.clone();
                }
                anterior = Some(i);
            } else if mesmo_endereco {
                return Err(format!(
                    "este AMS já está cadastrado como '{}' (uma sessão por AMS)",
                    s.cfg.id
                ));
            }
        }
        let cfg = ConfigAms {
            certificado: fixado,
            ..cfg
        };

        let sessao = (self.ams.conector)(&cfg, &entrada.senha)
            .map_err(|e| format!("{}. Nada foi gravado", mensagem_de_conexao(&cfg, &e)))?;
        // Se o cofre recusar, a sessão cai aqui (e avisa o AMS).
        self.cofre
            .guardar(&cfg.ref_senha(), &Segredo::novo(entrada.senha))
            .map_err(|e| format!("cofre recusou a senha do AMS: {e}"))?;

        let cfg = ConfigAms {
            certificado: Some(sessao.certificado()),
            ..cfg
        };
        let fonte = Arc::new(FonteAms::nova(
            cfg,
            Conexao {
                sessao: Some(sessao),
                ..Conexao::default()
            },
        ));
        let dto = fonte.dto();
        // A sessão substituída só é solta no fim, fora da trava da lista (a tela não espera).
        let _substituida = {
            let mut lista = escrever(&self.ams.fontes);
            match anterior {
                Some(i) => {
                    let velha = std::mem::replace(&mut lista[i], fonte);
                    escrever(&velha.situacao).descartada = true;
                    Some(velha)
                }
                None => {
                    lista.push(fonte);
                    None
                }
            }
        };
        self.guardar_ams();
        Ok(dto)
    }

    /// Fecha a sessão atual (se houver) e abre outra. É o operador que manda, não um laço.
    pub fn reconectar_fonte_ams(&self, id: &str) -> Result<FonteAmsDto, String> {
        let fonte = self.ams.achar(id)?;
        let aberta = {
            let mut conexao = fonte.conexao();
            *conexao = Conexao::default();
            fonte.marcar(false, None);
            self.ams.abrir(&fonte, &mut conexao, self.cofre.as_ref())
        };
        self.guardar_ams();
        aberta.map(|()| fonte.dto())
    }

    /// Todos os NEs que o AMS conhece.
    pub fn olts_ams_de(&self, fonte: &str) -> Result<Vec<OltAmsDto>, String> {
        let f = self.ams.achar(fonte)?;
        let nes = self.na_fonte(&f, |c| self.ams.nes(&f, c, self.cofre.as_ref()))?;
        Ok(nes
            .into_iter()
            .map(|n| OltAmsDto {
                origem: ORIGEM,
                ne_id: n.ne_id,
                nome: n.nome,
                regiao: format!("PAP {}", n.pap),
            })
            .collect())
    }

    /// Busca de ONT por `serial` (exato) ou `alias` (trecho).
    ///
    /// Serial com `ne_id = None` busca em **todo o servidor** (`findCustomers` sem `neIds` — caminho
    /// medido ao vivo em 23/12/2026). Alias exige a OLT: o `LIKE` por `bponOntSubscriberId1/2` só foi
    /// medido com `neIds=[n]`; sem filtro de NE seria varredura no servidor (R1).
    pub fn buscar_ont_ams(
        &self,
        fonte: &str,
        ne_id: Option<i64>,
        criterio: &str,
        valor: &str,
    ) -> Result<BuscaAmsDto, String> {
        // Entrada ruim é recusada antes de gastar sessão.
        let (por_serial, valor) = match criterio {
            "serial" => (true, cliente::normalizar_serial(valor)),
            "alias" => (false, cliente::normalizar_alias(valor)),
            outro => return Err(format!("critério desconhecido: {outro} (use serial ou alias)")),
        };
        let valor = valor.map_err(|e| e.to_string())?;
        if !por_serial && ne_id.is_none() {
            return Err("busca por alias exige escolher a OLT: no AMS o trecho só foi medido dentro \
                        de um NE; procurar em todo o servidor seria varredura (R1)"
                .into());
        }

        let f = self.ams.achar(fonte)?;
        let cofre = self.cofre.as_ref();
        let (olt, achados, olts) = self.na_fonte(&f, |conexao| match ne_id {
            Some(ne_id) => {
                let olt = self
                    .ams
                    .nes(&f, conexao, cofre)?
                    .into_iter()
                    .find(|n| n.ne_id == ne_id)
                    .ok_or_else(|| format!("a OLT neId {ne_id} não está na lista deste AMS"))?;
                let achados = self.ams.na_sessao(&f, conexao, cofre, |s| {
                    if por_serial {
                        s.buscar_serial(ne_id, &valor)
                    } else {
                        s.buscar_alias(ne_id, &valor)
                    }
                })?;
                Ok((Some(olt.nome), achados, Vec::new()))
            }
            None => {
                let mut achados = self
                    .ams
                    .na_sessao(&f, conexao, cofre, |s| s.buscar_serial_servidor(&valor))?;
                let olts = self.ams.olts_dos_achados(&f, conexao, cofre, &mut achados);
                Ok((None, achados, olts))
            }
        })?;
        let mut itens: Vec<OntAmsDto> = achados.iter().map(ont_dto).collect();
        for (item, nome) in itens.iter_mut().zip(olts) {
            item.olt = nome;
        }
        Ok(BuscaAmsDto {
            origem: ORIGEM,
            ne_id,
            olt,
            criterio: criterio.to_string(),
            valor,
            no_teto: achados.len() >= cliente::MAX_ACHADOS as usize,
            itens,
        })
    }

    /// A OLT tem de estar na lista deste AMS; depois, uma leitura na mesma sessão.
    fn ler_ne_ams<T>(
        &self,
        fonte: &str,
        ne_id: i64,
        leitura: impl FnOnce(&mut dyn SessaoAms) -> Result<T, Erro>,
    ) -> Result<(String, T), String> {
        let f = self.ams.achar(fonte)?;
        let cofre = self.cofre.as_ref();
        self.na_fonte(&f, |conexao| {
            let olt = self
                .ams
                .nes(&f, conexao, cofre)?
                .into_iter()
                .find(|n| n.ne_id == ne_id)
                .ok_or_else(|| format!("a OLT neId {ne_id} não está na lista deste AMS"))?;
            let lido = self.ams.na_sessao(&f, conexao, cofre, leitura)?;
            Ok((olt.nome, lido))
        })
    }

    /// As ONTs de uma OLT, pelo inventário do AMS (árvore PON > ONU).
    pub fn onts_do_ne_ams(&self, fonte: &str, ne_id: i64) -> Result<OntsDoNeDto, String> {
        let (olt, lidas) = self.ler_ne_ams(fonte, ne_id, |s| s.listar_onts_do_ne(ne_id))?;
        let lt_pelo_slot = lidas
            .itens
            .iter()
            .any(|o| o.posicao.is_none() && o.slot_nr.is_some() && o.port_nr.is_some());
        let mut onts: Vec<OntDoNeDto> = lidas.itens.into_iter().map(ont_do_ne_dto).collect();
        onts.sort_by_key(|o| (o.lt.is_none() || o.pon.is_none(), o.lt, o.pon, o.ont));
        let (lts, sem_posicao) = arvore_das_onts(&onts, lidas.no_teto);
        Ok(OntsDoNeDto {
            origem: ORIGEM,
            ne_id,
            olt,
            onts,
            lts,
            sem_posicao,
            lt_pelo_slot,
            no_teto: lidas.no_teto,
            bytes: lidas.bytes,
            cabecalho: lidas.cabecalho,
        })
    }

    /// MACs aprendidos nas ONTs de uma OLT, pelo AMS.
    pub fn fdb_do_ne_ams(&self, fonte: &str, ne_id: i64) -> Result<LeituraNe<MacDoNe>, String> {
        self.ler_ne_ams(fonte, ne_id, |s| s.listar_fdb_do_ne(ne_id))
            .map(|(_, lidas)| lidas)
    }

    /// Uma ONT pelo `moid` que a busca devolveu.
    pub fn detalhe_ont_ams(&self, fonte: &str, moid: &str) -> Result<OntAmsDto, String> {
        let f = self.ams.achar(fonte)?;
        let achados = self.na_fonte(&f, |c| {
            self.ams
                .na_sessao(&f, c, self.cofre.as_ref(), |s| s.detalhar_ont(moid))
        })?;
        achados.first().map(ont_dto).ok_or_else(|| {
            "o AMS não devolveu a ONT (ou a resposta veio num formato ainda não mapeado)".into()
        })
    }
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;
    use gpon_cofre::CofreEmMemoria;

    /// O que o AMS de mentira faz e o que registrou.
    #[derive(Default)]
    pub(crate) struct Roteiro {
        pub(crate) chamadas: Vec<String>,
        /// A busca por serial no servidor não acha nada.
        pub(crate) vazio: bool,
        /// Certificado fixado que cada login recebeu.
        certificados: Vec<Option<String>>,
        recusar: bool,
        /// Login recusado por limite de sessões (o texto diz).
        limite: bool,
        /// Login falha por transporte.
        pub(crate) sem_rede: bool,
        /// A próxima leitura falha derrubando a conexão.
        derrubar: bool,
        /// A busca no servidor devolve o que o `findCustomers` dá: só o `moid`.
        so_moid: bool,
        /// O AMS recusa o `findAgentParent`.
        sem_pai: bool,
        /// ONTs e marca de teto que `listar_onts_do_ne` devolve no lugar das fixas.
        onts: Option<(Vec<OntDoNe>, bool)>,
    }

    struct Falsa {
        roteiro: Arc<Mutex<Roteiro>>,
        viva: bool,
    }

    impl Falsa {
        fn registrar(&mut self, o_que: String) -> Result<(), Erro> {
            let mut r = self.roteiro.lock().unwrap();
            r.chamadas.push(o_que);
            if r.derrubar {
                r.derrubar = false;
                self.viva = false;
                return Err(Erro::Io(std::io::ErrorKind::ConnectionReset.into()));
            }
            Ok(())
        }
    }

    impl Drop for Falsa {
        fn drop(&mut self) {
            self.roteiro.lock().unwrap().chamadas.push("fechou".into());
        }
    }

    fn achado() -> Achado {
        Achado {
            moid: None,
            nome_amigavel: Some("OLT-TESTE:R1.S1.LT4.PON1.ONT7".into()),
            ne_id: Some("9".into()),
            atributos: vec![
                (cliente::ATRIBUTO_SERIAL.into(), "TESTE0000001".into()),
                (cliente::ATRIBUTO_ALIAS1.into(), "cliente teste".into()),
                (cliente::ATRIBUTO_ALIAS2.into(), "null".into()),
                ("outroAtributo".into(), "x".into()),
            ],
        }
    }

    impl SessaoAms for Falsa {
        fn listar_nes(&mut self) -> Result<Vec<NeAms>, Erro> {
            self.registrar("nes".into())?;
            Ok(vec![NeAms {
                ne_id: 9,
                nome: "OLT-TESTE".into(),
                pap: 3,
            }])
        }
        fn buscar_serial(&mut self, ne_id: i64, serial: &str) -> Result<Vec<Achado>, Erro> {
            self.registrar(format!("serial {ne_id} {serial}"))?;
            Ok(vec![achado()])
        }
        fn buscar_serial_servidor(&mut self, serial: &str) -> Result<Vec<Achado>, Erro> {
            self.registrar(format!("servidor {serial}"))?;
            if self.roteiro.lock().unwrap().vazio {
                return Ok(Vec::new());
            }
            if !self.roteiro.lock().unwrap().so_moid {
                return Ok(vec![achado()]);
            }
            // Duas ONTs do mesmo agente e uma de um agente sem NE.
            Ok([149, 149, 7]
                .into_iter()
                .map(|element_nr| Achado {
                    moid: Some(ams_jmx::moid::Moid {
                        texto: format!("/elementNr={element_nr}/ontNr=1"),
                        element_nr,
                    }),
                    nome_amigavel: None,
                    ne_id: None,
                    atributos: Vec::new(),
                })
                .collect())
        }
        fn ne_do_agente(&mut self, element_nr: u32) -> Result<Option<i64>, Erro> {
            self.registrar(format!("agente {element_nr}"))?;
            if self.roteiro.lock().unwrap().sem_pai {
                return Err(Erro::Servidor("negado".into()));
            }
            Ok((element_nr == 149).then_some(9))
        }
        fn buscar_alias(&mut self, ne_id: i64, trecho: &str) -> Result<Vec<Achado>, Erro> {
            self.registrar(format!("alias {ne_id} {trecho}"))?;
            Ok(Vec::new())
        }
        fn detalhar_ont(&mut self, moid: &str) -> Result<Vec<Achado>, Erro> {
            self.registrar(format!("detalhe {moid}"))?;
            Ok(Vec::new())
        }
        fn listar_onts_do_ne(&mut self, ne_id: i64) -> Result<LeituraNe<OntDoNe>, Erro> {
            self.registrar(format!("onts {ne_id}"))?;
            if self.roteiro.lock().unwrap().sem_pai {
                return Err(Erro::Servidor("negado".into()));
            }
            if let Some((itens, no_teto)) = self.roteiro.lock().unwrap().onts.clone() {
                return Ok(LeituraNe {
                    itens,
                    bytes: 10,
                    no_teto,
                    cabecalho: Vec::new(),
                });
            }
            Ok(LeituraNe {
                itens: vec![OntDoNe {
                    moid: Some("/elementNr=149/ontNr=7".into()),
                    nome_amigavel: Some("OLT-TESTE:R1.S1.LT4.PON1.ONT7".into()),
                    posicao: Posicao::do_nome("R1.S1.LT4.PON1.ONT7"),
                    slot_nr: None,
                    port_nr: None,
                    ont_nr: Some(7),
                    serial: Some("TESTE0000001".into()),
                    alias1: None,
                    alias2: None,
                    loc_id: None,
                }],
                bytes: 10,
                no_teto: false,
                cabecalho: Vec::new(),
            })
        }
        fn listar_fdb_do_ne(&mut self, ne_id: i64) -> Result<LeituraNe<MacDoNe>, Erro> {
            self.registrar(format!("fdb {ne_id}"))?;
            Err(Erro::Protocolo("nenhuma linha de FDB".into()))
        }
        fn viva(&self) -> bool {
            self.viva
        }
        fn certificado(&self) -> String {
            "ab12".into()
        }
    }

    /// Pasta temporária própria de cada teste, apagada no fim.
    pub(crate) struct Pasta(PathBuf);

    impl Pasta {
        pub(crate) fn nova(nome: &str) -> Self {
            let p = std::env::temp_dir().join(format!("gpon-ams-{nome}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            Pasta(p)
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) type Compartilhado = Arc<Mutex<Roteiro>>;

    /// App com cofre em memória (já com `senhas`) e o AMS de mentira.
    pub(crate) fn app(pasta: &Pasta, senhas: &[(&str, &str)]) -> (Aplicacao, Compartilhado) {
        let roteiro: Compartilhado = Arc::default();
        let cofre = CofreEmMemoria::novo();
        for (referencia, senha) in senhas {
            cofre.guardar(referencia, &Segredo::novo(*senha)).unwrap();
        }
        let mut app = Aplicacao::carregar(Box::new(cofre));
        let do_conector = Arc::clone(&roteiro);
        app.ams = FontesAms::com_conector(Box::new(move |cfg, _senha| {
            let mut r = do_conector.lock().unwrap();
            r.chamadas.push(format!("login {}", cfg.id));
            r.certificados.push(cfg.certificado.clone());
            if r.recusar {
                return Err(Erro::Recusado("não".into()));
            }
            if r.limite {
                return Err(Erro::Recusado("Max number of sessions reached".into()));
            }
            if r.sem_rede {
                return Err(Erro::Io(std::io::ErrorKind::TimedOut.into()));
            }
            Ok(Box::new(Falsa {
                roteiro: Arc::clone(&do_conector),
                viva: true,
            }) as Box<dyn SessaoAms>)
        }));
        app.definir_dir_dados(pasta.0.clone());
        (app, roteiro)
    }

    pub(crate) fn entrada(id: &str, host: &str) -> FonteAmsEntrada {
        FonteAmsEntrada {
            id: id.into(),
            rotulo: "AMS lab".into(),
            host: host.into(),
            porta: None,
            usuario: "analista".into(),
            senha: "senha-secreta".into(),
            regravar: false,
        }
    }

    /// O que o popup "Credenciais" manda para a fonte `ams-1`.
    fn regravacao(host: &str, senha: &str) -> FonteAmsEntrada {
        FonteAmsEntrada {
            senha: senha.into(),
            regravar: true,
            ..entrada("ams-1", host)
        }
    }

    fn senha_no_cofre(app: &Aplicacao) -> String {
        let segredo = app.cofre.ler("cofre://nokia-ams/ams-1/senha").unwrap();
        segredo.expor().to_string()
    }

    pub(crate) fn chamadas(r: &Compartilhado) -> Vec<String> {
        r.lock().unwrap().chamadas.clone()
    }

    fn arquivo(pasta: &Pasta) -> Option<String> {
        std::fs::read_to_string(pasta.0.join(ARQUIVO)).ok()
    }

    #[test]
    fn cadastro_autentica_e_grava_a_senha_so_no_cofre() {
        let pasta = Pasta::nova("cadastro");
        let (app, r) = app(&pasta, &[]);
        let dto = app.adicionar_fonte_ams(entrada(" AMS-1 ", "ams.lab")).unwrap();
        assert_eq!((dto.id.as_str(), dto.porta, dto.conectada), ("ams-1", 9999, true));
        assert_eq!(
            app.cofre.ler("cofre://nokia-ams/ams-1/senha").unwrap().expor(),
            "senha-secreta"
        );
        let disco = arquivo(&pasta).unwrap();
        assert!(!disco.contains("secreta"), "senha no arquivo: {disco}");
        assert!(disco.contains("ab12"), "certificado fixado: {disco}");
        assert_eq!(chamadas(&r), ["login ams-1"]);
    }

    #[test]
    fn credencial_recusada_nao_grava_nada_e_tenta_uma_vez() {
        let pasta = Pasta::nova("recusa");
        let (app, r) = app(&pasta, &[]);
        r.lock().unwrap().recusar = true;
        let e = app.adicionar_fonte_ams(entrada("ams-1", "ams.lab")).unwrap_err();
        assert!(e.contains("recusou") && e.contains("Nada foi gravado"), "{e}");
        assert!(app.cofre.ler("cofre://nokia-ams/ams-1/senha").is_err());
        assert!(arquivo(&pasta).is_none());
        assert!(app.fontes_ams_de().is_empty());
        assert_eq!(chamadas(&r), ["login ams-1"]);
    }

    #[test]
    fn uma_sessao_por_ams_e_a_lista_de_olts_e_lida_uma_vez() {
        let pasta = Pasta::nova("sessao");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        let e = app.adicionar_fonte_ams(entrada("b", "AMS.LAB")).unwrap_err();
        assert!(e.contains("uma sessão por AMS"), "{e}");

        let olts = app.olts_ams_de("a").unwrap();
        assert_eq!((olts[0].ne_id, olts[0].regiao.as_str(), olts[0].origem), (9, "PAP 3", "AMS"));
        app.olts_ams_de("a").unwrap();
        assert_eq!(chamadas(&r), ["login a", "nes"]);
    }

    #[test]
    fn onts_do_ne_na_mesma_sessao_e_o_erro_do_ams_nao_vira_lista_vazia() {
        let pasta = Pasta::nova("onts-do-ne");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        let lidas = app.onts_do_ne_ams("a", 9).unwrap();
        assert_eq!((lidas.olt.as_str(), lidas.onts.len()), ("OLT-TESTE", 1));
        let ont = &lidas.onts[0];
        assert_eq!((ont.lt, ont.pon, ont.ont), (Some(4), Some(1), Some(7)));
        assert!(app.fdb_do_ne_ams("a", 9).unwrap_err().contains("nenhuma linha de FDB"));
        assert!(app.onts_do_ne_ams("a", 8).unwrap_err().contains("não está na lista"));
        r.lock().unwrap().sem_pai = true;
        assert!(app.onts_do_ne_ams("a", 9).unwrap_err().contains("negado"));
        assert_eq!(chamadas(&r), ["login a", "nes", "onts 9", "fdb 9", "onts 9"]);
    }

    /// ONT como a medida no AMS real: posição só no `moid`.
    fn ont_do_moid(slot: Option<u32>, porta: Option<u32>, ont: u32) -> OntDoNe {
        OntDoNe {
            moid: Some(format!("/elementNr=149/slotNr={slot:?}/portNr={porta:?}/ontNr={ont}")),
            nome_amigavel: None,
            posicao: None,
            slot_nr: slot,
            port_nr: porta,
            ont_nr: Some(ont),
            serial: Some(format!("TESTE{ont:07}")),
            alias1: None,
            alias2: None,
            loc_id: None,
        }
    }

    fn arvore(nome: &str, itens: Vec<OntDoNe>, no_teto: bool) -> OntsDoNeDto {
        let pasta = Pasta::nova(nome);
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        r.lock().unwrap().onts = Some((itens, no_teto));
        app.onts_do_ne_ams("a", 9).unwrap()
    }

    /// `(LT, PON, estado, ontNr das ONTs)`, na ordem da árvore.
    fn resumo(d: &OntsDoNeDto) -> Vec<(u32, u32, EstadoPon, Vec<u32>)> {
        d.lts
            .iter()
            .flat_map(|l| {
                l.pons.iter().map(|p| {
                    let onts = p.onts.iter().map(|&i| d.onts[i].ont.unwrap()).collect();
                    (l.lt, p.pon, p.estado, onts)
                })
            })
            .collect()
    }

    #[test]
    fn onts_agrupadas_por_lt_e_pon_pelo_moid_na_ordem_natural() {
        use EstadoPon::{ComOnus, SemOnu};
        let d = arvore(
            "arvore",
            vec![
                ont_do_moid(Some(4), Some(1), 1),
                ont_do_moid(Some(3), Some(3), 10),
                ont_do_moid(Some(3), Some(1), 10),
                ont_do_moid(Some(3), Some(1), 2),
            ],
            false,
        );
        assert_eq!(
            resumo(&d),
            [
                (1, 1, ComOnus, vec![2, 10]),
                (1, 2, SemOnu, vec![]),
                (1, 3, ComOnus, vec![10]),
                (2, 1, ComOnus, vec![1]),
            ]
        );
        assert!(d.lt_pelo_slot && !d.no_teto && d.sem_posicao.is_empty());
    }

    #[test]
    fn no_teto_a_pon_que_nao_veio_e_nao_carregada() {
        use EstadoPon::{ComOnus, NaoCarregada};
        let d = arvore("teto", vec![ont_do_moid(Some(9), Some(2), 1)], true);
        assert!(d.no_teto);
        assert_eq!(resumo(&d), [(7, 1, NaoCarregada, vec![]), (7, 2, ComOnus, vec![1])]);
    }

    #[test]
    fn ont_sem_slot_ou_porta_nao_some_e_impede_dizer_que_a_pon_esta_vazia() {
        let d = arvore(
            "sem-posicao",
            vec![
                ont_do_moid(None, Some(1), 4),
                ont_do_moid(Some(3), None, 5),
                // slotNr que não dá LT.
                ont_do_moid(Some(2), Some(1), 6),
                ont_do_moid(Some(3), Some(2), 7),
            ],
            false,
        );
        let fora: Vec<_> = d.sem_posicao.iter().map(|&i| d.onts[i].ont.unwrap()).collect();
        // Sem LT antes das que têm LT e não têm porta.
        assert_eq!(fora, [4, 6, 5]);
        assert_eq!(d.lts[0].pons[0].estado, EstadoPon::NaoCarregada);
        assert_eq!(serde_json::to_value(d.lts[0].pons[0].estado).unwrap(), "nao_carregada");
    }

    #[test]
    fn porta_absurda_nao_gera_milhares_de_pons() {
        let d = arvore("porta", vec![ont_do_moid(Some(3), Some(4_000_000), 1)], false);
        assert_eq!(d.lts[0].pons.len(), 1);
    }

    #[test]
    fn resposta_sem_onts_da_arvore_vazia() {
        let d = arvore("vazia", Vec::new(), false);
        assert!(d.onts.is_empty() && d.lts.is_empty() && d.sem_posicao.is_empty());
        assert!(!d.lt_pelo_slot);
    }

    #[test]
    fn busca_serial_no_servidor_nao_exige_olt_e_alias_exige() {
        let pasta = Pasta::nova("busca");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();

        // Alias sem OLT é recusado antes de tocar na sessão (LIKE sem neIds não foi medido — R1).
        let e = app.buscar_ont_ams("a", None, "alias", "cliente").unwrap_err();
        assert!(e.contains("exige escolher a OLT"), "{e}");
        // Entrada ruim idem.
        assert!(app.buscar_ont_ams("a", Some(9), "alias", "%%%").is_err());
        assert!(app.buscar_ont_ams("a", Some(9), "serial", "x").is_err());
        assert!(app.buscar_ont_ams("a", Some(9), "nome", "abc").is_err());
        assert_eq!(chamadas(&r), ["login a"]);

        // Serial sem OLT: busca em TODO o servidor, sem listar os NEs antes.
        let b = app.buscar_ont_ams("a", None, "serial", "teste:0000001").unwrap();
        assert_eq!(
            (b.ne_id, b.olt.as_deref(), b.valor.as_str(), b.no_teto),
            (None, None, "TESTE0000001", false)
        );
        assert_eq!(b.itens.len(), 1);
        assert_eq!(chamadas(&r), ["login a", "servidor TESTE0000001"]);

        let e = app.buscar_ont_ams("a", Some(1), "serial", "TESTE0000001").unwrap_err();
        assert!(e.contains("não está na lista"), "{e}");

        let b = app.buscar_ont_ams("a", Some(9), "serial", "teste:0000001").unwrap();
        assert_eq!(
            (b.ne_id, b.olt.as_deref(), b.valor.as_str(), b.no_teto),
            (Some(9), Some("OLT-TESTE"), "TESTE0000001", false)
        );
        let ont = &b.itens[0];
        assert_eq!(ont.caminho.as_deref(), Some("LT4 · PON 1 · ONT 7 (1/1/4/1/7)"));
        assert_eq!(ont.alias1.as_deref(), Some("cliente teste"));
        assert_eq!(ont.alias2, None);
        assert_eq!(ont.outros, [("outroAtributo".to_string(), "x".to_string())]);
        assert!(app.buscar_ont_ams("a", Some(9), "alias", "cliente").unwrap().itens.is_empty());
        assert_eq!(
            chamadas(&r),
            ["login a", "servidor TESTE0000001", "nes", "serial 9 TESTE0000001", "alias 9 cliente"]
        );
        assert!(app.detalhe_ont_ams("a", "/elementNr=1/ontNr=1").unwrap_err().contains("não devolveu"));
    }

    #[test]
    fn posicao_pelo_moid_so_com_slot_porta_e_ont() {
        let moid = "/elementNr=149/rackNr=1/subrackNr=1/slotNr=6/portNr=1/ontNr=122";
        assert_eq!(
            caminho_do_moid(moid).as_deref(),
            Some("LT4 · PON 1 · ONT 122 (pelo moid)")
        );
        assert_eq!(caminho_do_moid("/elementNr=149/ontNr=1"), None);
        assert_eq!(caminho_do_moid("/slotNr=2/portNr=1/ontNr=1"), None);
    }

    #[test]
    fn busca_no_servidor_mostra_o_nome_da_olt_pelo_element_nr() {
        let pasta = Pasta::nova("olt-do-agente");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        r.lock().unwrap().so_moid = true;

        // Sem resposta do mapeamento a busca vale assim mesmo, com uma tentativa só.
        r.lock().unwrap().sem_pai = true;
        let b = app.buscar_ont_ams("a", None, "serial", "TESTE0000001").unwrap();
        assert_eq!(b.itens.len(), 3);
        assert!(b.itens.iter().all(|o| o.olt.is_none() && o.ne_id.is_none()));
        assert_eq!(chamadas(&r), ["login a", "servidor TESTE0000001", "agente 149"]);

        r.lock().unwrap().sem_pai = false;
        r.lock().unwrap().chamadas.clear();
        for _ in 0..2 {
            let b = app.buscar_ont_ams("a", None, "serial", "TESTE0000001").unwrap();
            let onde: Vec<_> = b.itens.iter().map(|o| (o.ne_id, o.olt.as_deref())).collect();
            let olt = (Some(9), Some("OLT-TESTE"));
            assert_eq!(onde, [olt, olt, (None, None)]);
        }
        // Uma pergunta por agente e uma lista de NEs por sessão.
        assert_eq!(
            chamadas(&r),
            [
                "servidor TESTE0000001",
                "agente 149",
                "nes",
                "agente 7",
                "servidor TESTE0000001"
            ]
        );
    }

    #[test]
    fn sessao_que_cai_reconecta_uma_vez_na_proxima_operacao() {
        let pasta = Pasta::nova("queda");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        r.lock().unwrap().derrubar = true;
        let e = app.olts_ams_de("a").unwrap_err();
        assert!(e.contains("caiu ou expirou") && e.contains("reconectar"), "{e}");
        assert!(!app.fontes_ams_de()[0].conectada);
        assert_eq!(chamadas(&r), ["login a", "nes", "fechou"]);

        app.olts_ams_de("a").unwrap();
        let dto = &app.fontes_ams_de()[0];
        assert!(dto.conectada && dto.motivo.is_none());
        // Reconectar fecha a anterior antes de abrir a nova; sair do app fecha a atual.
        app.reconectar_fonte_ams("a").unwrap();
        app.ams.encerrar();
        assert_eq!(
            chamadas(&r)[3..],
            ["login a", "nes", "fechou", "login a", "fechou"]
        );
    }

    /// Fonte já cadastrada (senha no cofre), sem sessão e sem motivo.
    pub(crate) fn sem_sessao(app: &Aplicacao, id: &str) {
        let cfg = entrada(id, "ams.lab").config().unwrap();
        escrever(&app.ams.fontes).push(Arc::new(FonteAms::nova(cfg, Conexao::default())));
    }

    pub(crate) const SENHA_A: [(&str, &str); 1] = [("cofre://nokia-ams/a/senha", "s")];

    #[test]
    fn sem_sessao_com_senha_no_cofre_abre_sozinho() {
        let pasta = Pasta::nova("auto");
        let (app, r) = app(&pasta, &SENHA_A);
        sem_sessao(&app, "a");
        assert_eq!(app.olts_ams_de("a").unwrap().len(), 1);
        assert!(app.fontes_ams_de()[0].conectada);
        assert_eq!(chamadas(&r), ["login a", "nes"]);
    }

    #[test]
    fn motivo_antigo_nao_bloqueia_o_login_automatico() {
        let pasta = Pasta::nova("motivo");
        let (app, r) = app(&pasta, &SENHA_A);
        sem_sessao(&app, "a");
        r.lock().unwrap().sem_rede = true;
        let e = app.olts_ams_de("a").unwrap_err();
        assert!(e.contains("login automático falhou"), "{e}");
        assert!(app.fontes_ams_de()[0].motivo.is_some());

        r.lock().unwrap().sem_rede = false;
        app.olts_ams_de("a").unwrap();
        assert!(app.fontes_ams_de()[0].motivo.is_none());
        assert_eq!(chamadas(&r), ["login a", "login a", "nes"]);
    }

    #[test]
    fn recusa_por_limite_de_sessoes_nao_marca_e_tenta_de_novo() {
        let pasta = Pasta::nova("limite");
        let (app, r) = app(&pasta, &SENHA_A);
        sem_sessao(&app, "a");
        r.lock().unwrap().limite = true;
        for _ in 0..2 {
            let e = app.olts_ams_de("a").unwrap_err();
            assert!(e.contains("limite de sessões desta conta"), "{e}");
            assert!(e.contains("Max number of sessions reached"), "{e}");
        }
        assert!(!app.ams.configs()[0].recusada);

        r.lock().unwrap().limite = false;
        app.olts_ams_de("a").unwrap();
        assert_eq!(chamadas(&r), ["login a", "login a", "login a", "nes"]);
    }

    #[test]
    fn recusa_de_senha_marca_bloqueia_e_guarda_a_resposta_do_ams() {
        let pasta = Pasta::nova("senha-recusada");
        let (app, r) = app(&pasta, &SENHA_A);
        sem_sessao(&app, "a");
        r.lock().unwrap().recusar = true;
        for _ in 0..3 {
            let e = app.olts_ams_de("a").unwrap_err();
            assert!(e.contains("Resposta do AMS: não"), "{e}");
        }
        assert_eq!(chamadas(&r), ["login a"]);
        let disco = arquivo(&pasta).unwrap();
        assert!(disco.contains("\"recusada\": true"), "{disco}");
        assert!(disco.contains("\"recusa\": \"não\""), "{disco}");
    }

    #[test]
    fn trocar_de_servidor_reusa_as_sessoes_e_sair_fecha_todas() {
        let pasta = Pasta::nova("troca");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "um.lab")).unwrap();
        app.adicionar_fonte_ams(entrada("b", "dois.lab")).unwrap();
        for id in ["a", "b", "a", "b"] {
            app.olts_ams_de(id).unwrap();
        }
        assert_eq!(chamadas(&r), ["login a", "login b", "nes", "nes"]);
        assert!(app.fontes_ams_de().iter().all(|f| f.conectada));

        app.ams.encerrar();
        assert_eq!(chamadas(&r)[4..], ["fechou", "fechou"]);
        // Depois de sair não sobra sessão aberta: o que ainda logar é solto na hora.
        assert!(app.olts_ams_de("a").unwrap_err().contains("fechando"));
        assert_eq!(chamadas(&r)[6..], ["login a", "fechou"]);
    }

    #[test]
    fn reabertura_que_falha_tenta_uma_vez_por_operacao() {
        for (nome, recusa) in [("volta-rede", false), ("volta-senha", true)] {
            let pasta = Pasta::nova(nome);
            let (app, r) = app(&pasta, &[]);
            app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
            r.lock().unwrap().derrubar = true;
            assert!(app.olts_ams_de("a").is_err());
            {
                let mut r = r.lock().unwrap();
                r.recusar = recusa;
                r.sem_rede = !recusa;
                r.chamadas.clear();
            }
            let e = app.olts_ams_de("a").unwrap_err();
            assert!(e.contains("reconexão automática falhou"), "{e}");
            assert_eq!(chamadas(&r), ["login a"]);
            assert!(app.olts_ams_de("a").is_err());
            assert!(app.olts_ams_de("a").is_err());
            let dto = &app.fontes_ams_de()[0];
            assert!(!dto.conectada);
            let motivo = dto.motivo.clone().unwrap();
            assert!(motivo.contains("login automático falhou"), "{motivo}");
            // Rede: uma tentativa por operação. Senha recusada: só a primeira.
            assert_eq!(chamadas(&r).len(), if recusa { 1 } else { 3 });
            // Senha recusada na tentativa automática fica marcada no disco.
            let disco = arquivo(&pasta).unwrap();
            assert!(disco.contains(&format!("\"recusada\": {recusa}")), "{disco}");
        }
    }

    #[test]
    fn login_recusado_no_start_nao_tenta_sozinho() {
        let pasta = Pasta::nova("start-recusa");
        {
            let (app, _) = app(&pasta, &[]);
            app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        }
        let (app, r) = app(&pasta, &[("cofre://nokia-ams/a/senha", "velha")]);
        r.lock().unwrap().recusar = true;
        app.carregar_fontes_ams();
        assert!(app.olts_ams_de("a").is_err());
        assert!(app.olts_ams_de("a").is_err());
        assert_eq!(chamadas(&r), ["login a"]);
    }

    #[test]
    fn remover_fonte_tira_config_senha_e_sessao() {
        let pasta = Pasta::nova("remover");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        assert!(arquivo(&pasta).unwrap().contains("ab12"));

        app.remover_fonte_ams("a").unwrap();
        assert!(app.fontes_ams_de().is_empty());
        assert_eq!(arquivo(&pasta).unwrap().trim(), "[]");
        assert!(app.cofre.ler("cofre://nokia-ams/a/senha").is_err());
        assert_eq!(chamadas(&r), ["login a", "fechou"]);
        assert!(app.remover_fonte_ams("a").unwrap_err().contains("desconhecida"));
    }

    #[test]
    fn start_reconecta_e_senha_recusada_nao_se_repete() {
        let pasta = Pasta::nova("start");
        let senhas = [("cofre://nokia-ams/a/senha", "velha")];
        {
            let (app, _) = app(&pasta, &[]);
            app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        }
        // Sem cadastro, o start não cria arquivo.
        let vazia = Pasta::nova("start-vazio");
        app(&vazia, &[]).0.carregar_fontes_ams();
        assert!(arquivo(&vazia).is_none());

        let (app1, r) = app(&pasta, &senhas);
        app1.carregar_fontes_ams();
        assert!(app1.fontes_ams_de()[0].conectada);
        assert_eq!(chamadas(&r), ["login a"]);
        drop(app1);

        let (app2, r) = app(&pasta, &senhas);
        r.lock().unwrap().recusar = true;
        app2.carregar_fontes_ams();
        assert!(!app2.fontes_ams_de()[0].conectada);
        assert!(app2.avisos_de()[0].contains("recusou"));
        assert!(app2.reconectar_fonte_ams("a").unwrap_err().contains("já recusou"));
        assert_eq!(chamadas(&r), ["login a"]);
        drop(app2);

        // Outra execução: nem tenta. Cadastrar de novo com o mesmo id destrava.
        let (app3, r) = app(&pasta, &senhas);
        app3.carregar_fontes_ams();
        assert!(chamadas(&r).is_empty());
        assert!(app3.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap().conectada);
        assert_eq!(app3.fontes_ams_de().len(), 1);
        assert!(arquivo(&pasta).unwrap().contains("\"recusada\": false"));
    }

    #[test]
    fn senha_ausente_no_cofre_e_resolvida_regravando_a_credencial() {
        let pasta = Pasta::nova("sem-cofre");
        {
            let (app, _) = app(&pasta, &[]);
            app.adicionar_fonte_ams(entrada("ams-1", "ams.lab")).unwrap();
        }
        let (app, r) = app(&pasta, &[]);
        app.carregar_fontes_ams();
        // A tela acha o servidor pelo id entre aspas: o formato do aviso é contrato.
        let aviso = app.avisos_de()[0].clone();
        assert!(
            aviso.starts_with("fonte AMS 'ams-1' sem sessão: credencial ausente no cofre"),
            "{aviso}"
        );
        assert!(chamadas(&r).is_empty());

        let dto = app.adicionar_fonte_ams(regravacao("ams.lab", "senha-nova")).unwrap();
        assert!(dto.conectada && dto.motivo.is_none());
        assert_eq!(senha_no_cofre(&app), "senha-nova");
        assert_eq!(app.fontes_ams_de().len(), 1);
        assert_eq!(chamadas(&r), ["login ams-1"]);
    }

    #[test]
    fn recadastrar_o_mesmo_id_so_substitui_se_o_ams_aceitar() {
        let pasta = Pasta::nova("regravar");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("ams-1", "ams.lab")).unwrap();
        app.olts_ams_de("ams-1").unwrap();

        r.lock().unwrap().recusar = true;
        let e = app.adicionar_fonte_ams(regravacao("ams.lab", "errada")).unwrap_err();
        assert!(e.contains("recusou"), "{e}");
        assert!(app.fontes_ams_de()[0].conectada);
        assert_eq!(senha_no_cofre(&app), "senha-secreta");

        r.lock().unwrap().recusar = false;
        assert!(app.adicionar_fonte_ams(regravacao("ams.lab", "senha-nova")).unwrap().conectada);
        assert_eq!(senha_no_cofre(&app), "senha-nova");
        // Outro endereço, sem `regravar`: também substitui, sem herdar o certificado.
        let outra = FonteAmsEntrada {
            senha: "senha-3".into(),
            ..entrada("ams-1", "outro.lab")
        };
        assert_eq!(app.adicionar_fonte_ams(outra).unwrap().host, "outro.lab");
        assert_eq!(senha_no_cofre(&app), "senha-3");
        assert_eq!(app.fontes_ams_de().len(), 1);
        let disco = arquivo(&pasta).unwrap();
        assert!(disco.contains("outro.lab") && !disco.contains("ams.lab"), "{disco}");
        assert_eq!(
            chamadas(&r),
            ["login ams-1", "nes", "login ams-1", "login ams-1", "fechou", "login ams-1", "fechou"]
        );
        let fixado = Some("ab12".to_string());
        assert_eq!(r.lock().unwrap().certificados, [None, fixado.clone(), fixado, None]);
    }

    #[test]
    fn ip_mac_e_auth_viram_campo_e_o_resto_e_agrupado_sem_sumir() {
        let par = |n: &str, v: &str| (n.to_string(), v.to_string());
        let dto = ont_dto(&Achado {
            atributos: vec![
                par("elementNr", "149"),
                par("eponOntMngIpAddr", "192.0.2.2"),
                par("gponOntIpHostIpAddress", "null"),
                par("gponOntIpHostIpAddress", "192.0.2.1"),
                par("eponOntMacAddress", "00:00:5E:00:53:01"),
                par("bponOntLogicalAuthID", "auth-teste"),
                par("VOIP_USER", "u"),
                par("bponPotsPortCustomerInfo", "p"),
                par(cliente::ATRIBUTO_ALIAS1, "um"),
                par(cliente::ATRIBUTO_ALIAS1, "outro"),
            ],
            ..achado()
        });
        // GPON tem preferência; o IP EPON, diferente, continua na tela.
        assert_eq!(dto.ip_gerencia.as_deref(), Some("192.0.2.1"));
        assert_eq!(dto.mac.as_deref(), Some("00:00:5E:00:53:01"));
        assert_eq!(dto.auth_logico.as_deref(), Some("auth-teste"));
        assert_eq!(dto.alias1.as_deref(), Some("um"));
        assert_eq!(
            dto.outros,
            [
                par("elementNr", "149"),
                par("eponOntMngIpAddr", "192.0.2.2"),
                par("VOIP_USER", "u"),
                par("bponPotsPortCustomerInfo", "p"),
                par(cliente::ATRIBUTO_ALIAS1, "outro"),
            ]
        );
        let familias: Vec<_> = dto.grupos.iter().map(|g| g.familia).collect();
        assert_eq!(familias, ["cadastro", "SIP/VoIP", "POTS", "IP/MAC", "resto"]);
        let agrupados: usize = dto.grupos.iter().map(|g| g.atributos.len()).sum();
        assert_eq!(agrupados, dto.outros.len());
        assert!(dto.aviso_operacional.contains("vêm do NE"));
    }

    #[test]
    fn caminho_so_sai_do_formato_medido() {
        assert_eq!(
            caminho_legivel("NE:R1.S1.LT4.PON1.ONT122").as_deref(),
            Some("LT4 · PON 1 · ONT 122 (1/1/4/1/122)")
        );
        for ruim in ["", "NE", "NE:R1.S1.LT4.PON1", "NE:R1.S1.LT4.PON1.ONT2.X", "NE:S1.R1"] {
            assert_eq!(caminho_legivel(ruim), None, "{ruim}");
        }
    }
}
