//! Ponte entre a UI e o NE — fontes cadastradas: as fixtures embutidas (mock) e o NE ao vivo.
//!
//! Duas regras:
//! - **Todo acesso passa por `CanonicalCmd`** — a UI nunca lê campo de struct direto do mock.
//!   Trocar o mock pelo NE real não muda nenhum comando daqui: muda qual `Transport` responde.
//! - **A UI nunca recebe mais do que precisa**: os DTOs são achatados e trazem rótulo pronto
//!   (estado, tecnologia), porque formatação de domínio na tela é onde o legado erra primeiro.
//!
//! Escopo da v1 operacional (leitura ao vivo): com fonte ao vivo, **escritas** e a **análise de
//! massiva por hora de queda** ficam desligadas — o NE não informa hora de queda e nenhuma escrita
//! foi executada em equipamento (`docs/DECISOES.md`, 23/12/2026).

use crate::ao_vivo::{self, ConfigAoVivo, FonteAoVivoEntrada};
use crate::guarda::{agora_utc, Auditoria, Guarda, Pedido, RegistroAuditoria, TipoEscrita};
use gpon_cofre::Cofre;
use gpon_transport::analise::{agrupar_massiva, JANELA_PADRAO_MIN};
use gpon_transport::result::FichaOnu;
use gpon_transport::testing::bloquear;
use gpon_transport::{
    CanonicalCmd, CanonicalResult, CriterioBusca, Module, OltId, OnuId, OrdemOnu, Page, PonRef,
    ProfileKind, SegmentoOnu, SourceId, Transport, TransportError,
};
use mock_ne_nokia::{Fixture, ModeloNe};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

/// Um NE carregado: a identidade (fonte) e o transporte que responde por ele.
pub struct Ne {
    pub fonte: SourceId,
    pub rotulo: String,
    pub perfil: String,
    pub modelo: String,
    pub host: String,
    pub protocolo: String,
    pub credencial_ref: String,
    pub olt_ids: Vec<OltId>,
    /// `true` = NE de verdade (telnet). Na v1 isso desliga escrita e massiva.
    pub ao_vivo: bool,
    /// Presente só em fonte ao vivo — é o que vai para `fontes_ao_vivo.json` (sem segredo).
    pub config: Option<ConfigAoVivo>,
    pub(crate) transporte: Option<Box<dyn Transport>>,
    pub(crate) motivo_sem_sessao: Option<String>,
    /// Sinal de queda da sessão ao vivo ([`crate::ao_vivo`]).
    pub(crate) queda: Arc<ao_vivo::Queda>,
}

impl Ne {
    pub fn conectada(&self) -> bool {
        self.transporte.is_some()
    }

    pub fn modulo(&self) -> String {
        self.transporte
            .as_ref()
            .map(|t| t.module().tag().to_string())
            .unwrap_or_else(|| "A".to_string())
    }

    /// O transporte desta fonte, ou o motivo de não haver sessão.
    pub fn transporte(&self) -> Result<&dyn Transport, String> {
        match &self.transporte {
            Some(t) => Ok(t.as_ref()),
            None => Err(format!(
                "fonte {} sem sessão: {}",
                self.rotulo,
                self.motivo_sem_sessao.as_deref().unwrap_or("sessão não aberta")
            )),
        }
    }
}

pub struct Aplicacao {
    pub(crate) nes: RwLock<Vec<Arc<Ne>>>,
    /// Quem abre as sessões ao vivo (telnet; os testes trocam por um de mentira).
    pub(crate) abridor: ao_vivo::Abridor,
    dir_dados: RwLock<Option<PathBuf>>,
    avisos: Mutex<Vec<String>>,
    /// Cofre do sistema (keyring na casca; em memória nos testes). Sem auto-seed.
    pub cofre: Box<dyn Cofre>,
    pub guarda: Guarda,
    pub auditoria: Auditoria,
    /// Fontes no servidor AMS ([`crate::ams`]) — canal separado das fontes de NE.
    pub ams: crate::ams::FontesAms,
}

impl Aplicacao {
    /// Carrega os três perfis das fixtures embutidas (piloto A primeiro). Falhar aqui é bug de
    /// build, não de ambiente: por isso o `expect` (e o CI roda este caminho nos testes).
    pub fn carregar(cofre: Box<dyn Cofre>) -> Self {
        let mut nes = Vec::new();
        for (modelo, rotulo) in [
            (ModeloNe::Nokia7360, "lab-nokia-7360"),
            (ModeloNe::Ma5800, "lab-ma5800"),
            (ModeloNe::Ma5600t, "lab-ma5600t"),
        ] {
            let f = Fixture::carregar_embutido(modelo).expect("fixture embutida inválida");
            let fonte = f.transporte.fontes[0].clone();
            let olt_ids = f.transporte.olts.iter().map(|o| o.id.clone()).collect();
            let modelo_do_ne = f.transporte.olts[0].modelo.clone();
            nes.push(Arc::new(Ne {
                fonte: fonte.id.clone(),
                rotulo: rotulo.to_string(),
                perfil: modelo.perfil().to_string(),
                modelo: modelo_do_ne,
                host: fonte.host.clone(),
                protocolo: fonte.protocolo.clone(),
                credencial_ref: fonte.credencial_ref.clone(),
                olt_ids,
                ao_vivo: false,
                config: None,
                transporte: Some(Box::new(f.transporte)),
                motivo_sem_sessao: None,
                queda: Arc::default(),
            }));
        }
        // Duas fixtures com a MESMA fonte fariam `ne(fonte)` devolver o NE errado, e a tela diria
        // "a fonte X não serve a OLT Y" em vez de mostrar o dado. Dado embutido contraditório não
        // pode passar calado: falha aqui, no start.
        let mut vistas = std::collections::BTreeSet::new();
        for ne in &nes {
            assert!(
                vistas.insert(ne.fonte.as_str().to_string()),
                "duas fixtures declaram a fonte '{}': a busca por fonte devolveria o NE errado",
                ne.fonte.as_str()
            );
        }
        Self {
            nes: RwLock::new(nes),
            abridor: ao_vivo::abridor_real(),
            dir_dados: RwLock::new(None),
            avisos: Mutex::new(Vec::new()),
            cofre,
            guarda: Guarda::default(),
            auditoria: Auditoria::default(),
            ams: crate::ams::FontesAms::default(),
        }
    }

    pub fn definir_dir_dados(&self, dir: PathBuf) {
        if let Ok(mut d) = self.dir_dados.write() {
            *d = Some(dir);
        }
    }

    pub fn avisos_de(&self) -> Vec<String> {
        self.avisos.lock().map(|v| v.clone()).unwrap_or_default()
    }

    pub(crate) fn avisar(&self, msg: String) {
        if let Ok(mut v) = self.avisos.lock() {
            v.push(msg);
        }
    }

    /// `<dados do app>/<nome>`; `None` antes de o diretório ser definido (testes, smoke).
    pub(crate) fn caminho_em_dados(&self, nome: &str) -> Option<PathBuf> {
        self.dir_dados
            .read()
            .ok()
            .and_then(|d| d.clone())
            .map(|d| d.join(nome))
    }

    pub(crate) fn caminho_fontes(&self) -> Option<PathBuf> {
        self.caminho_em_dados("fontes_ao_vivo.json")
    }

    fn lista(&self) -> Result<std::sync::RwLockReadGuard<'_, Vec<Arc<Ne>>>, String> {
        self.nes.read().map_err(|_| "lista de fontes envenenada".to_string())
    }

    /// Fontes cadastradas (cópia dos `Arc` — barato e sem segurar o lock).
    pub fn nes(&self) -> Vec<Arc<Ne>> {
        self.rebaixar_caidas();
        self.lista().map(|l| l.clone()).unwrap_or_default()
    }

    /// A fonte que vai atender uma operação: se a sessão dela caiu, gasta aqui a **única**
    /// tentativa automática de reconexão.
    pub fn ne(&self, fonte: &str) -> Result<Arc<Ne>, String> {
        self.rebaixar_caidas();
        let ne = self.ne_atual(fonte)?;
        self.religar_se_caiu(ne)
    }

    /// Consulta pura: não toca na rede.
    pub(crate) fn ne_atual(&self, fonte: &str) -> Result<Arc<Ne>, String> {
        self.lista()?
            .iter()
            .find(|ne| ne.fonte.as_str() == fonte)
            .cloned()
            .ok_or_else(|| format!("fonte desconhecida: {fonte}"))
    }

    /// O pedido de escrita carrega a OLT, não a fonte: quem sabe qual NE serve é o app.
    pub fn ne_por_olt(&self, olt: &str) -> Result<Arc<Ne>, String> {
        self.lista()?
            .iter()
            .find(|ne| ne.olt_ids.iter().any(|o| o.as_str() == olt))
            .cloned()
            .ok_or_else(|| format!("nenhuma fonte serve a OLT {olt}"))
    }

    fn guardar_configs(&self) -> Result<(), String> {
        let Some(caminho) = self.caminho_fontes() else {
            return Ok(());
        };
        let cfgs: Vec<ConfigAoVivo> =
            self.lista()?.iter().filter_map(|ne| ne.config.clone()).collect();
        ao_vivo::gravar_arquivo(&caminho, &cfgs)
    }

    /// Ler as fontes ao vivo salvas e **tentar** abrir as sessões. Login que falha não apaga o
    /// cadastro: a fonte entra sem sessão, com o motivo, e a tela oferece reconectar.
    pub fn carregar_fontes_ao_vivo(&self) {
        let Some(caminho) = self.caminho_fontes() else {
            return;
        };
        let cfgs = match ao_vivo::ler_arquivo(&caminho) {
            Ok(c) => c,
            Err(e) => {
                self.avisar(format!("fontes ao vivo não carregadas: {e}"));
                return;
            }
        };
        let mut novos: Vec<Arc<Ne>> = Vec::new();
        for cfg in cfgs {
            let ne = match ao_vivo::conectar(&self.abridor, &cfg, self.cofre.as_ref()) {
                Ok(ne) => ne,
                Err(motivo) => {
                    self.avisar(format!("fonte '{}' sem sessão: {motivo}", cfg.id));
                    ao_vivo::ne_sem_sessao(&cfg, motivo)
                }
            };
            novos.push(Arc::new(ne));
        }
        if !novos.is_empty() {
            if let Ok(mut l) = self.nes.write() {
                l.extend(novos);
            }
        }
    }

    /// Cadastra uma fonte ao vivo: autentica primeiro, grava o segredo no cofre depois.
    /// Nada é gravado se o login falhar (credencial que não autentica não entra no cofre).
    /// Id de fonte ao vivo já cadastrada = edição: substitui a config, os segredos e a sessão.
    pub fn adicionar_fonte_ao_vivo(&self, entrada: FonteAoVivoEntrada) -> Result<FonteDto, String> {
        let cfg = entrada.config()?;
        if self.lista()?.iter().any(|ne| ne.fonte.as_str() == cfg.id && ne.config.is_none()) {
            return Err(format!("já existe fonte com id '{}' (fixture embutida)", cfg.id));
        }

        let tl1_senha = entrada.tl1_senha.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let ne = ao_vivo::conectar_com(&self.abridor, &cfg, &entrada.cli_senha, tl1_senha)?;

        // Sem TL1 no cadastro novo, o segredo TL1 antigo sai do cofre.
        ao_vivo::trocar_segredos(
            self.cofre.as_ref(),
            &[(cfg.ref_cli(), Some(entrada.cli_senha.as_str())), (cfg.ref_tl1(), tl1_senha)],
        )?;

        let ne = Arc::new(ne);
        let dto = fonte_dto(&ne);
        // A sessão substituída só é solta no fim, fora da trava da lista.
        let _substituida = {
            let mut lista =
                self.nes.write().map_err(|_| "lista de fontes envenenada".to_string())?;
            match lista.iter().position(|n| n.fonte.as_str() == cfg.id) {
                Some(i) => Some(std::mem::replace(&mut lista[i], ne)),
                None => {
                    lista.push(ne);
                    None
                }
            }
        };
        if let Err(e) = self.guardar_configs() {
            self.avisar(format!("fonte '{}' cadastrada, mas não gravada em disco: {e}", cfg.id));
        }
        Ok(dto)
    }

    /// Abre sessão nova para uma fonte ao vivo já cadastrada (o operador manda, não é loop).
    pub fn reconectar_fonte_ao_vivo(&self, id: &str) -> Result<FonteDto, String> {
        // `ne_atual`: o "reconectar" é um login só, sem a tentativa automática antes.
        let atual = self.ne_atual(id)?;
        let cfg = atual
            .config
            .clone()
            .ok_or_else(|| format!("fonte '{id}' não é ao vivo (fixture embutida)"))?;
        let _vez = atual.queda.vez();
        let novo = match ao_vivo::conectar(&self.abridor, &cfg, self.cofre.as_ref()) {
            Ok(ne) => Arc::new(ne),
            Err(motivo) => {
                self.substituir(id, Arc::new(ao_vivo::ne_sem_sessao(&cfg, motivo.clone())));
                return Err(format!("reconectar '{id}' falhou: {motivo}"));
            }
        };
        let dto = fonte_dto(&novo);
        self.substituir(id, novo);
        Ok(dto)
    }

    fn substituir(&self, id: &str, novo: Arc<Ne>) {
        if let Ok(mut l) = self.nes.write() {
            if let Some(pos) = l.iter().position(|n| n.fonte.as_str() == id) {
                l[pos] = novo;
            }
        }
    }
}

/// Verdadeiro quando a fonte é NE real (v1: escritas e massiva desligadas).
fn ao_vivo(ne: &Ne) -> bool {
    ne.ao_vivo
}

// ---------- DTOs (o que a tela recebe) ----------

#[derive(Serialize)]
pub struct FonteDto {
    pub id: String,
    pub rotulo: String,
    pub perfil: String,
    pub modelo: String,
    pub host: String,
    pub protocolo: String,
    pub modulo: String,
    /// `true` = NE ao vivo (telnet). Na v1 a tela desliga escrita e massiva.
    pub ao_vivo: bool,
    /// `false` = cadastro existe mas a sessão não está aberta (ver `motivo`).
    pub conectada: bool,
    pub motivo: Option<String>,
}

fn fonte_dto(ne: &Ne) -> FonteDto {
    FonteDto {
        id: ne.fonte.as_str().to_string(),
        rotulo: ne.rotulo.clone(),
        perfil: ne.perfil.clone(),
        modelo: ne.modelo.clone(),
        host: ne.host.clone(),
        protocolo: ne.protocolo.clone(),
        modulo: ne.modulo(),
        ao_vivo: ne.ao_vivo,
        conectada: ne.conectada(),
        motivo: ne.motivo_sem_sessao.clone(),
    }
}

#[derive(Serialize, Debug)]
pub struct OltDto {
    pub id: String,
    pub modelo: String,
    pub vendor: String,
    pub ip: String,
    pub sw_version: String,
    pub slots: u16,
    /// `None` = o NE não informou uptime (não é zero!).
    pub uptime_dias: Option<u64>,
    pub temperatura_c: Option<i16>,
}

#[derive(Serialize, Clone)]
pub struct PonDto {
    pub olt: String,
    pub rack: u8,
    pub subrack: u8,
    pub slot: u8,
    pub porta: u8,
    pub rotulo: String,
    pub tecnologia: String,
    pub admin_up: bool,
    pub split_ratio: u8,
    pub onus: u32,
}

#[derive(Serialize, Debug, Clone)]
pub struct OnuDto {
    pub id: String,
    pub olt: String,
    pub rack: u8,
    pub subrack: u8,
    pub slot: u8,
    pub porta: u8,
    pub sn: String,
    /// `None` = o NE não informou MAC.
    pub mac: Option<String>,
    pub nome: String,
    pub descricao: String,
    pub estado: String,
    pub modelo_hw: String,
    pub modelo_sw: String,
    pub vendor: String,
    /// `None` = o NE não informou distância (não é zero!).
    pub distancia_m: Option<u32>,
    /// `None` = o NE não informou a hora da **queda** (não é "agora"!).
    pub ultima_queda: Option<String>,
    /// `None` = o NE não informou a hora do **retorno** (ou a ONU não voltou).
    pub ultimo_up: Option<String>,
    /// `None` = o NE não informou o motivo ("LOS", "DyingGasp").
    pub motivo_queda: Option<String>,
    /// Ficha do AID: só o `get_onu` preenche (a listagem não pergunta ONU por ONU — R1).
    #[serde(flatten)]
    pub ficha: FichaDto,
    pub aviso_ficha: Option<String>,
}

macro_rules! ficha_dto {
    ($($campo:ident),+ $(,)?) => {
        /// [`FichaOnu`] na tela. `None` = o NE não informou.
        #[derive(Serialize, Debug, Clone, Default)]
        pub struct FichaDto { $(pub $campo: Option<String>,)+ }

        impl From<FichaOnu> for FichaDto {
            fn from(f: FichaOnu) -> Self {
                // desestrutura sem `..`: campo novo no núcleo quebra a compilação aqui
                let FichaOnu { $($campo,)+ } = f;
                Self { $($campo,)+ }
            }
        }
    };
}

ficha_dto!(
    vendor_id, equip_id, eqpt_ver_num, sw_ver_act, sw_ver_psv, num_tconts, num_trf_sched,
    num_prio_queues, act_ont_type, actual_us_rate, template_name, cfgfile1_ver_act,
    cfgfile1_ver_psv, cfgfile2_ver_act, cfgfile2_ver_psv, oper_spec_ver, sn_bundle_status,
    act_txpower_ctrl, auto_prov_status, admin_state, planned_us_rate, subsloc_id, fec_up,
    sw_ver_pland, sw_dnload_version, plnd_var, voip_allowed,
);

#[derive(Serialize, Debug, Clone)]
pub struct PaginaOnusDto {
    /// Total no NE, não o tamanho da página.
    pub total: usize,
    pub itens: Vec<OnuDto>,
    /// Explica degradação na cara do operador (ex.: NE sem hora de queda).
    pub aviso: Option<String>,
    pub modulo: String,
}

#[derive(Serialize)]
pub struct BuscaDto {
    pub criterio: String,
    pub valor: String,
    /// Zero, um ou vários (ALIAS não é único).
    pub itens: Vec<OnuDto>,
    pub aviso: Option<String>,
    pub modulo: String,
}

/// A fonte/OLT por onde a busca geral passou.
#[derive(Serialize, Debug, Clone)]
pub struct FonteBuscaDto {
    pub id: String,
    pub rotulo: String,
    pub host: String,
}

/// Fonte que **não respondeu** à busca (sem sessão, recusa, erro): não é "não achou".
#[derive(Serialize, Debug)]
pub struct NaoConsultadaDto {
    pub fonte: FonteBuscaDto,
    pub motivo: String,
}

/// Resultado da busca por SN em todas as fontes ([`busca_em_todas_de`]).
#[derive(Serialize, Debug)]
pub struct BuscaTodasDto {
    pub criterio: String,
    pub valor: String,
    /// Vazio = nenhuma fonte consultada devolveu a ONU.
    pub itens: Vec<OnuDto>,
    pub aviso: Option<String>,
    pub modulo: String,
    /// Onde a ONU foi achada — vale para todos os `itens`.
    pub achada_em: Option<FonteBuscaDto>,
    /// Fontes que responderam, na ordem da consulta.
    pub consultadas: Vec<FonteBuscaDto>,
    pub nao_consultadas: Vec<NaoConsultadaDto>,
}

#[derive(Serialize, Debug)]
pub struct QuedaDto {
    /// Id da ONU — é o que permite clicar na linha e abrir o cliente (§7.4).
    pub id: String,
    pub sn: String,
    pub nome: String,
    /// Hora da queda, como o NE mandou.
    pub quando: String,
    /// Hora do retorno; `None` = não voltou ou o NE não informa.
    pub ultimo_up: Option<String>,
    /// Motivo no vocabulário do NE.
    pub motivo: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct ClusterDto {
    /// Hora da queda mais antiga do grupo (texto do NE, sem reformatar).
    pub inicio: String,
    pub fim: String,
    pub tamanho: usize,
    pub duracao_min: i64,
    pub quedas: Vec<QuedaDto>,
}

#[derive(Serialize, Debug)]
pub struct MassivaDto {
    pub janela_min: i64,
    /// ONUs da PON que entraram na análise (as que têm hora de queda).
    pub com_hora: usize,
    /// ONUs da PON sem hora de queda — a tela precisa dizer isso, não esconder.
    pub sem_hora: usize,
    /// Maior grupo = candidato a massiva.
    pub maior_cluster: usize,
    pub clusters: Vec<ClusterDto>,
    pub modulo: String,
}

// ---------- recusas: o motivo real para o operador ----------

/// Por que o adaptador A não atende a operação (ids da §1.3). `None` = sem motivo específico.
pub fn motivo_nao_suportado(operacao: &str) -> Option<&'static str> {
    Some(match operacao {
        "list_services" | "list_onu_register_history" => {
            "sem comando medido no NE 7360 — ver docs/FASE2-MAPA.md §3.3"
        }
        "get_performance" => {
            "no NE 7360 só o contador TC do intervalo corrente tem comando medido (canal CLI)"
        }
        "list_tasks/get_task" | "list_tasks" | "get_task" | "download_backup" => {
            "há evidência em disco, mas sem comando medido no NE 7360 — ver docs/FASE2-MAPA.md §3.3"
        }
        "cancel_task" => "sem evidência em A — ver docs/FASE2-MAPA.md §2",
        "ack_alarm/clear_alarm" | "ack_alarm" | "clear_alarm" => {
            "escrita nunca executada em equipamento (depende de playbook) — ver docs/FASE2-MAPA.md §2"
        }
        "authorize_onu" | "deauthorize_onu" | "reset_onu" | "set_onu_description"
        | "add_service" | "remove_service" | "upgrade_ont_firmware" | "batch_upgrade"
        | "backup_ne/restore_ne" | "create_profile/delete_profile/apply_profile" => {
            "escrita não executada em equipamento (a v1 é só leitura) — ver docs/FASE2-MAPA.md §3.3"
        }
        "find_onu_by_sn" => {
            "no NE 7360 só a busca por SN tem comando medido; alias/descrição vem do AMS"
        }
        "list_onus" => "no NE 7360 a listagem é por PON; a OLT inteira exigiria varredura (R1)",
        "list_profiles" | "get_profile" => {
            "no NE 7360 só os perfis bandwidth e line têm comando medido"
        }
        "get_onu" | "list_alarms" => "vai pelo TL1 e esta fonte não tem sessão TL1",
        "export_inventory" => {
            "exportar o inventário inteiro exigiria varrer todas as PONs (R1) — o caminho previsto é o AMS"
        }
        "get_onu_auth_mode" => {
            "em A o modo de autenticação é da PON (AUTHTYPE em RTRV-PON), não da ONT"
        }
        "test_connectivity" => "sem comando medido no NE 7360",
        _ => return None,
    })
}

/// Erro de transporte em texto de tela: em A, a recusa leva o motivo junto.
fn falha(e: TransportError) -> String {
    let motivo = match &e {
        TransportError::NaoSuportado { modulo, operacao } if modulo == Module::A.tag() => {
            motivo_nao_suportado(operacao)
        }
        _ => None,
    };
    match motivo {
        Some(m) => format!("{e}: {m}"),
        None => e.to_string(),
    }
}

// ---------- conversões ----------

fn onu_dto(o: &gpon_transport::Onu) -> OnuDto {
    OnuDto {
        id: o.id.as_str().to_string(),
        olt: o.olt.as_str().to_string(),
        rack: o.pon.rack,
        subrack: o.pon.subrack,
        slot: o.pon.slot,
        porta: o.pon.porta,
        sn: o.sn.clone(),
        mac: o.mac.clone(),
        nome: o.nome.clone(),
        descricao: o.descricao.clone(),
        estado: o.estado.as_str().to_string(),
        modelo_hw: o.modelo_hw.clone(),
        modelo_sw: o.modelo_sw.clone(),
        vendor: o.vendor.clone(),
        distancia_m: o.distancia_m,
        ultima_queda: o.ultima_queda.clone(),
        ultimo_up: o.ultimo_up.clone(),
        motivo_queda: o.motivo_queda.clone(),
        ficha: FichaDto::default(),
        aviso_ficha: None,
    }
}

fn onus_de(
    ne: &Ne,
    olt: &str,
    pon: Option<(u8, u8, u8, u8)>,
    filtro: Option<String>,
    limit: usize,
    ordem: OrdemOnu,
) -> Result<PaginaOnusDto, String> {
    let t = ne.transporte()?;
    let cmd = CanonicalCmd::ListOnus {
        olt: OltId::novo(olt),
        pon: pon.map(|(r, sr, s, p)| PonRef::new(r, sr, s, p)),
        filtro,
        segmento: SegmentoOnu::Todas,
        page: Page { offset: 0, limit },
        ordenar_por: ordem,
    };
    match bloquear(t.exec(cmd)).map_err(falha)? {
        CanonicalResult::Onus { itens, total } => {
            let sem_hora = itens.iter().filter(|o| o.ultima_queda.is_none()).count();
            Ok(PaginaOnusDto {
                total,
                itens: itens.iter().map(onu_dto).collect(),
                aviso: (sem_hora > 0 && !itens.is_empty()).then(|| {
                    format!("{sem_hora} ONU(s) sem hora de queda informada pelo NE")
                }),
                modulo: ne.modulo(),
            })
        }
        outro => Err(format!("list_onus devolveu {}", outro.tipo())),
    }
}

// ---------- lógica (pura em relação ao Tauri — é o que os testes exercitam) ----------

pub fn fontes_de(app: &Aplicacao) -> Vec<FonteDto> {
    app.nes().iter().map(|ne| fonte_dto(ne)).collect()
}

pub fn olts_de(app: &Aplicacao, fonte: &str) -> Result<Vec<OltDto>, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    // `list_olts` não pagina no contrato: devolve as OLTs da fonte (§1.3).
    match bloquear(t.exec(CanonicalCmd::ListOlts { source: SourceId::novo(fonte) }))
        .map_err(falha)?
    {
        CanonicalResult::Olts(itens) => Ok(itens
            .iter()
            .map(|o| OltDto {
                id: o.id.as_str().to_string(),
                modelo: o.modelo.clone(),
                vendor: o.vendor.clone(),
                ip: o.ip.clone(),
                sw_version: o.sw_version.clone(),
                slots: o.slots,
                uptime_dias: (o.uptime_s > 0).then(|| o.uptime_s / 86_400),
                temperatura_c: o.temperatura_c,
            })
            .collect()),
        outro => Err(format!("list_olts devolveu {}", outro.tipo())),
    }
}

pub fn pons_de(app: &Aplicacao, fonte: &str, olt: &str) -> Result<Vec<PonDto>, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    match bloquear(t.exec(CanonicalCmd::ListPonPorts { olt: OltId::novo(olt) }))
        .map_err(falha)?
    {
        CanonicalResult::PonPorts(itens) => Ok(itens
            .iter()
            .map(|p| PonDto {
                olt: p.olt.as_str().to_string(),
                rack: p.pon.rack,
                subrack: p.pon.subrack,
                slot: p.pon.slot,
                porta: p.pon.porta,
                rotulo: p.pon.to_string(),
                tecnologia: p.tecnologia.as_str().to_string(),
                admin_up: p.admin_up,
                split_ratio: p.split_ratio,
                onus: p.onus,
            })
            .collect()),
        outro => Err(format!("list_pon_ports devolveu {}", outro.tipo())),
    }
}

/// `get_olt_info` — o detalhe que a lista não traz: serial, uptime cru e temperatura.
///
/// A contagem de PONs vem de `list_pon_ports` (operação canônica própria). Não inventamos campo
/// novo aqui para não criar um segundo caminho para o mesmo dado (§1.3: um caminho por operação).
#[derive(Serialize, Debug, Clone)]
pub struct OltDetalheDto {
    pub id: String,
    pub fonte: String,
    pub modelo: String,
    pub vendor: String,
    /// Serial do equipamento — o campo que a lista de OLTs não devolve.
    pub serial: String,
    pub ip: String,
    pub sw_version: String,
    pub slots: u16,
    /// `None` = o NE não informou uptime (não é zero!).
    pub uptime_dias: Option<u64>,
    pub uptime_horas: Option<u64>,
    /// `None` = o NE não informou temperatura (não é zero!).
    pub temperatura_c: Option<i16>,
    /// `None` = a contagem de PONs não pôde ser lida agora (a tela diz isso, não mostra "0").
    pub pons: Option<usize>,
}

pub fn detalhe_olt_de(app: &Aplicacao, fonte: &str, olt: &str) -> Result<OltDetalheDto, String> {
    let ne = app.ne(fonte)?;
    // Pedir detalhe de uma OLT que esta fonte não serve é erro de digitação, não "dado vazio":
    // falhar alto aqui evita a tela mostrar uma OLT em branco como se o NE não soubesse responder.
    if !ne.olt_ids.iter().any(|o| o.as_str() == olt) {
        return Err(format!("a fonte {fonte} não serve a OLT {olt}"));
    }
    let t = ne.transporte()?;

    let detalhe = match bloquear(t.exec(CanonicalCmd::GetOltInfo { olt: OltId::novo(olt) }))
        .map_err(falha)?
    {
        CanonicalResult::Olt(o) => OltDetalheDto {
            id: o.id.as_str().to_string(),
            fonte: o.fonte.as_str().to_string(),
            modelo: o.modelo.clone(),
            vendor: o.vendor.clone(),
            serial: o.serial.clone(),
            ip: o.ip.clone(),
            sw_version: o.sw_version.clone(),
            slots: o.slots,
            uptime_dias: (o.uptime_s > 0).then(|| o.uptime_s / 86_400),
            uptime_horas: (o.uptime_s > 0).then(|| o.uptime_s / 3_600),
            temperatura_c: o.temperatura_c,
            pons: None,
        },
        outro => return Err(format!("get_olt_info devolveu {}", outro.tipo())),
    };

    let pons = match bloquear(t.exec(CanonicalCmd::ListPonPorts { olt: OltId::novo(olt) })) {
        Ok(CanonicalResult::PonPorts(itens)) => Some(itens.len()),
        _ => None,
    };

    Ok(OltDetalheDto { pons, ..detalhe })
}

/// `get_onu` — uma ONU pelo id, sem depender da página que a tela tinha em mãos.
///
/// Existe porque a tabela de quedas mostra SN/ALIAS de ONUs que podem estar fora da página
/// carregada: buscar por id é o caminho canônico (§1.3), não um truque de UI.
pub fn onu_de(app: &Aplicacao, fonte: &str, onu: &str) -> Result<OnuDto, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    match bloquear(t.exec(CanonicalCmd::GetOnu { onu: OnuId::novo(onu) })).map_err(falha)? {
        CanonicalResult::Onu(o) => {
            let mut dto = onu_dto(&o);
            // `down-reason` e ficha do mesmo AID. Melhor esforço: a falha não derruba o detalhe.
            let cmd = CanonicalCmd::GetOnuOperationalData { onu: o.id.clone() };
            match bloquear(t.exec(cmd)) {
                Ok(CanonicalResult::Operational(d)) => {
                    dto.motivo_queda = dto.motivo_queda.or(d.down_reason);
                    for (campo, da_ficha) in [
                        (&mut dto.vendor, &d.ficha.vendor_id),
                        (&mut dto.modelo_hw, &d.ficha.equip_id),
                        (&mut dto.modelo_sw, &d.ficha.sw_ver_act),
                    ] {
                        if campo.is_empty() {
                            campo.clone_from(da_ficha.as_ref().unwrap_or(&String::new()));
                        }
                    }
                    dto.ficha = d.ficha.into();
                    dto.aviso_ficha = d.aviso_ficha;
                }
                Ok(outro) => dto.aviso_ficha = Some(format!("dados operacionais: veio {}", outro.tipo())),
                Err(e) => dto.aviso_ficha = Some(falha(e)),
            }
            Ok(dto)
        }
        outro => Err(format!("get_onu devolveu {}", outro.tipo())),
    }
}

pub fn onus_da_pon(
    app: &Aplicacao,
    fonte: &str,
    olt: &str,
    pon: Option<(u8, u8, u8, u8)>,
    filtro: Option<String>,
    ordem: OrdemOnu,
) -> Result<PaginaOnusDto, String> {
    let ne = app.ne(fonte)?;
    onus_de(&ne, olt, pon, filtro, 4096, ordem)
}

pub fn busca_de(
    app: &Aplicacao,
    fonte: &str,
    criterio: &str,
    valor: &str,
) -> Result<BuscaDto, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    // "não achei" e "não existe nesta fase" são coisas diferentes para o operador.
    buscar_no_ne(&ne, t, criterio, valor).map_err(falha)
}

/// `find_onu_by_sn` em **todas** as fontes, uma de cada vez e na ordem do cadastro, parando na
/// primeira que devolver a ONU. O operador não precisa saber em qual OLT o cliente está.
///
/// Regra de produto: **dado de laboratório não compete com OLT real** na busca do operador.
/// Havendo ao menos uma fonte ao vivo cadastrada (mesmo sem sessão), só as ao vivo entram — a
/// fixture não responde no lugar da OLT nem engorda a contagem de "OLTs consultadas". Sem nenhuma
/// ao vivo (demo/lab), entram todas.
///
/// R1: cada fonte gasta só o que [`busca_de`] já gasta, e fonte sem sessão **não** abre login —
/// nem a reconexão automática: a lista é lida com [`Aplicacao::nes`], que não toca na rede.
pub fn busca_em_todas_de(
    app: &Aplicacao,
    criterio: &str,
    valor: &str,
) -> Result<BuscaTodasDto, String> {
    let so_ao_vivo = app.nes().iter().any(|ne| ne.ao_vivo);
    busca_nas_fontes(app, criterio, valor, so_ao_vivo)
}

/// [usca_em_todas_de] com a escolha de quem entra feita por quem chama: a barra do topo tira os
/// laboratórios também quando há só o servidor AMS cadastrado.
pub(crate) fn busca_nas_fontes(
    app: &Aplicacao,
    criterio: &str,
    valor: &str,
    so_ao_vivo: bool,
) -> Result<BuscaTodasDto, String> {
    if criterio != "sn" {
        return Err(format!(
            "a busca em todas as OLTs é só por SN; para buscar por {criterio}, escolha a OLT na árvore"
        ));
    }
    if valor.trim().is_empty() {
        return Err("informe o SN".into());
    }

    let mut r = BuscaTodasDto {
        criterio: criterio.into(),
        valor: valor.into(),
        itens: Vec::new(),
        aviso: None,
        modulo: Module::A.tag().to_string(),
        achada_em: None,
        consultadas: Vec::new(),
        nao_consultadas: Vec::new(),
    };
    let mut alvos = app.nes();
    if so_ao_vivo {
        alvos.retain(|ne| ne.ao_vivo);
    }
    for ne in alvos {
        let fonte = FonteBuscaDto {
            id: ne.fonte.as_str().to_string(),
            rotulo: ne.rotulo.clone(),
            host: ne.host.clone(),
        };
        let Some(t) = ne.transporte.as_deref() else {
            let motivo = ne.motivo_sem_sessao.as_deref().unwrap_or("sessão não aberta");
            r.nao_consultadas
                .push(NaoConsultadaDto { fonte, motivo: format!("sem sessão: {motivo}") });
            continue;
        };
        match buscar_no_ne(&ne, t, criterio, valor) {
            Ok(achado) => {
                r.consultadas.push(fonte.clone());
                r.achada_em = Some(fonte);
                r.itens = achado.itens;
                r.aviso = achado.aviso;
                r.modulo = achado.modulo;
                return Ok(r);
            }
            Err(TransportError::NaoEncontrado { .. }) => r.consultadas.push(fonte),
            Err(e) => r.nao_consultadas.push(NaoConsultadaDto { fonte, motivo: falha(e) }),
        }
    }

    let rotulos: Vec<&str> = r.consultadas.iter().map(|f| f.rotulo.as_str()).collect();
    r.aviso = Some(match rotulos.len() {
        0 => "nenhuma OLT pôde ser consultada: não dá para dizer se o SN existe".to_string(),
        1 => format!("SN não encontrado na única OLT consultada ({})", rotulos[0]),
        n => format!("SN não encontrado nas {n} OLTs consultadas ({})", rotulos.join(", ")),
    });
    Ok(r)
}

/// A busca numa fonte já com sessão — o mesmo caminho para uma OLT e para todas.
fn buscar_no_ne(
    ne: &Ne,
    t: &dyn Transport,
    criterio: &str,
    valor: &str,
) -> Result<BuscaDto, TransportError> {
    let crit = match criterio {
        "alias" => CriterioBusca::Alias,
        "vlan" => CriterioBusca::Vlan,
        _ => CriterioBusca::Sn,
    };
    let cmd = CanonicalCmd::BuscarOnu {
        source: ne.fonte.clone(),
        criterio: crit,
        valor: valor.to_string(),
    };

    match bloquear(t.exec(cmd))? {
        CanonicalResult::Onu(o) => Ok(BuscaDto {
            criterio: criterio.into(),
            valor: valor.into(),
            itens: vec![onu_dto(&o)],
            aviso: None,
            modulo: ne.modulo(),
        }),
        CanonicalResult::OnuParcial { onu, aviso } => Ok(BuscaDto {
            criterio: criterio.into(),
            valor: valor.into(),
            itens: vec![onu_dto(&onu)],
            aviso: Some(aviso),
            modulo: ne.modulo(),
        }),
        CanonicalResult::Onus { itens, .. } => Ok(BuscaDto {
            criterio: criterio.into(),
            valor: valor.into(),
            aviso: Some(format!(
                "ALIAS não é único: {} ONUs atendem a este texto",
                itens.len()
            )),
            itens: itens.iter().map(onu_dto).collect(),
            modulo: ne.modulo(),
        }),
        outro => Err(TransportError::RespostaInvalida {
            esperado: "ONU na busca",
            recebido: outro.tipo().to_string(),
        }),
    }
}

/// O caso de uso âncora (§7.4): ONUs da PON agrupadas por janela de queda.
///
/// **Só para fonte de fixture/mock.** Com NE ao vivo a operação é recusada: o NE não informa
/// hora de queda (medido 23/12/2026) e a análise saiu da v1 operacional.
pub fn massiva_de(
    app: &Aplicacao,
    fonte: &str,
    olt: &str,
    rack: u8,
    subrack: u8,
    slot: u8,
    porta: u8,
    janela_min: Option<i64>,
) -> Result<MassivaDto, String> {
    let ne = app.ne(fonte)?;
    if ao_vivo(&ne) {
        return Err(
            "análise de massiva por hora de queda não é suportada no NE ao vivo (v1 é leitura;\
             o NE não informa hora de queda)"
                .to_string(),
        );
    }
    let t = ne.transporte()?;
    let janela = janela_min.unwrap_or(JANELA_PADRAO_MIN).clamp(1, 240);
    let cmd = CanonicalCmd::ListOnus {
        olt: OltId::novo(olt),
        pon: Some(PonRef::new(rack, subrack, slot, porta)),
        filtro: None,
        segmento: SegmentoOnu::Todas,
        page: Page { offset: 0, limit: 4096 },
        ordenar_por: OrdemOnu::UltimaQueda,
    };
    // As ONUs vêm do transporte (estado real inclusive); nada é reconstruído à mão.
    let onus = match bloquear(t.exec(cmd)).map_err(falha)? {
        CanonicalResult::Onus { itens, .. } => itens,
        outro => return Err(format!("list_onus devolveu {}", outro.tipo())),
    };

    let clusters = agrupar_massiva(&onus, janela);
    let com_hora: usize = clusters.iter().map(|c| c.quedas.len()).sum();

    Ok(MassivaDto {
        janela_min: janela,
        com_hora,
        sem_hora: onus.len().saturating_sub(com_hora),
        maior_cluster: clusters.iter().map(|c| c.quedas.len()).max().unwrap_or(0),
        clusters: clusters
            .iter()
            .map(|c| ClusterDto {
                inicio: c.quedas.last().map(|q| q.quando_texto.clone()).unwrap_or_default(),
                fim: c.quedas.first().map(|q| q.quando_texto.clone()).unwrap_or_default(),
                tamanho: c.quedas.len(),
                duracao_min: c.duracao_s() / 60,
                quedas: c
                    .quedas
                    .iter()
                    .map(|q| QuedaDto {
                        id: q.id.clone(),
                        sn: q.sn.clone(),
                        nome: q.nome.clone(),
                        quando: q.quando_texto.clone(),
                        ultimo_up: q.ultimo_up.clone(),
                        motivo: q.motivo.clone(),
                    })
                    .collect(),
            })
            .collect(),
        modulo: ne.modulo(),
    })
}

#[derive(Serialize)]
pub struct AlarmeDto {
    pub id: String,
    pub severidade: String,
    pub ne: String,
    pub objeto: String,
    pub tipo: String,
    pub primeira: String,
    pub ultima: String,
    pub ack: bool,
}

pub fn alarmes_de(
    app: &Aplicacao,
    fonte: &str,
    filtro: Option<String>,
) -> Result<Vec<AlarmeDto>, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    let cmd = CanonicalCmd::ListAlarms { source: SourceId::novo(fonte), filtro };
    match bloquear(t.exec(cmd)).map_err(falha)? {
        CanonicalResult::Alarms(itens) => Ok(itens
            .iter()
            .map(|a| AlarmeDto {
                id: a.id.clone(),
                severidade: a.severidade.as_str().to_string(),
                ne: a.ne.as_str().to_string(),
                objeto: a.objeto.clone(),
                tipo: a.tipo.clone(),
                primeira: a.primeira.clone(),
                ultima: a.ultima.clone(),
                ack: a.ack,
            })
            .collect()),
        outro => Err(format!("list_alarms devolveu {}", outro.tipo())),
    }
}

// ---------- leituras complementares da Fase 1 (SPEC §7.1) ----------

/// `test_connectivity` — resposta de conectividade da fonte.
///
/// SPEC §3.3 (P3): em **A** o rótulo canônico é "conexão com o servidor AMS", e o alcance até o
/// NE (`alcancou_ne`) é o **segundo passo opcional**, previsto para a Fase 2. Enquanto esse passo
/// não existir, a tela não afirma que a OLT responde — e este DTO traz `ressalva` para dizer isso.
#[derive(Serialize)]
pub struct ConectividadeDto {
    pub fonte: String,
    pub modulo: String,
    pub alcancou_servidor: bool,
    /// `None` = o segundo passo (AMS → NE) não existe nesta fase (não é "não alcançou").
    pub alcancou_ne: Option<bool>,
    pub latencia_ms: Option<u64>,
    pub mensagem: String,
    /// Texto fixo da ressalva P3 (§3.3) — a UI mostra junto do resultado.
    pub ressalva: String,
}

pub fn conectividade_de(app: &Aplicacao, fonte: &str) -> Result<ConectividadeDto, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    match bloquear(t.exec(CanonicalCmd::TestConnectivity { source: SourceId::novo(fonte) }))
        .map_err(falha)?
    {
        CanonicalResult::Connectivity(r) => Ok(ConectividadeDto {
            fonte: fonte.to_string(),
            modulo: ne.modulo(),
            alcancou_servidor: r.alcancou_servidor,
            alcancou_ne: r.alcancou_ne,
            latencia_ms: r.latencia_ms,
            mensagem: r.mensagem,
            // P3 é uma ressalva de A (o servidor é o AMS); os outros módulos não têm AMS no meio.
            ressalva: if ne.modulo() == Module::A.tag() {
                "mede a conexão com o servidor AMS; o alcance até a OLT (AMS → NE) é o segundo passo da Fase 2"
            } else {
                "mede a conexão com o servidor de gerência desta fonte; não comprova que a OLT responde em rede"
            }
            .to_string(),
        }),
        outro => Err(format!("test_connectivity devolveu {}", outro.tipo())),
    }
}

/// `list_profiles` — perfis do NE, por tipo (`bandwidth`, `line`, …).
#[derive(Serialize, Debug)]
pub struct PerfilDto {
    pub nome: String,
    pub tipo: String,
    /// Campo livre do contrato (`Profile.versao`): no adaptador A carrega a taxa do perfil.
    pub detalhe: String,
}

pub fn perfis_de(app: &Aplicacao, fonte: &str, kind: &str) -> Result<Vec<PerfilDto>, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    let kind = ProfileKind::TODOS
        .into_iter()
        .find(|k| k.as_str() == kind)
        .ok_or_else(|| format!("tipo de perfil desconhecido: {kind}"))?;
    match bloquear(t.exec(CanonicalCmd::ListProfiles { source: SourceId::novo(fonte), kind }))
        .map_err(falha)?
    {
        CanonicalResult::Profiles(itens) => Ok(itens.iter().map(perfil_dto).collect()),
        outro => Err(format!("list_profiles devolveu {}", outro.tipo())),
    }
}

fn perfil_dto(p: &gpon_transport::Profile) -> PerfilDto {
    PerfilDto {
        nome: p.nome.clone(),
        tipo: p.kind.as_str().to_string(),
        detalhe: p.versao.clone(),
    }
}

/// `get_profile` — um perfil pelo tipo e nome exato.
pub fn perfil_de(
    app: &Aplicacao,
    fonte: &str,
    kind: &str,
    nome: &str,
) -> Result<PerfilDto, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    let kind = ProfileKind::TODOS
        .into_iter()
        .find(|k| k.as_str() == kind)
        .ok_or_else(|| format!("tipo de perfil desconhecido: {kind}"))?;
    let cmd = CanonicalCmd::GetProfile {
        source: SourceId::novo(fonte),
        kind,
        nome: nome.to_string(),
    };
    match bloquear(t.exec(cmd)).map_err(falha)? {
        CanonicalResult::Profile(p) => Ok(perfil_dto(&p)),
        outro => Err(format!("get_profile devolveu {}", outro.tipo())),
    }
}

/// `get_onu_optical` — óptica de uma ONU. `None` em um campo = a tela escreve "não informado".
#[derive(Serialize, Debug, Clone)]
pub struct OpticaDto {
    /// Id pedido (o que a tela tem em mãos).
    pub onu: String,
    /// Índice que o NE devolveu.
    pub ont_idx: String,
    pub rx_dbm: Option<f32>,
    pub tx_dbm: Option<f32>,
    pub temperatura_c: Option<f32>,
    pub tensao_v: Option<f32>,
    pub laser_bias: Option<f32>,
    pub olt_rx_dbm: Option<f32>,
    pub modulo: String,
}

pub fn optica_de(app: &Aplicacao, fonte: &str, onu: &str) -> Result<OpticaDto, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    match bloquear(t.exec(CanonicalCmd::GetOnuOptical { onu: OnuId::novo(onu) })).map_err(falha)? {
        CanonicalResult::Optical(o) => Ok(OpticaDto {
            onu: onu.to_string(),
            ont_idx: o.ont_idx,
            rx_dbm: o.rx_dbm,
            tx_dbm: o.tx_dbm,
            temperatura_c: o.temperatura_c,
            tensao_v: o.tensao_v,
            laser_bias: o.laser_bias,
            olt_rx_dbm: o.olt_rx_dbm,
            modulo: ne.modulo(),
        }),
        outro => Err(format!("get_onu_optical devolveu {}", outro.tipo())),
    }
}

/// Dados operacionais de uma ONU. `None` = o NE não informou. Não há data de queda.
#[derive(Serialize, Debug, Clone)]
pub struct OperacionalDto {
    pub onu: String,
    pub loss_of_signal: Option<bool>,
    pub loss_of_ack: Option<bool>,
    pub loss_of_gem: Option<bool>,
    pub ont_disabled: Option<bool>,
    pub ont_inactive: Option<bool>,
    pub dying_gasp: Option<bool>,
    /// Texto cru do NE (`ont-olt distance`); unidade não provada.
    pub distance: Option<String>,
    pub tod_sync: Option<bool>,
    pub last_restart_reason: Option<String>,
    pub down_reason: Option<String>,
    #[serde(flatten)]
    pub ficha: FichaDto,
    pub aviso_ficha: Option<String>,
    pub modulo: String,
}

pub fn operacional_de(app: &Aplicacao, fonte: &str, onu: &str) -> Result<OperacionalDto, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    let cmd = CanonicalCmd::GetOnuOperationalData { onu: OnuId::novo(onu) };
    match bloquear(t.exec(cmd)).map_err(falha)? {
        CanonicalResult::Operational(d) => Ok(OperacionalDto {
            onu: onu.to_string(),
            loss_of_signal: Some(d.loss_of_signal),
            loss_of_ack: Some(d.loss_of_ack),
            loss_of_gem: Some(d.loss_of_gem),
            ont_disabled: Some(d.ont_disabled),
            ont_inactive: Some(d.ont_inactive),
            dying_gasp: Some(d.dying_gasp),
            distance: d.distance,
            tod_sync: Some(d.tod_sync),
            last_restart_reason: d.last_restart_reason,
            down_reason: d.down_reason,
            ficha: d.ficha.into(),
            aviso_ficha: d.aviso_ficha,
            modulo: ne.modulo(),
        }),
        outro => Err(format!("dados operacionais: veio {}", outro.tipo())),
    }
}

/// Contadores TC de uma ONU no intervalo corrente, como o NE imprime. O NE não informa duração
/// nem hora do intervalo. `None` = o NE não informou.
#[derive(Serialize, Debug, Clone)]
pub struct DesempenhoDto {
    /// Id pedido (o que a tela tem em mãos).
    pub onu: String,
    /// Índice que o NE devolveu.
    pub ont_idx: String,
    pub intervalo: String,
    pub lost_frags_down: Option<u64>,
    pub lost_frags_up: Option<u64>,
    pub receive_frags: Option<u64>,
    pub transmit_frags: Option<u64>,
    pub receive_blocks: Option<u64>,
    pub transmit_blocks: Option<u64>,
    pub bad_headers: Option<u64>,
    pub modulo: String,
}

pub fn desempenho_de(app: &Aplicacao, fonte: &str, onu: &str) -> Result<DesempenhoDto, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    let cmd = CanonicalCmd::GetPerformance { onu: OnuId::novo(onu) };
    match bloquear(t.exec(cmd)).map_err(falha)? {
        CanonicalResult::Performance(p) => Ok(DesempenhoDto {
            onu: onu.to_string(),
            ont_idx: p.ont_idx,
            intervalo: p.intervalo.to_string(),
            lost_frags_down: p.lost_frags_down,
            lost_frags_up: p.lost_frags_up,
            receive_frags: p.receive_frags,
            transmit_frags: p.transmit_frags,
            receive_blocks: p.receive_blocks,
            transmit_blocks: p.transmit_blocks,
            bad_headers: p.bad_headers,
            modulo: ne.modulo(),
        }),
        outro => Err(format!("get_performance devolveu {}", outro.tipo())),
    }
}

/// `get_onu_auth_mode` — como a ONU se autentica (`sn` | `loid` | `password` | `none`).
///
/// Em A o modo é atributo **da PON** (`AUTHTYPE` em `RTRV-PON`), não da ONT: no NE ao vivo a
/// operação devolve `NaoSuportado` e a tela diz o motivo em vez de inventar modo.
#[derive(Serialize)]
pub struct ModoAuthDto {
    pub onu: String,
    pub modo: String,
    pub modulo: String,
}

pub fn modo_auth_de(app: &Aplicacao, fonte: &str, onu: &str) -> Result<ModoAuthDto, String> {
    let ne = app.ne(fonte)?;
    let t = ne.transporte()?;
    match bloquear(t.exec(CanonicalCmd::GetOnuAuthMode { onu: OnuId::novo(onu) }))
        .map_err(falha)?
    {
        CanonicalResult::AuthMode(m) => Ok(ModoAuthDto {
            onu: onu.to_string(),
            modo: m.as_str().to_string(),
            modulo: ne.modulo(),
        }),
        outro => Err(format!("get_onu_auth_mode devolveu {}", outro.tipo())),
    }
}

/// `export_inventory` — inventário da fonte em CSV.
///
/// No **NE ao vivo** a operação é recusada: exportar exigiria varrer as PONs (R1) e o NE não tem
/// comando único de export (medido 23/12/2026). A recusa é do núcleo, não da tela.
#[derive(Serialize, Debug)]
pub struct InventarioDto {
    pub fonte: String,
    pub modulo: String,
    pub caminho: String,
    pub linhas: usize,
    pub sha256: String,
    /// `Some(..)` = o resultado veio do mock em memória, não de um arquivo real.
    pub aviso: Option<String>,
}

pub fn exportar_inventario_de(app: &Aplicacao, fonte: &str) -> Result<InventarioDto, String> {
    let ne = app.ne(fonte)?;
    if ao_vivo(&ne) {
        return Err(
            "export de inventário não é suportado no NE ao vivo (exigiria varrer as PONs — R1)".to_string(),
        );
    }
    let t = ne.transporte()?;
    match bloquear(t.exec(CanonicalCmd::ExportInventory { filtro: None }))
        .map_err(falha)?
    {
        CanonicalResult::Export(e) => Ok(InventarioDto {
            fonte: fonte.to_string(),
            modulo: ne.modulo(),
            aviso: e.sha256.starts_with("(mock)").then(|| {
                "resultado do mock em memória: não é arquivo em disco".to_string()
            }),
            caminho: e.caminho,
            linhas: e.linhas,
            sha256: e.sha256,
        }),
        outro => Err(format!("export_inventory devolveu {}", outro.tipo())),
    }
}

// ---------- escrita: prévia → confirmação → auditoria (SPEC §9) ----------

#[derive(serde::Deserialize)]
pub struct PedidoEntrada {
    pub tipo: String,
    pub olt: String,
    #[serde(default)]
    pub rack: u8,
    #[serde(default)]
    pub subrack: u8,
    pub slot: u8,
    pub porta: u8,
    #[serde(default)]
    pub onu: String,
    #[serde(default)]
    pub sn: String,
    #[serde(default)]
    pub nome: String,
    #[serde(default)]
    pub atual: String,
    #[serde(default)]
    pub novo: String,
    #[serde(default)]
    pub modo: Option<String>,
    #[serde(default)]
    pub perfil: Option<String>,
}

#[derive(Serialize, Debug, Clone)]
pub struct PreviaDto {
    pub token: String,
    pub token_curto: String,
    pub validade_s: u64,
    pub operacao: String,
    pub alvo: String,
    /// Texto que o humano lê: "reiniciar a ONU X — cliente Y (onu-1) na PON 0/1".
    pub resumo: String,
}

#[derive(Serialize, Debug, Clone)]
pub struct ConfirmacaoDto {
    pub ok: bool,
    pub mensagem: String,
    pub id_operacao: Option<String>,
    pub operacao: String,
    /// Aviso quando a auditoria não pôde ser gravada em arquivo (a operação NÃO é desfeita).
    pub aviso_auditoria: Option<String>,
}

#[derive(Serialize)]
pub struct AuditoriaDto {
    pub quando: String,
    pub operacao: String,
    pub alvo: String,
    pub resumo: String,
    pub resultado: String,
    pub mensagem: String,
}

#[derive(Serialize)]
pub struct CofreDto {
    pub referencia: String,
    pub existe: bool,
    pub aviso: Option<String>,
}

fn pedido_de(e: PedidoEntrada) -> Result<Pedido, String> {
    match TipoEscrita::de_str(&e.tipo).ok_or_else(|| format!("tipo de escrita desconhecido: {}", e.tipo))? {
        TipoEscrita::Reset => Ok(Pedido::reset(&e.olt, e.rack, e.subrack, e.slot, e.porta, &e.onu, &e.sn, &e.nome)),
        TipoEscrita::Descricao => Ok(Pedido::descricao(
            &e.olt, e.rack, e.subrack, e.slot, e.porta, &e.onu, &e.sn, &e.nome, &e.atual, &e.novo,
        )),
        TipoEscrita::Autorizar => Ok(Pedido::autorizar(
            &e.olt,
            e.rack,
            e.subrack,
            e.slot,
            e.porta,
            &e.sn,
            e.modo.as_deref().unwrap_or("sn"),
            e.perfil.as_deref(),
        )),
        TipoEscrita::Desautorizar => {
            Ok(Pedido::desautorizar(&e.olt, e.rack, e.subrack, e.slot, e.porta, &e.onu, &e.sn, &e.nome))
        }
    }
}

/// Passo 1: mostra o que vai acontecer e emite o token. **Nada é executado.**
pub fn previa_escrita_de(app: &Aplicacao, entrada: PedidoEntrada) -> Result<PreviaDto, String> {
    let pedido = pedido_de(entrada)?;
    // Recusar aqui (ONU inexistente) evita emissão de token para alvo fantasma.
    let ne = app.ne_por_olt(&pedido.olt)?;
    if ao_vivo(&ne) {
        return Err(
            "escrita está desligada nesta versão para NE ao vivo — a v1 operacional é leitura"
                .to_string(),
        );
    }
    if !pedido.onu.is_empty() {
        // A existência da ONU é conferida pelo caminho canônico (`get_onu`), não pelo mock.
        let t = ne.transporte()?;
        match bloquear(t.exec(CanonicalCmd::GetOnu { onu: OnuId::novo(pedido.onu.clone()) })) {
            Ok(CanonicalResult::Onu(_)) => {}
            Ok(outro) => return Err(format!("get_onu devolveu {}", outro.tipo())),
            Err(e) => return Err(format!("ONU inexistente nesta fonte: {} ({e})", pedido.onu)),
        }
    }
    let token = app.guarda.previa(pedido.clone()).map_err(|e| e.to_string())?;
    Ok(PreviaDto {
        token: token.chave.clone(),
        token_curto: token.curto(),
        validade_s: token.validade_s,
        operacao: pedido.tipo.operacao().to_string(),
        alvo: pedido.onu.clone(),
        resumo: pedido.resumo(),
    })
}

/// Passo 2: executa **exatamente o que foi mostrado** e audita (sucesso e falha).
pub fn confirmar_escrita_de(app: &Aplicacao, token: &str) -> Result<ConfirmacaoDto, String> {
    let pedido = app.guarda.confirmar(token).map_err(|e| {
        app.auditoria.registrar(RegistroAuditoria {
            quando: agora_utc(),
            operacao: "confirmacao_recusada".into(),
            alvo: token.chars().take(8).collect(),
            resumo: "token inválido, expirado ou já usado".into(),
            resultado: "falha".into(),
            mensagem: e.to_string(),
        });
        e.to_string()
    })?;

    let ne = match app.ne_por_olt(&pedido.olt) {
        Ok(ne) => ne,
        Err(e) => {
            app.auditoria.registrar(RegistroAuditoria {
                quando: agora_utc(),
                operacao: pedido.tipo.operacao().into(),
                alvo: pedido.onu.clone(),
                resumo: pedido.resumo(),
                resultado: "falha".into(),
                mensagem: e.clone(),
            });
            return Err(e);
        }
    };
    if ao_vivo(&ne) {
        return Err("escrita está desligada nesta versão para NE ao vivo".to_string());
    }

    let resultado = match ne.transporte() {
        Ok(t) => bloquear(t.exec(pedido.comando())),
        Err(e) => Err(gpon_transport::TransportError::Rede { mensagem: e }),
    };

    match resultado {
        Ok(CanonicalResult::Ack(ack)) => {
            let aviso = app.auditoria.registrar(RegistroAuditoria {
                quando: agora_utc(),
                operacao: pedido.tipo.operacao().into(),
                alvo: if pedido.onu.is_empty() { pedido.sn.clone() } else { pedido.onu.clone() },
                resumo: pedido.resumo(),
                resultado: "ok".into(),
                mensagem: ack.mensagem.clone(),
            });
            Ok(ConfirmacaoDto {
                ok: ack.ok,
                mensagem: ack.mensagem,
                id_operacao: ack.id_operacao,
                operacao: pedido.tipo.operacao().to_string(),
                aviso_auditoria: aviso,
            })
        }
        Ok(outro) => {
            let msg = format!("resposta inesperada do NE: {}", outro.tipo());
            app.auditoria.registrar(RegistroAuditoria {
                quando: agora_utc(),
                operacao: pedido.tipo.operacao().into(),
                alvo: pedido.onu.clone(),
                resumo: pedido.resumo(),
                resultado: "falha".into(),
                mensagem: msg.clone(),
            });
            Err(msg)
        }
        Err(e) => {
            app.auditoria.registrar(RegistroAuditoria {
                quando: agora_utc(),
                operacao: pedido.tipo.operacao().into(),
                alvo: pedido.onu.clone(),
                resumo: pedido.resumo(),
                resultado: "falha".into(),
                mensagem: e.to_string(),
            });
            Err(e.to_string())
        }
    }
}

pub fn auditoria_recente_de(app: &Aplicacao, n: usize) -> Vec<AuditoriaDto> {
    app.auditoria
        .ultimos(n.clamp(1, 200))
        .into_iter()
        .map(|r| AuditoriaDto {
            quando: r.quando,
            operacao: r.operacao,
            alvo: r.alvo,
            resumo: r.resumo,
            resultado: r.resultado,
            mensagem: r.mensagem,
        })
        .collect()
}

/// Estado do cofre por fonte: existe credencial? **Não** cria nada ao abrir o app.
pub fn cofre_estado_de(app: &Aplicacao) -> Vec<CofreDto> {
    app.nes()
        .iter()
        .map(|ne| {
            let referencia = ne.credencial_ref.clone();
            let existe = app.cofre.existe(&referencia);
            let aviso = match app.cofre.ler(&referencia) {
                Err(gpon_cofre::ErroCofre::FalhaDoSistema { motivo, .. }) => Some(motivo),
                _ => None,
            };
            CofreDto { referencia, existe, aviso }
        })
        .collect()
}

/// Gravação explícita (a UI chama só por ação do operador). Nunca em arquivo, nunca em log.
pub fn cofre_gravar_de(app: &Aplicacao, referencia: &str, segredo: &str) -> Result<(), String> {
    app.cofre
        .guardar(referencia, &gpon_cofre::Segredo::novo(segredo))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;
    use gpon_cofre::CofreEmMemoria;
    use gpon_domain::ops::Module;
    use gpon_tl1::ReplayTransport;

    const RTRV_ONT: &str = include_str!("../../tl1/tests/fixtures/rtrv_ont.txt");

    fn app() -> Aplicacao {
        Aplicacao::carregar(Box::new(CofreEmMemoria::novo()))
    }

    /// Fonte ao vivo de teste: transporte de replay (sem rede) marcada como real.
    fn ne_ao_vivo() -> Arc<Ne> {
        let transporte = ReplayTransport::novo(Module::A, RTRV_ONT);
        Arc::new(Ne {
            fonte: SourceId::novo("ne-teste"),
            rotulo: "NE teste".into(),
            perfil: "nokia-7360-cli".into(),
            modelo: "7360 ISAM FX-8".into(),
            host: "10.0.0.11".into(),
            protocolo: "telnet 23 + 1023".into(),
            credencial_ref: "cofre://nokia-cli/ne-teste/cli".into(),
            olt_ids: vec![OltId::novo("olt-7360-teste")],
            ao_vivo: true,
            config: None,
            transporte: Some(Box::new(transporte)),
            motivo_sem_sessao: None,
            queda: Arc::default(),
        })
    }

    /// O caso de uso âncora (§7.4) nas fixtures: as que vêm do NE com `queda=` agrupam; a do
    /// piloto A (`nokia-7360`, montada da coleta real de 23/12) **não** tem hora de queda — nela
    /// o esperado é `com_hora == 0` e nenhum cluster. Prometer massiva no NE real seria mentira.
    #[test]
    fn massiva_agrupa_onde_a_fixture_informa_hora_de_queda() {
        let app = app();
        let mut com_queda = 0;
        for f in fontes_de(&app) {
            let olt = olts_de(&app, &f.id).unwrap()[0].id.clone();
            let pon = pons_de(&app, &f.id, &olt).unwrap()[0].clone();
            let r = massiva_de(&app, &f.id, &olt, pon.rack, pon.subrack, pon.slot, pon.porta, Some(5)).unwrap();
            assert_eq!(r.janela_min, 5);
            assert_eq!(r.com_hora + r.sem_hora, pon.onus as usize, "toda ONU da PON entra na conta");
            if f.perfil == "nokia-7360" {
                assert_eq!(r.com_hora, 0, "coleta real não traz hora de queda");
                assert!(r.clusters.is_empty());
            } else {
                assert!(r.maior_cluster >= 1, "{}: esperava ao menos 1 queda agrupada", f.perfil);
                com_queda += 1;
            }
        }
        assert_eq!(com_queda, 2, "MA5800 e MA5600T têm hora de queda nas fixtures");
    }

    #[test]
    fn detalhe_da_olt_traz_o_que_a_lista_nao_traz() {
        let app = app();
        let fonte = app.nes()[0].fonte.as_str().to_string();
        let olt = app.nes()[0].olt_ids[0].as_str().to_string();

        let lista = olts_de(&app, &fonte).expect("listar OLTs");
        let detalhe = detalhe_olt_de(&app, &fonte, &olt).expect("detalhe da OLT");

        // O serial é o motivo de `get_olt_info` existir: ele NÃO está no DTO da lista.
        assert!(!detalhe.serial.is_empty(), "serial vazio na fixture do piloto");
        assert_eq!(detalhe.id, olt);
        assert_eq!(detalhe.fonte, fonte);
        assert_eq!(detalhe.modelo, lista[0].modelo);
        assert_eq!(detalhe.ip, lista[0].ip);
        // Uptime em dias e em horas vêm do MESMO segundo do NE: não podem divergir.
        assert_eq!(detalhe.uptime_dias, detalhe.uptime_horas.map(|h| h / 24));
        // A contagem de PONs é de `list_pon_ports`, não campo inventado no detalhe.
        assert_eq!(detalhe.pons, Some(pons_de(&app, &fonte, &olt).expect("listar PONs").len()));
    }

    #[test]
    fn detalhe_de_olt_de_outra_fonte_falha_alto() {
        let app = app();
        let nes = app.nes();
        let fonte_a = nes[0].fonte.as_str().to_string();
        let olt_b = nes[1].olt_ids[0].as_str().to_string();

        let erro = detalhe_olt_de(&app, &fonte_a, &olt_b).expect_err("deveria recusar");
        assert!(
            erro.contains("não serve a OLT"),
            "mensagem precisa dizer que a fonte não serve a OLT: {erro}"
        );
    }

    #[test]
    fn detalhe_com_fonte_desconhecida_falha_alto() {
        let app = app();
        let olt = app.nes()[0].olt_ids[0].as_str().to_string();

        let erro = detalhe_olt_de(&app, "fonte-que-nao-existe", &olt).expect_err("deveria recusar");
        assert!(erro.contains("fonte desconhecida"), "mensagem: {erro}");
    }

    #[test]
    fn as_tres_familias_respondem_o_detalhe() {
        // Mock tem três perfis (nokia-7360 piloto A + MA5800 + MA5600T): o detalhe não pode
        // funcionar só num deles.
        let app = app();
        assert_eq!(app.nes().len(), 3, "esperava três perfis de fixture");

        let mut modelos = Vec::new();
        for ne in app.nes() {
            let fonte = ne.fonte.as_str().to_string();
            let olt = ne.olt_ids[0].as_str().to_string();
            let d = detalhe_olt_de(&app, &fonte, &olt).expect("detalhe em cada perfil");
            modelos.push(d.modelo.clone());
        }
        modelos.sort();
        modelos.dedup();
        assert_eq!(modelos.len(), 3, "os três perfis devolveram o mesmo modelo: {modelos:?}");
    }

    #[test]
    fn escrita_e_massiva_recusadas_no_ne_ao_vivo() {
        let app = app();
        app.nes.write().unwrap().push(ne_ao_vivo());
        let ne = app.ne("ne-teste").unwrap();

        let e = previa_escrita_de(
            &app,
            PedidoEntrada {
                tipo: "reset".into(),
                olt: "olt-7360-teste".into(),
                rack: 1,
                subrack: 1,
                slot: 1,
                porta: 1,
                onu: "ont-1-1-5-16-5".into(),
                sn: "ALCL00000000".into(),
                nome: String::new(),
                atual: String::new(),
                novo: String::new(),
                modo: None,
                perfil: None,
            },
        )
        .expect_err("escrita desligada no NE ao vivo");
        assert!(e.contains("desligada"), "{e}");
        assert_eq!(app.guarda.pendentes(), 0, "nenhum token emitido");

        let m = massiva_de(&app, ne.fonte.as_str(), ne.olt_ids[0].as_str(), 1, 1, 1, 1, None)
            .expect_err("massiva saiu da v1 no NE ao vivo");
        assert!(m.contains("massiva"), "{m}");
    }

    #[test]
    fn fonte_sem_sessao_explica_o_motivo() {
        let app = app();
        let cfg = ConfigAoVivo {
            id: "ne-caido".into(),
            rotulo: "NE caído".into(),
            host: "10.0.0.99".into(),
            olt_id: "olt-7360-caido".into(),
            olt_modelo: "7360 ISAM FX-8".into(),
            cli_usuario: "isadmin".into(),
            tl1_usuario: None,
        };
        app.nes
            .write()
            .unwrap()
            .push(Arc::new(ao_vivo::ne_sem_sessao(&cfg, "conexão recusada".into())));

        let dto = fontes_de(&app)
            .into_iter()
            .find(|f| f.id == "ne-caido")
            .expect("fonte cadastrada aparece");
        assert!(dto.ao_vivo && !dto.conectada);
        assert_eq!(dto.motivo.as_deref(), Some("conexão recusada"));

        let e = olts_de(&app, "ne-caido").expect_err("sem sessão não lista");
        assert!(e.contains("sem sessão") && e.contains("conexão recusada"), "{e}");
    }

    #[test]
    fn fonte_ao_vivo_aparece_com_modulo_a_e_flag() {
        let app = app();
        app.nes.write().unwrap().push(ne_ao_vivo());
        let f = fontes_de(&app).into_iter().find(|f| f.id == "ne-teste").unwrap();
        assert_eq!(f.modulo, "A");
        assert!(f.ao_vivo);
        assert!(f.conectada);
    }

    // ---------- as 4 leituras que faltavam da Fase 1 (§7.1) ----------

    #[test]
    fn test_connectivity_traz_a_ressalva_p3_do_modulo_a() {
        let app = app();
        for f in fontes_de(&app) {
            let c = conectividade_de(&app, &f.id).expect("test_connectivity no mock");
            assert!(c.alcancou_servidor, "{}", f.id);
            assert_eq!(c.modulo, f.modulo, "a resposta vem do módulo da própria fonte");
            // SPEC §3.3 (P3): não se afirma que a OLT responde; o AMS só existe no módulo A.
            assert!(c.ressalva.contains("OLT"), "{}: {}", f.id, c.ressalva);
            assert_eq!(c.ressalva.contains("AMS"), f.modulo == "A", "{}: {}", f.id, c.ressalva);
            assert!(c.latencia_ms.is_some(), "o mock devolve latência em ms");
        }
    }

    #[test]
    fn perfis_saem_por_tipo_e_tipo_desconhecido_falha() {
        let app = app();
        let fonte = fontes_de(&app)[0].id.clone();
        let perfis = perfis_de(&app, &fonte, "bandwidth").expect("list_profiles bandwidth");
        assert!(!perfis.is_empty(), "fixture do piloto A tem perfis de banda");
        assert!(perfis.iter().all(|p| p.tipo == "bandwidth"));
        assert!(perfis.iter().all(|p| !p.nome.is_empty()));

        let erro = perfis_de(&app, &fonte, "nao-existe").expect_err("tipo inválido");
        assert!(erro.contains("desconhecido"), "{erro}");
    }

    #[test]
    fn modo_de_autenticacao_da_onu_vem_do_contrato() {
        let app = app();
        let f = fontes_de(&app)[0].id.clone();
        let olt = olts_de(&app, &f).unwrap()[0].id.clone();
        let pon = pons_de(&app, &f, &olt).unwrap()[0].clone();
        let pag = onus_da_pon(&app, &f, &olt, Some((pon.rack, pon.subrack, pon.slot, pon.porta)), None, OrdemOnu::Sn)
            .expect("onus da PON");
        let onu = pag.itens.first().expect("fixture tem ONU").id.clone();

        let m = modo_auth_de(&app, &f, &onu).expect("get_onu_auth_mode");
        assert_eq!(m.onu, onu);
        assert_eq!(m.modulo, "A");
        assert!(
            ["sn", "loid", "password", "none"].contains(&m.modo.as_str()),
            "modo fora do vocabulário do contrato: {}",
            m.modo
        );
    }

    #[test]
    fn optica_e_perfil_pontual_chegam_na_tela() {
        let app = app();
        let f = fontes_de(&app)[0].id.clone();

        let o = optica_de(&app, &f, "ont-1-1-1-1-5").expect("óptica da fixture");
        assert_eq!((o.rx_dbm, o.olt_rx_dbm), (Some(-24.56), Some(-29.2)));
        assert_eq!((o.onu.as_str(), o.modulo.as_str()), ("ont-1-1-1-1-5", "A"));
        let e = optica_de(&app, &f, "ont-1-1-1-1-6").expect_err("sem medição");
        assert!(e.contains("não devolveu óptica"), "{e}");

        let p = perfil_de(&app, &f, "line", "HSI_1G_DOWN").expect("perfil");
        assert_eq!((p.nome.as_str(), p.tipo.as_str()), ("HSI_1G_DOWN", "line"));
        let e = perfil_de(&app, &f, "line", "nao-existe").expect_err("não existe");
        assert!(e.contains("nao-existe"), "{e}");
        assert!(perfil_de(&app, &f, "xyz", "p").unwrap_err().contains("desconhecido"));
    }

    #[test]
    fn dados_operacionais_chegam_na_tela_e_dao_o_motivo_da_queda() {
        let app = app();
        let f = fontes_de(&app)[0].id.clone();

        let d = operacional_de(&app, &f, "ont-1-1-1-1-9").expect("amostra medida");
        assert_eq!((d.loss_of_signal, d.dying_gasp, d.tod_sync), (Some(false), Some(false), Some(false)));
        assert_eq!(d.distance.as_deref(), Some("1.8"), "valor cru do NE");
        assert_eq!(d.down_reason.as_deref(), Some("dying-gasp"));
        assert_eq!((d.onu.as_str(), d.modulo.as_str()), ("ont-1-1-1-1-9", "A"));

        assert_eq!(onu_de(&app, &f, "ont-1-1-1-1-9").unwrap().motivo_queda.as_deref(), Some("dying-gasp"));
        // sem dados operacionais: o detalhe continua abrindo, com o motivo vazio
        assert_eq!(onu_de(&app, &f, "ont-1-1-1-1-6").unwrap().motivo_queda, None);
        let e = operacional_de(&app, &f, "ont-1-1-1-1-6").expect_err("sem medição");
        assert!(e.contains("não devolveu dados operacionais"), "{e}");
    }

    /// Fonte ao vivo com o adaptador A inteiro (CLI + TL1) sobre transcrições, sem rede.
    /// Devolve o registro do que iria ao socket da CLI.
    fn ne_ao_vivo_a() -> (Aplicacao, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use gpon_nokia_cli::adaptador::AdaptadorA;
        use gpon_nokia_cli::replay::{ReplaySessao, FIXTURES_7360};
        use gpon_nokia_cli::transport::{CliConfig, CliTransport};
        // a óptica gravada é da ONT 5; aqui ela é reendereçada para a 9 só para o teste
        let optica = include_str!("../../nokia-cli/fixtures/optics.xml").replace("1/1/1/1/5", "1/1/1/1/9");
        let mut gravacoes = FIXTURES_7360.to_vec();
        gravacoes.push(("show equipment ont optics 1/1/1/1/9 xml", optica.as_str()));
        let cli = ReplaySessao::nova(&gravacoes);
        let pedidos = cli.pedidos();
        let ont = RTRV_ONT.replace("ONT-1-1-5-16-5", "ONT-1-1-1-1-9");
        let tl1 = gpon_tl1::transport::Tl1Transport::novo(
            gpon_tl1::transport::Tl1Config::novo("ne-a", "olt-a", "10.0.0.11"),
            Box::new(gpon_tl1::sessao::SessaoTl1Roteirizada::nova(&[(
                "RTRV-ONT::ONT-1-1-1-1-9::;",
                ont.as_str(),
            )])),
        );
        let cli = CliTransport::novo(CliConfig::padrao("olt-a", "ne-a", "10.0.0.11"), Box::new(cli));
        let mut ne = Arc::into_inner(ne_ao_vivo()).expect("único dono");
        ne.fonte = SourceId::novo("ne-a");
        ne.olt_ids = vec![OltId::novo("olt-a")];
        ne.transporte = Some(Box::new(AdaptadorA::novo(cli, Some(tl1))));
        let app = app();
        app.nes.write().unwrap().push(Arc::new(ne));
        (app, pedidos)
    }

    const COMANDOS_DO_AID_9: [&str; 3] = [
        "show equipment ont operational-data 1/1/1/1/9",
        "show equipment ont interface 1/1/1/1/9 detail",
        "info configure equipment ont interface 1/1/1/1/9 flat",
    ];

    #[test]
    fn onu_dto_na_fonte_ao_vivo_sai_preenchido_das_transcricoes() {
        let (app, pedidos) = ne_ao_vivo_a();
        let o = onu_de(&app, "ne-a", "ont-1-1-1-1-9").expect("get_onu");
        assert_eq!(
            (o.vendor.as_str(), o.modelo_hw.as_str(), o.modelo_sw.as_str()),
            ("ALCL", "MODELO-HGU-0000", "3FE00000IJJJ31")
        );
        assert_eq!(o.motivo_queda.as_deref(), Some("dying-gasp"));
        assert_eq!(o.ficha.admin_state.as_deref(), Some("up"));
        assert_eq!(o.ficha.planned_us_rate.as_deref(), Some("nominal-line-rate"));
        assert_eq!(o.ficha.num_tconts.as_deref(), Some("32"));
        assert_eq!(o.ficha.cfgfile2_ver_psv, None);
        assert_eq!(o.aviso_ficha, None);
        assert_eq!(*pedidos.lock().unwrap(), COMANDOS_DO_AID_9);
        // os campos da ficha saem planos no JSON que a tela lê
        let json = serde_json::to_value(&o).unwrap();
        assert_eq!(json["admin_state"], "up");
    }

    /// O que a tela faz ao abrir uma ONU: óptica + dados operacionais + TC. Cinco comandos, um AID.
    #[test]
    fn abrir_o_detalhe_manda_so_os_comandos_daquele_aid() {
        let (app, pedidos) = ne_ao_vivo_a();
        optica_de(&app, "ne-a", "ont-1-1-1-1-9").expect("óptica");
        let d = operacional_de(&app, "ne-a", "ont-1-1-1-1-9").expect("operacional");
        assert_eq!(d.ficha.equip_id.as_deref(), Some("MODELO-HGU-0000"));
        let p = desempenho_de(&app, "ne-a", "ont-1-1-1-1-9").expect("contadores TC");
        assert_eq!(
            (p.lost_frags_down, p.lost_frags_up, p.receive_frags, p.transmit_frags),
            (Some(0), Some(0), Some(4846), Some(2463))
        );
        assert_eq!(
            (p.receive_blocks, p.transmit_blocks, p.bad_headers),
            (Some(126662), Some(10876), Some(0))
        );
        assert_eq!(
            (p.intervalo.as_str(), p.ont_idx.as_str(), p.modulo.as_str()),
            ("current-interval", "1/1/1/1/9", "A")
        );
        let mut esperados = vec!["show equipment ont optics 1/1/1/1/9 xml"];
        esperados.extend(COMANDOS_DO_AID_9);
        esperados.push("show equipment ont tc-layer ont-side current-interval 1/1/1/1/9");
        assert_eq!(*pedidos.lock().unwrap(), esperados);
    }

    #[test]
    fn recusa_em_a_diz_o_motivo_e_aponta_o_mapa() {
        for op in ["list_services", "list_onu_register_history", "download_backup"] {
            let texto = falha(TransportError::NaoSuportado { modulo: "A".into(), operacao: op });
            assert!(texto.contains(op), "{texto}");
            assert!(texto.contains("sem comando medido no NE 7360"), "{texto}");
            assert!(texto.contains("docs/FASE2-MAPA.md §3.3"), "{texto}");
        }
        // o motivo é do 7360: outro módulo não recebe o texto de A
        let c = falha(TransportError::NaoSuportado {
            modulo: "C".into(),
            operacao: "list_services",
        });
        assert!(!c.contains("7360"), "{c}");

        // caminho real: o adaptador recusa e a mensagem chega com o motivo
        let app = app();
        app.nes.write().unwrap().push(ne_ao_vivo());
        let e = busca_de(&app, "ne-teste", "sn", "ALCL:1").err().expect("sem busca no replay");
        assert!(e.contains("find_onu_by_sn") && e.contains("AMS"), "{e}");
    }

    // ---------- busca por SN em todas as OLTs ----------

    pub(crate) const SN_BUSCADO: &str = "ALCL:0000AAAA";
    pub(crate) const CMD_INDICE: &str = "show equipment ont index sn:ALCL:0000AAAA";
    pub(crate) const CMD_PON: &str = "show equipment ont status pon 1/1/1/1 xml";

    pub(crate) type Pedidos = Arc<std::sync::Mutex<Vec<String>>>;

    /// Aplicação só com as fontes ao vivo dadas (sem as fixtures embutidas).
    fn so_com(fontes: Vec<Arc<Ne>>) -> Aplicacao {
        let app = app();
        *app.nes.write().unwrap() = fontes;
        app
    }

    /// Fonte do adaptador A sobre o replay; `tem` decide o que o índice do serial devolve.
    pub(crate) fn fonte_a(id: &str, tem: bool) -> (Arc<Ne>, Pedidos) {
        use gpon_nokia_cli::adaptador::AdaptadorA;
        use gpon_nokia_cli::replay::{ReplaySessao, FIXTURES_7360};
        use gpon_nokia_cli::transport::{CliConfig, CliTransport};
        let vazio = include_str!("../../nokia-cli/fixtures/ont_index_sn.txt")
            .replace("sn:ALCL:0000AAAA   1/1/1/1/9", "")
            .replace("index count : 1", "index count : 0");
        let mut gravacoes = FIXTURES_7360.to_vec();
        if !tem {
            gravacoes.retain(|(c, _)| *c != CMD_INDICE);
            gravacoes.push((CMD_INDICE, vazio.as_str()));
        }
        let cli = ReplaySessao::nova(&gravacoes);
        let pedidos = cli.pedidos();
        let cli = CliTransport::novo(CliConfig::padrao(id, id, "10.0.0.11"), Box::new(cli));
        let mut ne = Arc::into_inner(ne_ao_vivo()).expect("único dono");
        ne.fonte = SourceId::novo(id);
        ne.rotulo = format!("OLT {id}");
        ne.olt_ids = vec![OltId::novo(id)];
        ne.transporte = Some(Box::new(AdaptadorA::novo(cli, None)));
        (Arc::new(ne), pedidos)
    }

    pub(crate) fn fonte_sem_sessao(id: &str) -> Arc<Ne> {
        let mut ne = Arc::into_inner(ne_ao_vivo()).expect("único dono");
        ne.fonte = SourceId::novo(id);
        ne.rotulo = format!("OLT {id}");
        ne.transporte = None;
        ne.motivo_sem_sessao = Some("login CLI recusado".into());
        Arc::new(ne)
    }

    fn ids(fontes: &[FonteBuscaDto]) -> Vec<&str> {
        fontes.iter().map(|f| f.id.as_str()).collect()
    }

    pub(crate) fn enviados(p: &Pedidos) -> Vec<String> {
        p.lock().unwrap().clone()
    }

    #[test]
    fn busca_geral_para_na_primeira_olt_que_acha_na_ordem_do_cadastro() {
        let (a, pa) = fonte_a("a", false);
        let (b, pb) = fonte_a("b", true);
        let (c, pc) = fonte_a("c", true);
        let r = busca_em_todas_de(&so_com(vec![a, b, c]), "sn", SN_BUSCADO).expect("busca");

        let onde = r.achada_em.expect("achada");
        assert_eq!((onde.id.as_str(), onde.rotulo.as_str()), ("b", "OLT b"));
        assert_eq!(onde.host, "10.0.0.11");
        assert_eq!((r.itens.len(), r.itens[0].id.as_str()), (1, "ont-1-1-1-1-9"));
        assert_eq!(ids(&r.consultadas), ["a", "b"]);
        assert!(r.nao_consultadas.is_empty());
        // R1: 1 índice onde não tem; índice + PON do AID onde tem; nada depois.
        assert_eq!(enviados(&pa), [CMD_INDICE]);
        assert_eq!(enviados(&pb), [CMD_INDICE, CMD_PON]);
        assert!(enviados(&pc).is_empty(), "achou em b: c não pode ser consultada");
    }

    #[test]
    fn busca_geral_sem_resultado_diz_quantas_e_quais_olts() {
        let (a, pa) = fonte_a("a", false);
        let (b, pb) = fonte_a("b", false);
        let r = busca_em_todas_de(&so_com(vec![a, b]), "sn", SN_BUSCADO).expect("busca");

        assert!(r.itens.is_empty() && r.achada_em.is_none() && r.nao_consultadas.is_empty());
        assert_eq!(
            r.aviso.as_deref(),
            Some("SN não encontrado nas 2 OLTs consultadas (OLT a, OLT b)")
        );
        assert_eq!((enviados(&pa), enviados(&pb)), (vec![CMD_INDICE.into()], vec![CMD_INDICE.into()]));
    }

    #[test]
    fn busca_geral_segue_apos_fonte_sem_sessao_ou_com_erro_e_nao_mistura_com_nao_achou() {
        let (a, _) = fonte_a("a", false);
        let (c, pc) = fonte_a("c", true);
        let r = busca_em_todas_de(&so_com(vec![a, fonte_sem_sessao("b"), c]), "sn", SN_BUSCADO)
            .expect("fonte sem sessão não derruba a busca");
        assert_eq!(r.achada_em.expect("achada").id, "c");
        assert_eq!(ids(&r.consultadas), ["a", "c"]);
        assert_eq!(r.nao_consultadas.len(), 1);
        assert_eq!(r.nao_consultadas[0].fonte.id, "b");
        assert_eq!(r.nao_consultadas[0].motivo, "sem sessão: login CLI recusado");
        assert_eq!(enviados(&pc), [CMD_INDICE, CMD_PON]);

        // Erro do NE (o replay sem evidência vira falha de rede) também é "não consultada".
        let (ruim, _) = fonte_a("ruim", true);
        let r = busca_em_todas_de(&so_com(vec![ruim]), "sn", "ALCL:0000BBBB").expect("busca");
        assert!(r.consultadas.is_empty());
        assert!(r.nao_consultadas[0].motivo.contains("falha de rede"), "{:?}", r.nao_consultadas);
        let aviso = r.aviso.unwrap();
        assert!(aviso.starts_with("nenhuma OLT pôde ser consultada"), "{aviso}");
    }

    #[test]
    fn busca_geral_so_aceita_sn_e_nao_envia_comando() {
        let (a, pa) = fonte_a("a", true);
        let app = so_com(vec![a]);
        for criterio in ["alias", "vlan"] {
            let e = busca_em_todas_de(&app, criterio, "cliente-0005").expect_err(criterio);
            assert!(e.contains("só por SN"), "{e}");
            // Numa fonte só, a recusa continua a de hoje.
            let e = busca_de(&app, "a", criterio, "cliente-0005").err().expect(criterio);
            assert!(e.contains("find_onu_by_sn") && e.contains("AMS"), "{e}");
        }
        assert!(busca_em_todas_de(&app, "sn", "  ").is_err());
        assert!(enviados(&pa).is_empty());
    }

    #[test]
    fn busca_geral_com_olt_ao_vivo_ignora_as_fixtures() {
        // Um SN que a primeira fixture tem: sem a regra, ela responderia no lugar da OLT real.
        let lab = app();
        let fixture = fontes_de(&lab)[0].id.clone();
        let olt = olts_de(&lab, &fixture).unwrap()[0].id.clone();
        let sn = onus_da_pon(&lab, &fixture, &olt, None, None, OrdemOnu::Sn).unwrap().itens[0]
            .sn
            .clone();
        let com_fixtures = |fonte: Arc<Ne>| {
            let app = app();
            app.nes.write().unwrap().push(fonte);
            app
        };

        // OLT real sem sessão: a fixture não assume o lugar dela.
        let r = busca_em_todas_de(&com_fixtures(fonte_sem_sessao("real")), "sn", &sn).unwrap();
        assert!(r.achada_em.is_none() && r.itens.is_empty() && r.consultadas.is_empty());
        let fora: Vec<&str> = r.nao_consultadas.iter().map(|n| n.fonte.id.as_str()).collect();
        assert_eq!(fora, ["real"]);

        // OLT real que não tem: a contagem é só dela.
        let (real, pedidos) = fonte_a("real", false);
        let r = busca_em_todas_de(&com_fixtures(real), "sn", SN_BUSCADO).unwrap();
        assert!(r.achada_em.is_none() && r.nao_consultadas.is_empty());
        assert_eq!(ids(&r.consultadas), ["real"]);
        assert_eq!(
            r.aviso.as_deref(),
            Some("SN não encontrado na única OLT consultada (OLT real)")
        );
        assert_eq!(enviados(&pedidos), [CMD_INDICE]);

        // OLT real que tem: achada nela, mesmo cadastrada depois das fixtures.
        let (real, _) = fonte_a("real", true);
        let r = busca_em_todas_de(&com_fixtures(real), "sn", SN_BUSCADO).unwrap();
        assert_eq!(r.achada_em.expect("achada").id, "real");
        assert_eq!(ids(&r.consultadas), ["real"]);
    }

    #[test]
    fn busca_geral_nas_fixtures_acha_a_onu_de_outra_fonte_sem_escolher_olt() {
        let app = app();
        let fontes = fontes_de(&app);
        let (primeira, segunda) = (&fontes[0].id, &fontes[1].id);
        let olt = olts_de(&app, segunda).unwrap()[0].id.clone();
        let sn = onus_da_pon(&app, segunda, &olt, None, None, OrdemOnu::Sn)
            .unwrap()
            .itens
            .into_iter()
            .map(|o| o.sn)
            .find(|sn| busca_de(&app, primeira, "sn", sn).is_err())
            .expect("uma ONU que só existe na segunda fixture");

        let r = busca_em_todas_de(&app, "sn", &sn).expect("busca");
        assert_eq!(&r.achada_em.expect("achada").id, segunda);
        assert_eq!(r.itens[0].sn, sn);
        assert_eq!(ids(&r.consultadas), [primeira.as_str(), segunda.as_str()]);
    }

    #[test]
    fn export_inventory_e_recusado_no_ne_ao_vivo_e_marcado_como_mock_no_mock() {
        let app = app();
        // Mock: o contrato responde, mas o resultado é do mock em memória — a tela tem de saber.
        let f = fontes_de(&app)[0].id.clone();
        let r = exportar_inventario_de(&app, &f).expect("export no mock");
        assert!(r.linhas > 0);
        assert!(r.aviso.is_some(), "sha fictício do mock tem de vir com aviso");
        assert!(r.sha256.starts_with("(mock)"), "{}", r.sha256);

        // NE ao vivo: recusa do núcleo (exigiria varrer as PONs — R1).
        app.nes.write().unwrap().push(ne_ao_vivo());
        let erro = exportar_inventario_de(&app, "ne-teste").expect_err("ao vivo recusa");
        assert!(erro.contains("varrer") && erro.contains("R1"), "{erro}");
    }

    // ---------- a listagem de cada lab, da fonte ao detalhe (contagens das fixtures) ----------

    /// O que a fixture de um lab contém — a régua do que o app tem de listar.
    struct Lab {
        rotulo: &'static str,
        modulo: &'static str,
        olt: &'static str,
        modelo: &'static str,
        /// (porta, tecnologia, admin up, split, ONUs) — todas em rack 1, subrack 1, slot 1.
        pons: &'static [(u8, &'static str, bool, u8, usize)],
        /// online, offline, los, com hora de queda, com MAC.
        estados: [usize; 5],
        perfis: &'static [(&'static str, usize)],
        alarmes: usize,
        opticas: usize,
        operacionais: usize,
    }

    const LABS: [Lab; 3] = [
        Lab {
            rotulo: "lab-nokia-7360",
            modulo: "A",
            olt: "olt-7360-1",
            modelo: "7360 ISAM FX-8",
            pons: &[(1, "gpon", true, 128, 11)],
            estados: [11, 0, 0, 0, 0],
            perfis: &[("bandwidth", 12), ("line", 4)],
            alarmes: 1,
            opticas: 1,
            operacionais: 1,
        },
        Lab {
            rotulo: "lab-ma5800",
            modulo: "C",
            olt: "olt-ma5800-1",
            modelo: "MA5800-X7",
            pons: &[(1, "gpon", true, 128, 2), (2, "gpon", true, 64, 0)],
            estados: [1, 0, 1, 2, 1],
            perfis: &[("line", 1), ("dba", 1), ("onu_type", 1)],
            alarmes: 1,
            opticas: 0,
            operacionais: 0,
        },
        Lab {
            rotulo: "lab-ma5600t",
            modulo: "C",
            olt: "olt-ma5600t-1",
            modelo: "MA5600T",
            pons: &[(1, "gpon", true, 64, 3), (2, "epon", false, 32, 0)],
            estados: [1, 1, 1, 2, 2],
            perfis: &[("line", 1), ("dba", 1), ("onu_type", 1)],
            alarmes: 2,
            opticas: 0,
            operacionais: 0,
        },
    ];

    #[test]
    fn cada_lab_lista_da_fonte_ao_detalhe_da_onu() {
        let app = app();
        let fontes = fontes_de(&app);
        assert_eq!(
            fontes.iter().map(|f| f.rotulo.as_str()).collect::<Vec<_>>(),
            LABS.map(|l| l.rotulo),
            "os três labs, nesta ordem"
        );

        for (f, lab) in fontes.iter().zip(&LABS) {
            let n = lab.rotulo;
            assert_eq!((f.modulo.as_str(), f.conectada, f.ao_vivo), (lab.modulo, true, false), "{n}");

            let olts = olts_de(&app, &f.id).unwrap();
            assert_eq!(olts.len(), 1, "{n}");
            assert_eq!((olts[0].id.as_str(), olts[0].modelo.as_str()), (lab.olt, lab.modelo), "{n}");

            let pons = pons_de(&app, &f.id, lab.olt).unwrap();
            let lidas: Vec<_> = pons
                .iter()
                .map(|p| (p.porta, p.tecnologia.to_lowercase(), p.admin_up, p.split_ratio, p.onus as usize))
                .collect();
            let esperadas: Vec<_> =
                lab.pons.iter().map(|p| (p.0, p.1.to_string(), p.2, p.3, p.4)).collect();
            assert_eq!(lidas, esperadas, "{n}: PONs");

            let mut onus = Vec::new();
            for p in &pons {
                assert_eq!((p.rack, p.subrack, p.slot), (1, 1, 1), "{n}");
                let pag = onus_da_pon(&app, &f.id, lab.olt, Some((1, 1, 1, p.porta)), None, OrdemOnu::Sn)
                    .unwrap();
                assert_eq!(pag.total, p.onus as usize, "{n} PON {}", p.rotulo);
                assert_eq!(pag.itens.len(), pag.total, "{n}: página cortada");
                assert_eq!(pag.modulo, lab.modulo, "{n}");
                onus.extend(pag.itens);
            }

            let de_estado = |e: &str| onus.iter().filter(|o| o.estado.eq_ignore_ascii_case(e)).count();
            assert_eq!(
                [
                    de_estado("online"),
                    de_estado("offline"),
                    de_estado("los"),
                    onus.iter().filter(|o| o.ultima_queda.is_some()).count(),
                    onus.iter().filter(|o| o.mac.is_some()).count(),
                ],
                lab.estados,
                "{n}: online, offline, los, com queda, com MAC"
            );

            let (mut opticas, mut operacionais) = (0, 0);
            for o in &onus {
                let d = onu_de(&app, &f.id, &o.id).unwrap();
                assert_eq!((&d.sn, &d.nome, &d.mac, d.olt.as_str()), (&o.sn, &o.nome, &o.mac, lab.olt));
                assert_eq!(modo_auth_de(&app, &f.id, &o.id).unwrap().modo, "sn", "{n}");
                assert_eq!(busca_de(&app, &f.id, "sn", &o.sn).unwrap().itens[0].id, o.id, "{n}");
                opticas += usize::from(optica_de(&app, &f.id, &o.id).is_ok());
                operacionais += usize::from(operacional_de(&app, &f.id, &o.id).is_ok());
            }
            assert_eq!((opticas, operacionais), (lab.opticas, lab.operacionais), "{n}");

            for (tipo, qtd) in lab.perfis {
                let itens = perfis_de(&app, &f.id, tipo).unwrap();
                assert_eq!(itens.len(), *qtd, "{n}: perfis {tipo}");
                let p = perfil_de(&app, &f.id, tipo, &itens[0].nome).unwrap();
                assert_eq!(p.tipo, *tipo, "{n}");
            }
            let alarmes = alarmes_de(&app, &f.id, None).unwrap();
            assert_eq!(alarmes.len(), lab.alarmes, "{n}: alarmes");
            assert!(alarmes.iter().all(|a| a.ne == lab.olt), "{n}: alarme de outro lab");
        }
    }

    /// Os três labs têm a PON 1/1/1/1: quem guarda a listagem precisa da fonte na chave, e uma
    /// fonte nunca pode responder pela OLT de outra.
    #[test]
    fn pon_de_mesmo_caminho_nao_mistura_labs() {
        let app = app();
        let mut vistas = std::collections::BTreeSet::new();
        for (f, lab) in fontes_de(&app).iter().zip(&LABS) {
            let pag = onus_da_pon(&app, &f.id, lab.olt, Some((1, 1, 1, 1)), None, OrdemOnu::Sn).unwrap();
            for o in pag.itens {
                assert!(vistas.insert(o.sn.clone()), "{}: SN de outro lab: {}", lab.rotulo, o.sn);
            }
            for outro in LABS.iter().filter(|x| x.olt != lab.olt) {
                assert!(pons_de(&app, &f.id, outro.olt).is_err(), "{} serviu {}", lab.rotulo, outro.olt);
            }
        }
        assert_eq!(vistas.len(), 16, "11 + 2 + 3");
    }
}
