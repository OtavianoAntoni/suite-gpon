<script lang="ts">
	/**
	 * Casca da suíte — estrutura espelha a U2000 (SPEC §8.1), visual flat (§8).
	 *
	 * Árvore de inventário à esquerda (Fonte > OLT > PON > ONU, carregada sob demanda), painel de
	 * tarefas no rodapé, "Find by..." na barra superior. Todo dado vem do Rust por `ponte`; fora do
	 * Tauri a tela entra em modo demonstração e **avisa**.
	 */
	import { onMount, tick } from 'svelte';
	import { alternarTema, tema } from '#lib/theme.svelte';
	import {
		csvDasQuedas,
		dentroDoTauri,
		horaCurta,
		listarModulos,
		listarOperacoes,
		manifestoCapacidades,
		ponteDaTela,
		serve,
		type Alarme,
		type AuditoriaItem,
		type BuscaGeral,
		type ResultadoBusca,
		type ConectividadeDto,
		type Confirmacao,
		type Fonte,
		type InventarioDto,
		type Massiva,
		type ModoAuthDto,
		type Modulo,
		type ModuloInfo,
		type Onu,
		type Operacao,
		type OperacionalDto,
		type DesempenhoDto,
		type OpticaDto,
		type Olt,
		type OltDetalhe,
		type PerfilDto,
		type Previa,
		type Pon,
		type Ponte
	} from '#lib/ipc';
	import {
		aplicarFiltroPon,
		contar,
		ordenarPorQueda,
		rotuloDoFiltro,
		chaveOlt,
		chavePon,
		tiposDePerfil,
		FILTROS_BLOQUEADOS,
		FILTROS_PON,
		type FiltroPon
	} from '#lib/filtros';
	import { avisoResolvido, servidorDoAviso } from '#lib/avisos';
	import PainelAms from '#lib/PainelAms.svelte';
	import DialogoServidorAms from '#lib/DialogoServidorAms.svelte';
	import Paleta from '#lib/Paleta.svelte';
	import type { Contexto, Destino } from '#lib/paleta';
	import {
		ams,
		atualizarServidores,
		abrirOntDaBusca,
		atualizarEstado,
		escolherOlt,
		oltsFiltradas,
		onus as onusAms,
		selecionarOnt,
		selecionarPon,
		selecionarServidor,
		servidorAtivo
	} from '#lib/ams.svelte';
	import { hierarquiaAms } from '#lib/ams-arvore';
	import type { OltAms } from '#lib/ipc';

	let ponte: Ponte | null = null;
	let demo = $state(false);
	let erro = $state<string | null>(null);
	/** Avisos do start (ex.: fonte ao vivo salva que não autenticou). */
	let avisos = $state<string[]>([]);
	/** Cadastro de fonte ao vivo (NE Nokia 7360): segredo vai para o cofre do SO, nunca arquivo. */
	let mostrandoFonte = $state(false);
	let erroFonte = $state<string | null>(null);
	let salvandoFonte = $state(false);
	let formFonte = $state({
		id: '',
		rotulo: '',
		host: '',
		olt_id: '',
		olt_modelo: '7360 ISAM FX-8',
		cli_usuario: '',
		cli_senha: '',
		tl1_usuario: '',
		tl1_senha: ''
	});
	/** Id da fonte ao vivo em edição; `null` = o formulário é de cadastro novo. */
	let editandoFonte = $state<string | null>(null);
	let campoSenhaCli = $state<HTMLInputElement>();
	/** Confirmação de remoção em aberto (uma por vez). */
	let remocaoFonte = $state<{ id: string; enviando: boolean; erro?: string } | null>(null);

	let fontes = $state<Fonte[]>([]);
	let oltas = $state<Record<string, Olt[]>>({});
	let pons = $state<Record<string, Pon[]>>({});
	let onus = $state<Record<string, Onu[]>>({});
	let aberto = $state<Record<string, boolean>>({});

	let fonteSel = $state<Fonte | null>(null);
	/** Fonte ao vivo (NE real): na v1 a tela esconde escrita e massiva — o núcleo também recusa. */
	let aoVivo = $derived(fonteSel?.ao_vivo ?? false);
	let oltSel = $state<Olt | null>(null);
	let ponSel = $state<Pon | null>(null);
	let onuSel = $state<Onu | null>(null);

	/** Resposta de `get_olt_info` para a OLT selecionada (operação canônica própria, não campo da lista). */
	let oltDetalhe = $state<OltDetalhe | null>(null);
	/** Formulário de autorização de ONU — a escrita passa pela mesma trava de prévia/token. */
	let formAut = $state({ sn: '', modo: 'sn', perfil: '' });
	let mostrandoAutorizar = $state(false);

	type Area = 'inventario' | 'alarmes' | 'perfis' | 'matriz' | 'auditoria';
	let area = $state<Area>('inventario');
	/** O que o Inventário mostra: o servidor NM do topo ou o nó escolhido de uma fonte direta. */
	let vista = $state<'ams' | 'fonte'>('fonte');
	let dialogoServidor = $state<DialogoServidorAms>();
	let servidorNm = $derived(servidorAtivo());

	// Servidor que passou a conectar: o aviso de "sem sessão" do start deixa de valer.
	$effect(() => {
		const restantes = avisos.filter((a) => !avisoResolvido(a, ams.servidores));
		if (restantes.length < avisos.length) avisos = restantes;
	});

	function mostrarServidor() {
		area = 'inventario';
		vista = 'ams';
	}

	// ---------- árvore do inventário AMS (espelha a árvore do laboratório) ----------
	/** OLT aberta na árvore do AMS (uma por vez; `neId`). */
	let oltAmsAberta = $state<number | null>(null);
	/** Lista de ONUs do par (servidor, OLT) escolhido agora — de outra OLT não vale. */
	const listaAms = $derived(
		onusAms.fonte === ams.sel && onusAms.ne === (ams.olt?.ne_id ?? null) ? onusAms.dados : null
	);
	/** Rack > Subrack > Slot(LT) > PON > ONU, montada do que o AMS devolveu. */
	const arvoreAms = $derived(listaAms ? hierarquiaAms(listaAms) : null);

	/** Clique na OLT: abre a árvore e já dispara a carga das ONUs (sem botão). */
	function clicarOltAms(o: OltAms) {
		mostrarServidor();
		if (ams.olt?.ne_id === o.ne_id && oltAmsAberta === o.ne_id) {
			oltAmsAberta = null;
			return;
		}
		oltAmsAberta = o.ne_id;
		void escolherOlt(o);
	}

	/** PON aberta na árvore do AMS (para marcar a linha e listar as ONUs abaixo). */
	const ponAmsAberta = (lt: number, pon: number) =>
		ams.pon !== null && ams.pon !== 'sem' && ams.pon.lt === lt && ams.pon.pon === pon;

	function abrirPonAms(lt: number, pon: number) {
		mostrarServidor();
		selecionarPon({ lt, pon });
	}

	function abrirSemPosicaoAms() {
		mostrarServidor();
		selecionarPon('sem');
	}

	function escolherServidor(id: string) {
		mostrarServidor();
		void selecionarServidor(id);
	}
	/** Para onde o Ctrl+Shift+C volta ao fechar a matriz. */
	let areaAnterior: Area = 'inventario';
	let carregando = $state(true);

	let janela = $state(5);
	let massiva = $state<Massiva | null>(null);
	let analisando = $state(false);

	// ---------- filtros da tela da PON ----------
	// A lógica mora em `$lib/filtros` — pura e testada em `scripts/filtros.test.mjs`, que roda
	// no `npm run build`. Aqui fica só o estado da tela.
	let filtroPon = $state<FiltroPon>('todas');

	/** ONUs da PON selecionada — já vêm de `list_onus` em `abrirPon` (nada de chamada nova). */
	let onusDaPon = $derived(
		ponSel && fonteSel ? (onus[chavePon(fonteSel.id, ponSel)] ?? []) : []
	);

	let onusFiltradas = $derived(ordenarPorQueda(aplicarFiltroPon(onusDaPon, filtroPon)));
	let rotuloFiltroAtual = $derived(rotuloDoFiltro(filtroPon));

	let criterio = $state<'sn' | 'alias' | 'vlan'>('sn');
	let termo = $state('');
	/** Resultado da barra do topo, o único campo de busca do app: a regra é do núcleo. */
	let busca = $state<BuscaGeral | null>(null);
	let erroBusca = $state<string | null>(null);
	let buscando = $state(false);
	/** ALIAS vem do AMS e exige OLT; sem servidor NM, a fonte de laboratório responde. */
	let buscaIndisponivel = $derived(
		criterio === 'alias'
			? ams.sel
				? !ams.olt
				: aoVivo
			: criterio === 'vlan' && (!!ams.sel || aoVivo)
	);
	let dicaBusca = $derived(
		criterio === 'sn'
			? 'SN no AMS e em todas as OLTs (ex.: ALCL:0000AAAA)'
			: criterio === 'vlan'
				? buscaIndisponivel
					? 'VLAN indisponível'
					: 'Find by…'
				: ams.sel && ams.olt
					? `alias em ${ams.olt.nome} (AMS, mín. 3)`
					: buscaIndisponivel
						? 'ALIAS vem do AMS: escolha a OLT na árvore'
						: 'Find by…'
	);
	let alarmes = $state<Alarme[]>([]);
	/** Módulo da fonte que devolveu os alarmes em tela (a fonte selecionada pode mudar depois). */
	let alarmesModulo = $state<string | undefined>(undefined);

	// ---------- leituras por fonte / ONU ----------
	let conexoes = $state<Record<string, { testando: boolean; dto?: ConectividadeDto; erro?: string }>>({});
	let exportacoes = $state<Record<string, { exportando: boolean; dto?: InventarioDto; erro?: string }>>({});
	let tipoPerfil = $state('bandwidth');
	let perfis = $state<{ chave: string; lendo: boolean; itens?: PerfilDto[]; erro?: string } | null>(null);
	let modoAutenticacao = $state<{ chave: string; lendo: boolean; dto?: ModoAuthDto; erro?: string } | null>(null);
	let chavePerfis = $derived(`${fonteSel?.id}|${tipoPerfil}`);
	let chaveAuth = $derived(`${fonteSel?.id}|${onuSel?.id}`);
	let optica = $state<{ chave: string; lendo: boolean; dto?: OpticaDto; erro?: string } | null>(null);
	/** Só a resposta do último pedido de óptica vale. */
	let pedidoOptica = 0;
	/** Detalhe do perfil clicado; `lista` = a chave da listagem de onde ele saiu. */
	let perfilDetalhe = $state<{
		lista: string;
		nome: string;
		lendo: boolean;
		dto?: PerfilDto;
		erro?: string;
	} | null>(null);

	const motivoDe = (e: unknown) => String(e).replace(/^Error:\s*/, '');

	/**
	 * `get_onu_optical` da ONU aberta. É comando no NE: só roda quando o operador abre a ONU ou
	 * pede de novo — nunca em `$effect` nem em laço.
	 */
	async function lerOptica() {
		if (!ponte || !fonteSel || !onuSel) return;
		const fonte = fonteSel.id;
		const onu = onuSel.id;
		const chave = `${fonte}|${onu}`;
		if (optica?.chave === chave && optica.lendo) return;
		const meu = ++pedidoOptica;
		optica = { chave, lendo: true };
		try {
			const dto = await ponte.optica(fonte, onu);
			if (meu === pedidoOptica) optica = { chave, lendo: false, dto };
		} catch (e) {
			if (meu !== pedidoOptica) return;
			optica = { chave, lendo: false, erro: motivoDe(e) };
			registrar(`óptica de ${onu}: ${motivoDe(e)}`, 'erro');
		}
	}

	let operacional = $state<{ chave: string; lendo: boolean; dto?: OperacionalDto; erro?: string } | null>(
		null
	);
	/** Só a resposta do último pedido vale. */
	let pedidoOperacional = 0;

	/** Dados operacionais da ONU aberta. Comando no NE: mesma regra da óptica (nada de `$effect`). */
	async function lerOperacional() {
		if (!ponte || !fonteSel || !onuSel) return;
		const fonte = fonteSel.id;
		const onu = onuSel.id;
		const chave = `${fonte}|${onu}`;
		if (operacional?.chave === chave && operacional.lendo) return;
		const meu = ++pedidoOperacional;
		operacional = { chave, lendo: true };
		try {
			const dto = await ponte.operacional(fonte, onu);
			if (meu === pedidoOperacional) operacional = { chave, lendo: false, dto };
		} catch (e) {
			if (meu !== pedidoOperacional) return;
			operacional = { chave, lendo: false, erro: motivoDe(e) };
			registrar(`dados operacionais de ${onu}: ${motivoDe(e)}`, 'erro');
		}
	}

	let desempenho = $state<{ chave: string; lendo: boolean; dto?: DesempenhoDto; erro?: string } | null>(
		null
	);
	/** Só a resposta do último pedido vale. */
	let pedidoDesempenho = 0;

	/** Contadores TC da ONU aberta: mais um comando no mesmo AID (nada de `$effect`). */
	async function lerDesempenho() {
		if (!ponte || !fonteSel || !onuSel) return;
		const fonte = fonteSel.id;
		const onu = onuSel.id;
		const chave = `${fonte}|${onu}`;
		if (desempenho?.chave === chave && desempenho.lendo) return;
		const meu = ++pedidoDesempenho;
		desempenho = { chave, lendo: true };
		try {
			const dto = await ponte.desempenho(fonte, onu);
			if (meu === pedidoDesempenho) desempenho = { chave, lendo: false, dto };
		} catch (e) {
			if (meu !== pedidoDesempenho) return;
			desempenho = { chave, lendo: false, erro: motivoDe(e) };
			registrar(`contadores TC de ${onu}: ${motivoDe(e)}`, 'erro');
		}
	}

	const simNao = (v: boolean | null) => (v === null ? 'não informado' : v ? 'sim' : 'não');

	/** Ficha do AID (`interface … detail` e `info configure … flat`): chega com os dados operacionais. */
	const CAMPOS_FICHA = [
		['Admin state', 'admin_state'],
		['Tipo (act-ont-type)', 'act_ont_type'],
		['Equipment ID', 'equip_id'],
		['Versão de hardware (eqpt-ver-num)', 'eqpt_ver_num'],
		['Software ativo', 'sw_ver_act'],
		['Software passivo', 'sw_ver_psv'],
		['Software planejado', 'sw_ver_pland'],
		['Software a baixar', 'sw_dnload_version'],
		['US rate atual', 'actual_us_rate'],
		['US rate planejado', 'planned_us_rate'],
		['FEC upstream', 'fec_up'],
		['T-CONTs', 'num_tconts'],
		['Traffic schedulers', 'num_trf_sched'],
		['Filas de prioridade', 'num_prio_queues'],
		['Template', 'template_name'],
		['Subscriber location ID', 'subsloc_id'],
		['PLND var', 'plnd_var'],
		['VoIP allowed', 'voip_allowed'],
		['Cfgfile 1 ativo', 'cfgfile1_ver_act'],
		['Cfgfile 1 passivo', 'cfgfile1_ver_psv'],
		['Cfgfile 2 ativo', 'cfgfile2_ver_act'],
		['Cfgfile 2 passivo', 'cfgfile2_ver_psv'],
		['OMCI oper spec', 'oper_spec_ver'],
		['SN bundle status', 'sn_bundle_status'],
		['Tx power control', 'act_txpower_ctrl'],
		['Auto provisioning', 'auto_prov_status']
	] as const;
	type Ficha = Partial<
		Record<(typeof CAMPOS_FICHA)[number][1] | 'vendor_id' | 'aviso_ficha', string | null>
	>;
	let ficha = $derived(
		operacional?.chave === chaveAuth ? (operacional.dto as (OperacionalDto & Ficha) | undefined) : undefined
	);
	/** Óptica e operacional da ONU aberta (nunca os da ONU anterior). */
	let opticaAtual = $derived(optica?.chave === chaveAuth ? optica : null);
	let operacionalAtual = $derived(operacional?.chave === chaveAuth ? operacional : null);
	/** Valor que depende de uma leitura: distingue "lendo" e "falhou" de "o NE não informou". */
	function lido(
		leitura: { lendo: boolean; erro?: string } | null,
		valor: string | number | null | undefined
	) {
		if (valor !== null && valor !== undefined && valor !== '') return valor;
		if (leitura?.lendo) return 'lendo…';
		return leitura?.erro ? 'não lido' : 'não informado';
	}
	const statusOperacional = (estado: string) =>
		estado === 'online' ? 'up' : estado === '?' ? 'não informado' : 'down';

	async function verPerfil(kind: string, nome: string) {
		if (!ponte || !fonteSel) return;
		const lista = chavePerfis;
		perfilDetalhe = { lista, nome, lendo: true };
		// Só a resposta do perfil ainda escolhido vale.
		const vale = () => perfilDetalhe?.lista === lista && perfilDetalhe.nome === nome;
		try {
			const dto = await ponte.perfil(fonteSel.id, kind, nome);
			if (vale()) perfilDetalhe = { lista, nome, lendo: false, dto };
		} catch (e) {
			if (vale()) perfilDetalhe = { lista, nome, lendo: false, erro: motivoDe(e) };
			registrar(`perfil ${nome}: ${motivoDe(e)}`, 'erro');
		}
	}

	async function testarConexao(fonte: string) {
		if (!ponte) return;
		conexoes[fonte] = { testando: true };
		try {
			const dto = await ponte.testarConexao(fonte);
			conexoes[fonte] = { testando: false, dto };
			registrar(`teste de conexão de ${fonte}: ${dto.mensagem}`, dto.alcancou_servidor ? 'ok' : 'erro');
		} catch (e) {
			conexoes[fonte] = { testando: false, erro: motivoDe(e) };
			registrar(`teste de conexão de ${fonte}: ${motivoDe(e)}`, 'erro');
		}
	}

	async function exportarInventario(fonte: string) {
		if (!ponte) return;
		exportacoes[fonte] = { exportando: true };
		try {
			const dto = await ponte.exportarInventario(fonte);
			exportacoes[fonte] = { exportando: false, dto };
			registrar(`inventário de ${fonte}: ${dto.linhas} linha(s) → ${dto.caminho}`);
		} catch (e) {
			exportacoes[fonte] = { exportando: false, erro: motivoDe(e) };
			registrar(`exportar inventário de ${fonte}: ${motivoDe(e)}`, 'erro');
		}
	}

	/** Só roda por clique: é um comando no NE, não se dispara sozinho. */
	async function listarPerfis() {
		if (!ponte || !fonteSel) return;
		const chave = chavePerfis;
		perfis = { chave, lendo: true };
		perfilDetalhe = null;
		try {
			const itens = await ponte.perfis(fonteSel.id, tipoPerfil);
			perfis = { chave, lendo: false, itens };
			registrar(`perfis ${tipoPerfil}: ${itens.length}`);
		} catch (e) {
			perfis = { chave, lendo: false, erro: motivoDe(e) };
			registrar(`perfis ${tipoPerfil}: ${motivoDe(e)}`, 'erro');
		}
	}

	async function consultarModoAuth() {
		if (!ponte || !fonteSel || !onuSel) return;
		const chave = chaveAuth;
		modoAutenticacao = { chave, lendo: true };
		try {
			modoAutenticacao = { chave, lendo: false, dto: await ponte.modoAuth(fonteSel.id, onuSel.id) };
		} catch (e) {
			modoAutenticacao = { chave, lendo: false, erro: motivoDe(e) };
			registrar(`modo de autenticação: ${motivoDe(e)}`, 'erro');
		}
	}

	// Escrita: prévia → confirmação (o token é a prova de que o operador viu o que vai acontecer)
	let previa = $state<Previa | null>(null);
	let confirmacao = $state<Confirmacao | null>(null);
	let novoTexto = $state('');
	let editandoDesc = $state(false);
	let erroEscrita = $state<string | null>(null);
	let auditoria = $state<AuditoriaItem[]>([]);
	let operacoes = $state<Operacao[]>([]);
	let modulos = $state<ModuloInfo[]>([]);
	/** Manifesto do módulo (§3.1) indexado por id de operação — lido de `manifesto_capacidades`,
	 *  nunca copiado em TypeScript: nível e evidência vivem num lugar só (o TOML do crate). */
	let manifesto = $state<Record<string, { nivel: string; evidencia: string }>>({});

	// ---------- origem do dado (SPEC §3.4) e matriz (§3.1/§3.3) ----------
	let modulosConectados = $derived(
		[...new Set(fontes.filter((f) => f.conectada).map((f) => f.modulo as Modulo))].sort()
	);
	let opsDisponiveis = $derived(operacoes.filter((op) => modulosConectados.some((m) => serve(op.evidencias[m]))));
	let opsAusentes = $derived(operacoes.filter((op) => !modulosConectados.some((m) => serve(op.evidencias[m]))));

	function nomeModulo(tag: string): string {
		const rotulo = modulos.find((m) => m.tag === tag)?.rotulo;
		return rotulo ? `${tag} · ${rotulo}` : tag;
	}

	/** `null` = o módulo não serve a operação: não há badge, há mensagem acionável. */
	function textoBadge(modulo: string, operacao?: string): string | null {
		const glifo = operacoes.find((o) => o.id === operacao)?.evidencias[modulo as Modulo];
		if (glifo === '—') return null;
		return `via ${nomeModulo(modulo)}${glifo ? ` · ${glifo}` : ''}`;
	}

	function outrosModulos(op: Operacao, atual: string): Modulo[] {
		return (Object.keys(op.evidencias) as Modulo[]).filter((m) => m !== atual && serve(op.evidencias[m]));
	}

	function caminhoAlternativo(operacao: string, atual: string): string {
		const op = operacoes.find((o) => o.id === operacao);
		const outros = op ? outrosModulos(op, atual) : [];
		if (!outros.length) return `${operacao}: nenhum módulo tem evidência desta operação`;
		return `esse caminho existe em ${outros.map(nomeModulo).join(', ')}; abrir com Ctrl+K → ${operacao}`;
	}

	// ---------- paleta Ctrl+K ----------
	let paleta = $state<Paleta>();

	function contextoDaPaleta(id: string): Contexto {
		const op = operacoes.find((o) => o.id === id);
		const modulo = fonteSel?.modulo as Modulo | undefined;
		let moduloNaoServe: string | undefined;
		if (op && modulo && !serve(op.evidencias[modulo])) {
			const outros = outrosModulos(op, modulo);
			moduloNaoServe = outros.length
				? `o módulo ${modulo} não serve esta operação; há evidência em ${outros.map(nomeModulo).join(', ')}`
				: 'nenhum módulo tem evidência desta operação';
		}
		return {
			temFonte: !!fonteSel,
			// `abrirPon` troca a OLT sem reler o detalhe: detalhe de outra OLT não conta.
			temOlt: !!oltSel && oltDetalhe?.id === oltSel.id,
			temPon: !!ponSel,
			temOnu: !!onuSel,
			temServidorAms: !!servidorNm,
			aoVivo,
			moduloNaoServe
		};
	}

	/** Só navega e põe o foco. Nada é clicado: comando no NE continua sendo gesto do operador. */
	async function irPara(id: string, destino: Extract<Destino, { ok: true }>) {
		const { tela } = destino;
		if (tela === 'ams') mostrarServidor();
		else if (tela === 'alarmes') void carregarAlarmes();
		else if (tela === 'perfis') area = 'perfis';
		else if (tela !== 'busca' && tela !== 'servidor') {
			area = 'inventario';
			vista = 'fonte';
			if (tela === 'fonte' && fonteSel) await abrirFonte(fonteSel);
			if (tela === 'olt') {
				ponSel = null;
				onuSel = null;
				if (fonteSel && oltSel) aberto[chaveOlt(fonteSel.id, oltSel.id)] = true;
			}
			if (tela === 'pon') {
				onuSel = null;
				if (id === 'authorize_onu') mostrandoAutorizar = true;
			}
		}
		if (tela === 'busca') criterio = 'sn';
		if (!destino.foco) return;
		await tick();
		document.querySelector<HTMLElement>(`[data-op="${id}"]`)?.focus();
	}

	const ehExperimental = (op: Operacao) =>
		op.destrutiva ||
		(modulosConectados.includes('A') && serve(op.evidencias.A) && manifesto[op.id]?.nivel === 'experimental');

	function alternarMatriz() {
		if (area === 'matriz') {
			area = areaAnterior;
		} else {
			areaAnterior = area;
			area = 'matriz';
		}
	}

	// ---------- painel F1 (SPEC §5.1) ----------
	let dialogoF1 = $state<HTMLDialogElement>();
	let focoAntesDoF1: HTMLElement | null = null;

	const SEM_CONFIRMACAO = 'o caminho no legado ainda não foi confirmado (a confirmar)';

	/** Lista da SPEC 0.5 (linha do bloco 2). O estado atual vem de `evidencias`, não daqui. */
	const DESCARTADAS: { modulo: Modulo; ops: string[] }[] = [
		{
			modulo: 'A',
			ops: [
				'find_onu_by_sn',
				'authorize_onu',
				'reset_onu',
				'remove_service',
				'cancel_task',
				'profile_crud',
				'list_olts',
				'list_onus',
				'get_onu'
			]
		},
		{ modulo: 'D', ops: ['remove_service'] }
	];

	function estadoDaDescartada(nome: string, modulo: Modulo): string {
		const id = nome === 'profile_crud' ? 'create_profile/delete_profile/apply_profile' : nome;
		const glifo = operacoes.find((o) => o.id === id)?.evidencias[modulo];
		if (!glifo) return 'listada na SPEC 0.5 (estado atual só é lido dentro do app)';
		if (glifo === '—') return 'deixou de existir: nenhuma evidência no cliente (—)';
		if (modulo === 'A')
			return `revogado: a medição de 23/12/2026 (docs/DECISOES.md) reatribuiu a A, evidência ${glifo}`;
		return `o manifesto atual atribui a ${modulo}, evidência ${glifo}`;
	}

	let semCaminho = $derived(
		modulosConectados.flatMap((atual) =>
			operacoes
				.filter((op) => !serve(op.evidencias[atual]) && outrosModulos(op, atual).length)
				.map((op) => ({ op, atual }))
		)
	);
	const viraramExperimentais = $derived(Object.entries(manifesto).filter(([, c]) => c.nivel === 'experimental'));

	function abrirF1() {
		if (!dialogoF1 || dialogoF1.open) return;
		focoAntesDoF1 = document.activeElement instanceof HTMLElement ? document.activeElement : null;
		dialogoF1.showModal();
	}

	/** Abre sozinho só na primeira vez, e só dentro do app. */
	async function abrirF1NaPrimeiraVez() {
		if (!dentroDoTauri) return;
		try {
			const { load } = await import('@tauri-apps/plugin-store');
			const store = await load('ajuda.json', { autoSave: false, defaults: {} });
			if (await store.get<boolean>('f1_visto')) return;
			abrirF1();
			await store.set('f1_visto', true);
			await store.save();
		} catch (e) {
			registrar(`ajuda: não foi possível lembrar a primeira abertura (${motivoDe(e)})`, 'erro');
		}
	}

	type Tarefa = { hora: string; texto: string; tipo: 'ok' | 'erro' };
	let tarefas = $state<Tarefa[]>([]);
	let painelAberto = $state(true);

	function registrar(texto: string, tipo: 'ok' | 'erro' = 'ok') {
		const hora = new Date().toLocaleTimeString('pt-BR', {
			hour: '2-digit',
			minute: '2-digit',
			second: '2-digit'
		});
		tarefas = [{ hora, texto, tipo }, ...tarefas].slice(0, 20);
	}

	onMount(async () => {
		const { ponte: p, demo: ehDemo } = await ponteDaTela();
		ponte = p;
		demo = ehDemo;
		void abrirF1NaPrimeiraVez();
		// Só o cadastro (arquivo local): o AMS é consultado quando o operador escolhe o servidor.
		if (dentroDoTauri) {
			atualizarServidores().catch((e) => registrar(`servidores NM: ${motivoDe(e)}`, 'erro'));
		}
		modulos = (await listarModulos()) ?? [];
		operacoes = (await listarOperacoes()) ?? [];
		const manif = await manifestoCapacidades();
		manifesto =
			manif && manif.operacoes
				? Object.fromEntries(manif.operacoes.map((o) => [o.id, { nivel: o.nivel, evidencia: o.evidencia }]))
				: {};
		try {
			avisos = (await p.avisosFontes()) ?? [];
		} catch {
			avisos = [];
		}
		try {
			fontes = await p.fontes();
			if (fontes.length) {
				await abrirFonte(fontes[0]);
				// Abre o primeiro ramo até a PON: a tela inicial já mostra o que importa (quedas).
				const olts = oltas[fontes[0].id] ?? [];
				if (olts.length) {
					await abrirOlt(olts[0]);
					const lista = pons[chaveOlt(fontes[0].id, olts[0].id)] ?? [];
					if (lista.length) await abrirPon(lista[0]);
				}
			}
		} catch (e) {
			erro = String(e);
		} finally {
			carregando = false;
		}
	});

	/** Trocar de fonte descarta a seleção: PON, ONU, busca e alarmes da anterior não valem na nova. */
	function selecionarFonte(f: Fonte) {
		const trocou = fonteSel?.id !== f.id;
		fonteSel = f;
		if (!tiposDePerfil(f.modulo).includes(tipoPerfil)) tipoPerfil = tiposDePerfil(f.modulo)[0];
		if (!trocou) return;
		limparSelecao();
		if (area === 'alarmes') void carregarAlarmes();
	}

	function limparSelecao() {
		oltSel = null;
		ponSel = null;
		onuSel = null;
		oltDetalhe = null;
		massiva = null;
		busca = null;
		erroBusca = null;
		alarmes = [];
		alarmesModulo = undefined;
		perfis = null;
		perfilDetalhe = null;
		modoAutenticacao = null;
		pedidoOptica++;
		optica = null;
		pedidoOperacional++;
		operacional = null;
		pedidoDesempenho++;
		desempenho = null;
		previa = null;
		confirmacao = null;
		erroEscrita = null;
		editandoDesc = false;
		mostrandoAutorizar = false;
	}

	async function abrirFonte(f: Fonte) {
		selecionarFonte(f);
		aberto[f.id] = true;
		if (oltas[f.id]) return;
		try {
			oltas[f.id] = await ponte!.olts(f.id);
			registrar(`OLTs de ${f.rotulo}: ${oltas[f.id].length}`);
		} catch (e) {
			registrar(`falha ao listar OLTs: ${e}`, 'erro');
		}
	}

	/** Caminho físico completo de uma PON/ONU: `rack/subrack/slot/porta` (espelho AMS). */
	function caminhoPon(r: number, sr: number, s: number, p: number): string {
		return `${r}/${sr}/${s}/${p}`;
	}

	type NoSlot = { slot: number; pons: Pon[] };
	type NoSubrack = { subrack: number; slots: NoSlot[] };
	type NoRack = { rack: number; subracks: NoSubrack[] };

	/** Agrupa as PONs na hierarquia do AMS: NE > Rack > Subrack > Slot > PON. */
	function hierarquia(pons: Pon[]): NoRack[] {
		const porRack = new Map<number, Map<number, Map<number, Pon[]>>>();
		for (const p of pons) {
			if (!porRack.has(p.rack)) porRack.set(p.rack, new Map());
			const subracks = porRack.get(p.rack)!;
			if (!subracks.has(p.subrack)) subracks.set(p.subrack, new Map());
			const slots = subracks.get(p.subrack)!;
			if (!slots.has(p.slot)) slots.set(p.slot, []);
			slots.get(p.slot)!.push(p);
		}
		return [...porRack.entries()].map(([rack, subracks]) => ({
			rack,
			subracks: [...subracks.entries()].map(([subrack, slots]) => ({
				subrack,
				slots: [...slots.entries()].map(([slot, pons]) => ({ slot, pons }))
			}))
		}));
	}

	async function abrirOlt(o: Olt) {
		oltSel = o;
		const fonte = fonteSel!.id;
		const chave = chaveOlt(fonte, o.id);
		aberto[chave] = true;
		ponSel = null;
		onuSel = null;
		massiva = null;
		oltDetalhe = null;
		// `get_olt_info` é operação canônica própria: não lemos campo extra direto do mock.
		ponte!
			.detalheOlt(fonte, o.id)
			.then((d: OltDetalhe) => {
				// Resposta atrasada de outra OLT não pode aparecer sob esta.
				if (oltSel?.id === d.id && fonteSel?.id === fonte) oltDetalhe = d;
			})
			.catch((e: unknown) => registrar(`detalhe da OLT ${o.id}: ${e}`, 'erro'));
		if (pons[chave]) return;
		try {
			pons[chave] = await ponte!.pons(fonte, o.id);
			registrar(`${o.id}: ${pons[chave].length} PON(s)`);
		} catch (e) {
			registrar(`falha ao listar PONs: ${e}`, 'erro');
		}
	}

	async function abrirPon(p: Pon, olt?: Olt) {
		if (olt) oltSel = olt;
		ponSel = p;
		onuSel = null;
		filtroPon = 'todas';
		area = 'inventario';
		const fonte = fonteSel!.id;
		const chave = chavePon(fonte, p);
		if (!onus[chave]) {
			try {
				const pagina = await ponte!.onus(fonte, p.olt, {
					rack: p.rack,
					subrack: p.subrack,
					slot: p.slot,
					porta: p.porta
				});
				onus[chave] = pagina.itens;
			} catch (e) {
				registrar(`falha ao listar ONUs: ${e}`, 'erro');
			}
		}
		// NE ao vivo: a análise de massiva saiu da v1 (o NE não informa hora de queda).
		if (!aoVivo) await analisar();
	}

	async function analisar() {
		if (!ponte || !fonteSel || !ponSel) return;
		if (fonteSel.ao_vivo) return;
		analisando = true;
		try {
			massiva = await ponte.massiva(fonteSel.id, ponSel.olt, {
				rack: ponSel.rack,
				subrack: ponSel.subrack,
				slot: ponSel.slot,
				porta: ponSel.porta
			}, janela);
			registrar(
				`PON ${ponSel.rotulo}: ${massiva.com_hora} queda(s) em ${massiva.clusters.length} janela(s) de ${janela} min`,
				massiva.maior_cluster > 1 ? 'ok' : 'ok'
			);
		} catch (e) {
			registrar(`análise falhou: ${e}`, 'erro');
			massiva = null;
		} finally {
			analisando = false;
		}
	}

	function verOnu(o: Onu) {
		onuSel = o;
		area = 'inventario';
		vista = 'fonte';
		void lerOptica();
		void lerOperacional();
		void lerDesempenho();
	}

	/**
	 * Abre o cliente a partir de uma linha de queda. Usa `get_onu` (operação canônica) em vez de
	 * procurar na lista carregada: a ONU pode estar fora da página que a tela tem em mãos.
	 */
	async function verOnuPorId(id: string) {
		if (!ponte || !fonteSel) return;
		area = 'inventario';
		try {
			onuSel = await ponte.detalheOnu(fonteSel.id, id);
			void lerOptica();
			void lerOperacional();
			void lerDesempenho();
		} catch (e) {
			registrar(`abrir ONU ${id}: ${e}`, 'erro');
		}
	}

	async function procurar() {
		// `buscando`: Enter repetido não pode abrir uma segunda volta pelas OLTs em paralelo (R1).
		if (!ponte || buscando || buscaIndisponivel || !termo.trim()) return;
		erroBusca = null;
		busca = null;
		buscando = true;
		try {
			const r = await ponte.buscarGeral(criterio, termo, {
				servidor: ams.sel,
				ne: ams.olt?.ne_id ?? null,
				fonte: fonteSel?.id ?? null
			});
			busca = r;
			const onde = r.itens.length ? ` em ${r.itens[0].local.canal} · ${r.itens[0].olt}` : '';
			const fora = r.nao_consultadas.length;
			registrar(
				`busca por ${r.criterio}: ${r.itens.length} resultado(s)${onde}${fora ? `; ${fora} não consultada(s)` : ''}`
			);
		} catch (e) {
			erroBusca = motivoDaBusca(e);
			registrar(`busca por ${criterio}: ${erroBusca}`, 'erro');
		} finally {
			buscando = false;
			if (ams.sel) await atualizarEstado();
		}
	}

	const motivoDaBusca = (e: unknown) => String(e).replace(/^Error:\s*/, '');

	/** Abre o resultado onde ele foi achado: no painel do AMS ou na fonte NE. */
	function abrirResultado(r: ResultadoBusca) {
		const achado = busca;
		if (r.ont) {
			if (r.local.id !== ams.sel) return registrar('o servidor NM mudou desde a busca: busque de novo', 'erro');
			mostrarServidor();
			if (r.ont.ne_id !== null) oltAmsAberta = r.ont.ne_id;
			void abrirOntDaBusca(r.ont);
			return;
		}
		if (!r.onu) return;
		const f = fontes.find((x) => x.id === r.local.id);
		// Sem a fonte certa não se abre: a ficha seria lida de outra OLT.
		if (!f) return registrar(`fonte ${r.local.rotulo} não está mais na árvore`, 'erro');
		area = 'inventario';
		void abrirFonte(f); // seleciona já (o que limpa a busca) e depois lê as OLTs da árvore
		busca = achado;
		verOnu(r.onu);
	}
	async function carregarAlarmes() {
		area = 'alarmes';
		if (!ponte || !fonteSel || alarmes.length) return;
		try {
			const { id, modulo } = fonteSel;
			const itens = await ponte.alarmes(id);
			if (fonteSel?.id !== id) return;
			alarmes = itens;
			alarmesModulo = modulo;
			registrar(`alarmes ativos: ${alarmes.length}`);
		} catch (e) {
			registrar(`falha ao listar alarmes: ${e}`, 'erro');
		}
	}

	function exportarCsv() {
		if (!massiva) return;
		const total = massiva.clusters.reduce((n, c) => n + c.tamanho, 0);
		const blob = new Blob([csvDasQuedas(massiva.clusters)], { type: 'text/csv;charset=utf-8' });
		const url = URL.createObjectURL(blob);
		const a = document.createElement('a');
		a.href = url;
		a.download = `massiva-pon-${ponSel?.rotulo.replaceAll('/', '-')}.csv`;
		a.click();
		URL.revokeObjectURL(url);
		registrar(`CSV exportado: ${total} ONU(s)`);
	}

	let maiorIndice = $derived(
		massiva ? massiva.clusters.reduce((m, c, i) => (c.tamanho > massiva!.clusters[m].tamanho ? i : m), 0) : -1
	);

	async function pedirPrevia(tipo: 'reset' | 'descricao') {
		if (!ponte || !onuSel) return;
		erroEscrita = null;
		confirmacao = null;
		try {
			previa = await ponte.previaEscrita({
				tipo,
				olt: onuSel.olt,
				rack: onuSel.rack,
				subrack: onuSel.subrack,
				slot: onuSel.slot,
				porta: onuSel.porta,
				onu: onuSel.id,
				sn: onuSel.sn,
				nome: onuSel.nome,
				atual: onuSel.descricao,
				novo: tipo === 'descricao' ? novoTexto : ''
			});
			registrar(`prévia de ${tipo}: ${previa.resumo}`);
		} catch (e) {
			erroEscrita = String(e).replace(/^Error:\s*/, '');
			registrar(`prévia recusada: ${erroEscrita}`, 'erro');
		}
	}

	/**
	 * Autorizar ONU: `authorize_onu` (§1.3) — escrita, portanto prévia obrigatória.
	 * O SN é normalizado aqui (maiúsculas, sem separador) porque o NE compara assim e o operador
	 * digita de tudo; normalizar depois da prévia mostraria um resumo que não é o que vai ser enviado.
	 */
	async function pedirPreviaAutorizacao() {
		if (!ponte || !ponSel) return;
		erroEscrita = null;
		confirmacao = null;
		try {
			previa = await ponte.previaEscrita({
				tipo: 'autorizar',
				olt: ponSel.olt,
				rack: ponSel.rack,
				subrack: ponSel.subrack,
				slot: ponSel.slot,
				porta: ponSel.porta,
				onu: '',
				sn: formAut.sn.trim().toUpperCase(),
				nome: '',
				atual: '',
				novo: '',
				modo: formAut.modo,
				perfil: formAut.perfil.trim() || undefined
			});
			registrar(`prévia de autorização: ${previa.resumo}`);
		} catch (e) {
			erroEscrita = String(e).replace(/^Error:\s*/, '');
			registrar(`prévia recusada: ${erroEscrita}`, 'erro');
		}
	}

	/** Desautorizar ONU: `deauthorize_onu` (§1.3) — destrutiva, mesma trava. */
	async function pedirPreviaDesautorizacao() {
		if (!ponte || !onuSel) return;
		erroEscrita = null;
		confirmacao = null;
		try {
			previa = await ponte.previaEscrita({
				tipo: 'desautorizar',
				olt: onuSel.olt,
				rack: onuSel.rack,
				subrack: onuSel.subrack,
				slot: onuSel.slot,
				porta: onuSel.porta,
				onu: onuSel.id,
				sn: onuSel.sn,
				nome: onuSel.nome,
				atual: '',
				novo: ''
			});
			registrar(`prévia de desautorização: ${previa.resumo}`);
		} catch (e) {
			erroEscrita = String(e).replace(/^Error:\s*/, '');
			registrar(`prévia recusada: ${erroEscrita}`, 'erro');
		}
	}

	async function confirmarEscrita() {
		if (!ponte || !previa) return;
		try {
			confirmacao = await ponte.confirmarEscrita(previa.token);
			registrar(`${confirmacao.operacao}: ${confirmacao.mensagem}`, confirmacao.ok ? 'ok' : 'erro');
			previa = null;
			editandoDesc = false;
			mostrandoAutorizar = false;
			formAut = { sn: '', modo: 'sn', perfil: '' };
			await carregarAuditoria();
		} catch (e) {
			erroEscrita = String(e).replace(/^Error:\s*/, '');
			previa = null;
			registrar(`confirmação recusada: ${erroEscrita}`, 'erro');
			await carregarAuditoria();
		}
	}

	async function carregarAuditoria() {
		if (!ponte) return;
		try {
			auditoria = await ponte.auditoria(50);
		} catch {
			/* a auditoria não pode derrubar a tela */
		}
	}

	/** Cadastra e conecta uma fonte ao vivo. O login acontece no núcleo; aqui só se mostra o erro. */
	async function conectarFonteAoVivo() {
		if (!ponte) return;
		erroFonte = null;
		salvandoFonte = true;
		try {
			const f = await ponte.adicionarFonteAoVivo({
				id: formFonte.id.trim(),
				rotulo: formFonte.rotulo.trim(),
				host: formFonte.host.trim(),
				olt_id: formFonte.olt_id.trim(),
				olt_modelo: formFonte.olt_modelo.trim() || undefined,
				cli_usuario: formFonte.cli_usuario.trim(),
				cli_senha: formFonte.cli_senha,
				tl1_usuario: formFonte.tl1_usuario.trim() || undefined,
				tl1_senha: formFonte.tl1_senha || undefined
			});
			const editada = editandoFonte !== null;
			fecharFormFonte();
			vista = 'fonte';
			fontes = await ponte.fontes();
			registrar(`fonte ao vivo '${f.rotulo}' ${editada ? 'regravada e ' : ''}conectada (${f.protocolo})`);
			// Id repetido substitui o cadastro: o que foi lido pela sessão anterior não vale mais.
			esquecerLeituras(f.id);
			avisos = avisos.filter((a) => !a.startsWith(`fonte '${f.id}' `));
			await abrirFonte(f);
		} catch (e) {
			erroFonte = String(e).replace(/^Error:\s*/, '');
			registrar(`cadastro de fonte recusado: ${erroFonte}`, 'erro');
		} finally {
			salvandoFonte = false;
		}
	}

	function fecharFormFonte() {
		formFonte = {
			id: '',
			rotulo: '',
			host: '',
			olt_id: '',
			olt_modelo: '7360 ISAM FX-8',
			cli_usuario: '',
			cli_senha: '',
			tl1_usuario: '',
			tl1_senha: ''
		};
		editandoFonte = null;
		erroFonte = null;
		mostrandoFonte = false;
	}

	/** Reabre o formulário com o cadastro salvo; as senhas ficam vazias (não saem do cofre). */
	async function editarFonte(id: string) {
		if (!ponte || salvandoFonte) return;
		remocaoFonte = null;
		try {
			const c = await ponte.configFonteAoVivo(id);
			erroFonte = null;
			formFonte = {
				id: c.id,
				rotulo: c.rotulo,
				host: c.host,
				olt_id: c.olt_id,
				olt_modelo: c.olt_modelo,
				cli_usuario: c.cli_usuario,
				cli_senha: '',
				tl1_usuario: c.tl1_usuario ?? '',
				tl1_senha: ''
			};
			editandoFonte = c.id;
			mostrandoFonte = true;
			await tick();
			// O foco também rola a árvore até o formulário.
			campoSenhaCli?.focus();
		} catch (e) {
			registrar(`editar '${id}': ${motivoDe(e)}`, 'erro');
		}
	}

	/** Joga fora o que a tela leu de uma fonte (removida ou recadastrada). */
	function esquecerLeituras(id: string) {
		const prefixo = chaveOlt(id, '');
		for (const cache of [pons, onus, aberto]) {
			for (const k of Object.keys(cache)) if (k.startsWith(prefixo)) delete cache[k];
		}
		delete oltas[id];
		delete conexoes[id];
		delete exportacoes[id];
		if (fonteSel?.id === id) limparSelecao();
		else {
			busca = null;
			erroBusca = null;
		}
	}

	/** Apaga cadastro e senha. Só mexe na tela depois que o núcleo confirmar. */
	async function removerFonte(id: string) {
		if (!ponte || remocaoFonte?.enviando) return;
		remocaoFonte = { id, enviando: true };
		try {
			await ponte.removerFonteAoVivo(id);
		} catch (e) {
			remocaoFonte = { id, enviando: false, erro: motivoDe(e) };
			registrar(`remover '${id}': ${motivoDe(e)}`, 'erro');
			return;
		}
		remocaoFonte = null;
		if (editandoFonte === id) fecharFormFonte();
		esquecerLeituras(id);
		delete aberto[id];
		if (fonteSel?.id === id) fonteSel = null;
		fontes = fontes.filter((f) => f.id !== id);
		avisos = avisos.filter((a) => !a.startsWith(`fonte '${id}' `));
		registrar(`fonte '${id}' removida (cadastro e senha do cofre)`);
	}

	function servidorRemovido(id: string) {
		avisos = avisos.filter((a) => !a.startsWith(`fonte AMS '${id}' `));
		vista = 'fonte';
		registrar(`servidor AMS '${id}' removido (cadastro e senha do cofre)`);
	}

	/** Reconecta fonte ao vivo sem sessão (login falhou no start ou a sessão caiu). */
	async function reconectarFonte(id: string) {
		if (!ponte) return;
		try {
			const f = await ponte.reconectarFonteAoVivo(id);
			// cache da fonte cai junto: sessão nova pode ver inventário diferente
			const reabrir = fonteSel?.id === id;
			esquecerLeituras(id);
			fontes = await ponte.fontes();
			if (reabrir) await abrirFonte(f);
			registrar(`fonte '${f.rotulo}' reconectada`);
		} catch (e) {
			fontes = await ponte.fontes();
			registrar(`reconectar '${id}': ${String(e).replace(/^Error:\s*/, '')}`, 'erro');
		}
	}

	/** Relê a PON no NE ao vivo (o cache da tela pode estar velho). */
	async function recarregarPon() {
		if (!ponte || !ponSel || !fonteSel) return;
		delete onus[chavePon(fonteSel.id, ponSel)];
		onus = { ...onus };
		await abrirPon(ponSel);
	}

	function atalhos(e: KeyboardEvent) {
		// `!altKey`: AltGr chega como Ctrl+Alt.
		if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'k') {
			e.preventDefault();
			if (e.repeat) return;
			dialogoF1?.close();
			// Com o formulário de servidor aberto, não empilha por cima.
			if (!document.querySelector('dialog[open]:not(.paleta, .f1-painel)')) paleta?.alternar();
			return;
		}
		if (e.key === 'F1') {
			e.preventDefault();
			paleta?.fechar();
			abrirF1();
			return;
		}
		if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 'c') {
			e.preventDefault();
			if (e.repeat) return;
			dialogoF1?.close();
			paleta?.fechar();
			alternarMatriz();
			return;
		}
		// Com um <dialog> aberto (F1 ou servidor), o Esc é dele (fecha sozinho) e não limpa a busca.
		if (e.key === 'Escape' && !document.querySelector('dialog[open]')) {
			busca = null;
			erroBusca = null;
			termo = '';
		}
	}
</script>

<svelte:window onkeydown={atalhos} />

{#snippet origem(modulo: string | undefined, operacao?: string)}
	{#if modulo}
		{@const texto = textoBadge(modulo, operacao)}
		{#if texto}
			<span class="badge">{texto}</span>
		{:else if operacao}
			<span class="meta">{caminhoAlternativo(operacao, modulo)}</span>
		{/if}
	{/if}
{/snippet}

<div class="app">
	{#if demo}
		<div class="faixa-demo" role="status">
			modo demonstração — a UI está fora do app (navegador). Os números abaixo são de exemplo.
		</div>
	{/if}

	<header class="topo">
		<span class="titulo">Suíte GPON/FTTH</span>

		<form class="find" onsubmit={(e) => (e.preventDefault(), procurar())}>
			<label class="oculto" for="find-criterio">Critério de busca</label>
			<select id="find-criterio" bind:value={criterio}>
				<option value="sn">SN</option>
				<option value="alias">ALIAS</option>
				<option value="vlan">VLAN</option>
			</select>
			<label class="oculto" for="find-termo">Valor</label>
			<input
				id="find-termo"
				data-op="find_onu_by_sn"
				bind:value={termo}
				placeholder={dicaBusca}
				autocomplete="off"
				disabled={buscaIndisponivel}
			/>
			<button
				type="submit"
				disabled={!termo.trim() || buscaIndisponivel || buscando}
				title={buscaIndisponivel ? dicaBusca : undefined}>buscar</button
			>
		</form>

		<div class="modulos" aria-label="Origem dos comandos">
			{#each ['A', 'B', 'C', 'D'] as m}
				{@const rotulos = fontes.filter((f) => f.conectada && f.modulo === m).map((f) => f.rotulo)}
				{@const ativo = rotulos.length > 0 || (m === 'A' && !!servidorNm?.conectada)}
				<span class="modulo" class:ativo title={rotulos.join(', ') || (ativo ? 'servidor AMS' : 'sem fonte conectada')}>
					{m}
				</span>
			{/each}
		</div>

		<div class="servidor-nm" data-sem-modulo="cadastro local de servidores">
			<select
				aria-label="Servidor NM de consulta"
				value={ams.sel ?? ''}
				onchange={(e) => escolherServidor(e.currentTarget.value)}
				disabled={!ams.servidores.length}
			>
				<option value="" disabled>{ams.servidores.length ? 'servidor NM…' : 'nenhum servidor'}</option>
				{#each ams.servidores as s (s.id)}
					<option value={s.id}>{s.rotulo} · {s.host}</option>
				{/each}
			</select>
			<button data-op="set_source_credentials" onclick={() => dialogoServidor?.abrir()}>+ Servidor</button>
		</div>

		<button class="tema" onclick={() => paleta?.alternar()} title="paleta de comandos">Ctrl+K</button>
		<button class="tema" onclick={alternarTema} aria-label="Alternar tema claro/escuro">
			{tema() === 'claro' ? 'escuro' : 'claro'}
		</button>
	</header>

	{#if erro}
		<div class="erro" role="alert">núcleo indisponível: {erro}</div>
	{/if}
	{#if avisos.length}
		<div class="erro" role="status" data-sem-modulo="avisos de partida do próprio app">
			{#each avisos as a (a)}
				{@const alvo = servidorDoAviso(a, ams.servidores)}
				<div>
					{a}
					{#if alvo}
						<button onclick={() => dialogoServidor?.abrir(alvo)}>Credenciais</button>
					{/if}
				</div>
			{/each}
		</div>
	{/if}

	<div class="corpo">
		<aside class="lateral">
			<nav class="areas" aria-label="Áreas">
				<button class:ativo={area === 'inventario'} onclick={() => (area = 'inventario')}>Inventário</button>
				<button class:ativo={area === 'alarmes'} onclick={carregarAlarmes}>Alarmes</button>
				<button class:ativo={area === 'perfis'} onclick={() => (area = 'perfis')}>Perfis</button>
				<button class:ativo={area === 'matriz'} onclick={() => (area = 'matriz')} title="Ctrl+Shift+C">Matriz</button>
				<button
					class:ativo={area === 'auditoria'}
					onclick={() => {
						area = 'auditoria';
						carregarAuditoria();
					}}>Auditoria</button
				>
				<button class="ajuda" onclick={abrirF1} title="F1">Ajuda &gt; O que mudou</button>
			</nav>

			<div class="arvore-caixa">
				<span class="nav-rotulo">inventário</span>
				{#if carregando}
					<p class="vazio">carregando…</p>
				{:else if !fontes.length && !servidorNm}
					<p class="vazio">nenhuma fonte configurada</p>
				{/if}

				{#if servidorNm}
					<ul class="arvore">
						<li data-resultado="árvore do servidor AMS">
							<button class="no n1" class:sel={vista === 'ams' && !ams.olt} onclick={mostrarServidor}>
								<span class="seta">▾</span>
								<span class="rotulo">{servidorNm.rotulo}</span>
								<span class="meta">AMS{servidorNm.conectada ? '' : ' · sem sessão'}</span>
							</button>
							<div class="acoes-fonte">{@render origem('A')}</div>
							<ul>
								{#each oltsFiltradas() as o (o.ne_id)}
									{@const aberta = oltAmsAberta === o.ne_id}
									<li>
										<button
											class="no n2"
											class:sel={vista === 'ams' && ams.olt?.ne_id === o.ne_id}
											aria-expanded={aberta}
											onclick={() => clicarOltAms(o)}
										>
											<span class="seta">{aberta ? '▾' : '▸'}</span>
											<span class="rotulo">{o.nome}</span>
											<span class="meta">neId {o.ne_id}</span>
										</button>
										{#if aberta && ams.olt?.ne_id === o.ne_id}
											{#if !listaAms && onusAms.lendo}
												<p class="nota">lendo as ONUs no AMS… ~2 s</p>
											{:else if !listaAms && onusAms.erro}
												<p class="nota falha-linha">{onusAms.erro}</p>
											{:else if arvoreAms}
												<ul>
													{#each arvoreAms.raizes as r (r.rack)}
														<li>
															<button class="no n3"
																><span class="seta">▾</span><span class="rotulo">Rack {r.rack}</span></button
															>
															<ul>
																{#each r.subracks as sr (sr.subrack)}
																	<li>
																		<button class="no n4"
																			><span class="seta">▾</span><span class="rotulo"
																				>Subrack {sr.subrack}</span
																			></button
																		>
																		<ul>
																			{#each sr.slots as sl (sl.slot)}
																				<li>
																					<button class="no n5"
																						><span class="seta">▾</span><span class="rotulo"
																							>Slot {sl.slot}</span
																						></button
																					>
																					<ul>
																						{#each sl.pons as p (p.pon)}
																							<li>
																								<button
																									class="no n6"
																									class:sel={ponAmsAberta(sl.slot, p.pon)}
																									onclick={() => abrirPonAms(sl.slot, p.pon)}
																								>
																									<span class="seta">·</span>
																									<span class="rotulo">PON {p.pon}</span>
																									<span class="meta"
																										>{p.estado === 'com_onus'
																											? `${p.onus.length} ONU`
																											: p.estado === 'sem_onu'
																												? 'sem ONU'
																												: 'não carregada'}</span
																									>
																								</button>
																								{#if ponAmsAberta(sl.slot, p.pon)}
																									<ul>
																										{#each p.onus.slice(0, 8) as u (u.indice)}
																											<li>
																												<button
																													class="no n7"
																													class:sel={ams.ont?.moid !== null &&
																														ams.ont?.moid === u.moid}
																													onclick={() => selecionarOnt(u)}
																												>
																													<span class="seta">·</span>
																													<span class="rotulo"
																														>{u.alias1 || u.serial || `ONT ${u.ont ?? '?'}`}</span
																													>
																													<span class="meta"
																														>{u.ont === null ? '—' : `ONT ${u.ont}`}</span
																													>
																												</button>
																											</li>
																										{/each}
																										{#if p.onus.length > 8}
																											<li class="mais">
																												+{p.onus.length - 8} ONU(s) na tabela
																											</li>
																										{/if}
																									</ul>
																								{/if}
																							</li>
																						{/each}
																					</ul>
																				</li>
																			{/each}
																		</ul>
																	</li>
																{/each}
															</ul>
														</li>
													{/each}
													{#if arvoreAms.semPosicao.length}
														<li>
															<button
																class="no n6"
																class:sel={ams.pon === 'sem'}
																onclick={abrirSemPosicaoAms}
															>
																<span class="seta">·</span>
																<span class="rotulo">sem LT/PON</span>
																<span class="meta">{arvoreAms.semPosicao.length} ONU</span>
															</button>
														</li>
													{/if}
												</ul>
											{/if}
										{/if}
									</li>
								{/each}
							</ul>
						</li>
					</ul>
				{/if}

				<ul class="arvore" data-sem-modulo="cadastro local de fontes (cada fonte abre a sua região)">
					{#each fontes as f (f.id)}
						<li data-resultado="árvore da fonte">
							<button
								class="no n1"
								class:sel={vista === 'fonte' && fonteSel?.id === f.id}
								onclick={() => {
									vista = 'fonte';
									abrirFonte(f);
								}}
								aria-expanded={!!aberto[f.id]}
							>
								<span class="seta">{aberto[f.id] ? '▾' : '▸'}</span>
								<span class="rotulo">{f.rotulo}</span>
								<span class="meta"
									>{f.perfil}{f.ao_vivo ? ' · ao vivo' : ''}{f.ao_vivo && !f.conectada
										? ' · sem sessão'
										: ''}</span
								>
							</button>
							{#if f.ao_vivo && !f.conectada}
								<button
									class="link"
									onclick={() => reconectarFonte(f.id)}
									title={f.motivo ?? 'sessão não aberta'}>reconectar</button
								>
							{/if}
							<div class="acoes-fonte">{@render origem(f.modulo)}</div>
							<div class="acoes-fonte">
								<button
									class="link"
									data-op={fonteSel?.id === f.id ? 'test_connectivity' : undefined}
									onclick={() => testarConexao(f.id)}
									disabled={conexoes[f.id]?.testando}
								>
									{conexoes[f.id]?.testando ? 'testando…' : 'testar conexão'}
								</button>
								<button
									class="link"
									data-op={fonteSel?.id === f.id ? 'export_inventory' : undefined}
									onclick={() => exportarInventario(f.id)}
									disabled={exportacoes[f.id]?.exportando}
								>
									{exportacoes[f.id]?.exportando ? 'exportando…' : 'exportar inventário'}
								</button>
								{#if f.ao_vivo}
									<button class="link" onclick={() => editarFonte(f.id)} disabled={salvandoFonte}>
										editar
									</button>
									<button
										class="link"
										onclick={() => (remocaoFonte = { id: f.id, enviando: false })}
										disabled={salvandoFonte || remocaoFonte?.enviando}>remover</button
									>
								{/if}
							</div>
							{#if remocaoFonte?.id === f.id}
								<div class="retorno" role="alertdialog" aria-label="Confirmar remoção da fonte">
									<p>
										remover “{f.rotulo}”? Apaga o cadastro <b>e</b> as senhas (CLI e TL1) do cofre
										do Windows. Não dá para desfazer.
									</p>
									<div class="acoes">
										<button
											class="perigo"
											disabled={remocaoFonte.enviando}
											onclick={() => removerFonte(f.id)}
										>
											{remocaoFonte.enviando ? 'removendo…' : 'remover cadastro e senha'}
										</button>
										<button disabled={remocaoFonte.enviando} onclick={() => (remocaoFonte = null)}>
											cancelar
										</button>
									</div>
									{#if remocaoFonte.erro}
										<div class="falha" role="alert">{remocaoFonte.erro}</div>
									{/if}
								</div>
							{/if}
							{#if conexoes[f.id] && !conexoes[f.id].testando}
								{@const c = conexoes[f.id]}
								<div class="retorno" role="status">
									<strong>{f.modulo === 'A' ? 'conexão com o servidor AMS' : 'conexão com o servidor'}</strong>
									{#if c.dto}
										<div>servidor alcançado: {c.dto.alcancou_servidor ? 'sim' : 'não'}</div>
										<div>
											latência: {c.dto.latencia_ms === null ? 'não informada' : `${c.dto.latencia_ms} ms`}
										</div>
										<div>{c.dto.mensagem}</div>
										<div class="meta">{c.dto.ressalva}</div>
										{@render origem(c.dto.modulo, 'test_connectivity')}
									{:else}
										<div class="falha">{c.erro}</div>
									{/if}
								</div>
							{/if}
							{#if exportacoes[f.id] && !exportacoes[f.id].exportando}
								{@const x = exportacoes[f.id]}
								<div class="retorno" role="status">
									<strong>inventário</strong>
									{#if x.dto}
										<div class="mono">{x.dto.caminho}</div>
										<div>{x.dto.linhas} linha(s)</div>
										<div class="mono">sha256: {x.dto.sha256}</div>
										{#if x.dto.aviso}<div class="aviso-linha">{x.dto.aviso}</div>{/if}
										{@render origem(x.dto.modulo, 'export_inventory')}
									{:else}
										<div class="falha">{x.erro}</div>
									{/if}
								</div>
							{/if}
							{#if aberto[f.id]}
								<ul>
									{#each oltas[f.id] ?? [] as o (o.id)}
										<li>
											<button
												class="no n2"
												class:sel={vista === 'fonte' && fonteSel?.id === f.id && oltSel?.id === o.id}
												onclick={() => {
													vista = 'fonte';
													selecionarFonte(f);
													abrirOlt(o);
												}}
												aria-expanded={!!aberto[chaveOlt(f.id, o.id)]}
											>
												<span class="seta">{aberto[chaveOlt(f.id, o.id)] ? '▾' : '▸'}</span>
												<span class="rotulo">{o.modelo}</span>
												<span class="meta">{o.ip}</span>
											</button>
											{#if aberto[chaveOlt(f.id, o.id)]}
												<ul>
													{#each hierarquia(pons[chaveOlt(f.id, o.id)] ?? []) as r (r.rack)}
														<li>
															<button class="no n3"><span class="seta">▾</span><span class="rotulo">Rack {r.rack}</span></button>
															<ul>
																{#each r.subracks as sr (sr.subrack)}
																	<li>
																		<button class="no n4"><span class="seta">▾</span><span class="rotulo">Subrack {sr.subrack}</span></button>
																		<ul>
																			{#each sr.slots as sl (sl.slot)}
																				<li>
																					<button class="no n5"><span class="seta">▾</span><span class="rotulo">Slot {sl.slot}</span></button>
																					<ul>
																						{#each sl.pons as p (p.rotulo)}
																							<li>
																								<button
																									class="no n6"
																									class:sel={fonteSel?.id === f.id && ponSel?.rotulo === p.rotulo && ponSel?.olt === p.olt}
																									onclick={() => {
																										vista = 'fonte';
																										selecionarFonte(f);
																										abrirPon(p, o);
																									}}
																								>
																									<span class="seta">·</span>
																									<span class="rotulo">PON {p.rotulo}</span>
																									{#if !f.ao_vivo}<span class="meta">{p.onus} ONU</span>{/if}
																								</button>
																								{#if fonteSel?.id === f.id && ponSel?.rotulo === p.rotulo && ponSel?.olt === p.olt}
																									<ul>
																										{#each onusDaPon.slice(0, 8) as u (u.id)}
																											<li>
																												<button class="no n7" class:sel={onuSel?.id === u.id} onclick={() => verOnu(u)}>
																													<span class="seta">·</span>
																													<span class="rotulo">{u.nome || u.sn}</span>
																													<span class="meta">{u.estado}</span>
																												</button>
																											</li>
																										{/each}
																										{#if onusDaPon.length > 8}
																											<li class="mais">+{onusDaPon.length - 8} ONU(s) na tabela</li>
																										{/if}
																									</ul>
																								{/if}
																							</li>
																						{/each}
																					</ul>
																				</li>
																			{/each}
																		</ul>
																	</li>
																{/each}
															</ul>
														</li>
													{/each}
												</ul>
											{/if}
										</li>
									{/each}
								</ul>
							{/if}
						</li>
					{/each}
				</ul>
				{#if !demo}
					<div class="fonte-nova">
						<button
							class="link"
							disabled={salvandoFonte}
							onclick={() => (mostrandoFonte ? fecharFormFonte() : (mostrandoFonte = true))}
						>
							{mostrandoFonte ? 'cancelar' : '＋ fonte ao vivo (Nokia)'}
						</button>
						{#if mostrandoFonte}
							<form class="form-fonte" onsubmit={(e) => (e.preventDefault(), conectarFonteAoVivo())}>
								{#if editandoFonte}
									<p class="nota">
										editando “{editandoFonte}” (mesmo id). <b>Digite as senhas de novo</b> para
										regravar: elas não são exibidas. Apagar o usuário TL1 remove o TL1.
									</p>
								{/if}
								<input
									bind:value={formFonte.id}
									placeholder="id (ex.: olt-1)"
									aria-label="id"
									class="mono"
									readonly={editandoFonte !== null}
								/>
								<input bind:value={formFonte.rotulo} placeholder="rótulo" />
								<input bind:value={formFonte.host} placeholder="host / IP" class="mono" />
								<input bind:value={formFonte.olt_id} placeholder="id da OLT" class="mono" />
								<input bind:value={formFonte.olt_modelo} placeholder="modelo" />
								<input bind:value={formFonte.cli_usuario} placeholder="usuário CLI (telnet 23)" />
								<input
									bind:this={campoSenhaCli}
									bind:value={formFonte.cli_senha}
									placeholder="senha CLI"
									type="password"
									autocomplete="off"
								/>
								<input bind:value={formFonte.tl1_usuario} placeholder="usuário TL1 (1023, opcional)" />
								<input
									bind:value={formFonte.tl1_senha}
									placeholder="senha TL1 (opcional)"
									type="password"
									autocomplete="off"
								/>
								{#if erroFonte}<p class="erro-linha" role="alert">{erroFonte}</p>{/if}
								<button
									type="submit"
									disabled={salvandoFonte ||
										!formFonte.id.trim() ||
										!formFonte.host.trim() ||
										!formFonte.cli_usuario.trim() ||
										!formFonte.cli_senha ||
										!formFonte.olt_id.trim()}
								>
									{salvandoFonte ? 'conectando…' : editandoFonte ? 'regravar e conectar' : 'conectar e listar'}
								</button>
								<p class="nota">
									o login é feito uma vez — cada login CLI gera alarme no AMS. A senha vai para o
									cofre do Windows, nunca para arquivo. Sem senha TL1, “detalhe da ONU” e
									“alarmes” ficam indisponíveis nesta fonte.
								</p>
							</form>
						{/if}
					</div>
				{/if}
			</div>
		</aside>

		<main class="conteudo">
			<!--
				Diálogo de escrita em um só lugar: a mesma trava (prévia → token → confirmação) serve
				para autorizar na PON, desautorizar/reiniciar/renomear na ONU. Duplicar o bloco faria
				as duas telas divergirem na primeira mudança.
			-->
			{#snippet dialogoEscrita()}
				{#if erroEscrita}
					<p class="erro-linha" role="alert">{erroEscrita}</p>
				{/if}

				{#if previa}
					<div class="dialogo" role="dialog" aria-label="Confirmação de escrita">
						<p class="resumo-acao">{previa.resumo}</p>
						<p class="meta">
							prévia {previa.token_curto} · vale {previa.validade_s}s · nada foi enviado ao NE ainda
						</p>
						<div class="acoes">
							<button class="perigo" onclick={confirmarEscrita}>confirmar</button>
							<button onclick={() => (previa = null)}>cancelar</button>
						</div>
					</div>
				{/if}

				{#if confirmacao}
					<section class="resultado-escrita" class:falhou={!confirmacao.ok}>
						<strong>{confirmacao.ok ? 'executado' : 'não executado'}</strong>
						<span>{confirmacao.mensagem}</span>
						{#if confirmacao.id_operacao}<span class="meta">id {confirmacao.id_operacao}</span>{/if}
						{#if confirmacao.aviso_auditoria}<span class="meta">{confirmacao.aviso_auditoria}</span>{/if}
					</section>
				{/if}
			{/snippet}

			{#if busca || erroBusca || buscando}
				<section class="busca-caixa" data-resultado="busca">
					<header class="linha">
						<strong>busca por {busca?.criterio ?? criterio}</strong>
						{@render origem(busca?.modulo, busca?.criterio === 'sn' ? 'find_onu_by_sn' : undefined)}
						<button class="link" onclick={() => ((busca = null), (erroBusca = null))}>fechar</button>
					</header>
					{#if buscando}
						<p class="vazio">consultando…</p>
					{:else if erroBusca}
						<p class="erro-linha">{erroBusca}</p>
					{:else if busca}
						{#if busca.aviso}<p class="aviso-linha">{busca.aviso}</p>{/if}
						{#if busca.itens.length}
							<table class="tabela">
								<thead>
									<tr>
										<th>OLT de origem</th><th>SN</th><th>alias</th><th>caminho / posição</th><th>estado</th>
									</tr>
								</thead>
								<tbody>
									{#each busca.itens as r, i (i)}
										<tr class="clicavel" onclick={() => abrirResultado(r)}>
											<!-- o clique (ou Enter) no botão sobe para a linha -->
											<td title={r.local.id}>
												<button class="link">{r.local.canal} · {r.olt}</button>
												{#if r.local.canal === 'NE'}<span class="meta">{r.local.host}</span>{/if}
											</td>
											<td class="mono">{r.sn ?? '—'}</td>
											<td>{r.alias ?? '—'}</td>
											<td>{r.posicao ?? 'sem caminho'}</td>
											<td>{r.estado ?? '—'}</td>
										</tr>
									{/each}
								</tbody>
							</table>
						{/if}
						{#if busca.nao_consultadas.length}
							<p class="aviso-linha">não consultadas ({busca.nao_consultadas.length}):</p>
							<ul>
								{#each busca.nao_consultadas as n (n.local.canal + n.local.id)}
									<li>{n.local.canal} · {n.local.rotulo} · {n.local.host} — {n.motivo}</li>
								{/each}
							</ul>
						{/if}
					{/if}
				</section>
			{/if}

			<!-- Fica montado (só escondido) para não perder OLT escolhida e resultado ao trocar de área. -->
			<div hidden={area !== 'inventario' || vista !== 'ams'}>
				<PainelAms
					{origem}
					aoCredenciais={(s) => dialogoServidor?.abrir(s)}
					aoEditar={(s) => dialogoServidor?.abrir(s, true)}
					aoRemover={servidorRemovido}
				/>
			</div>

			{#if area === 'inventario' && vista === 'fonte'}
				{#if oltSel && !ponSel && !onuSel}
					<section class="detalhe" data-resultado="olt">
						<header class="cabecalho">
							<h1 data-op="get_olt_info" tabindex="-1">{oltSel.modelo} · {oltSel.id}</h1>
							{@render origem(fonteSel?.modulo, 'get_olt_info')}
						</header>
						{#if oltDetalhe}
							<dl class="campos">
								<div><dt>vendor</dt><dd>{oltDetalhe.vendor}</dd></div>
								<div><dt>serial</dt><dd class="mono">{oltDetalhe.serial || 'não informado pelo NE'}</dd></div>
								<div><dt>IP</dt><dd class="mono">{oltDetalhe.ip}</dd></div>
								<div><dt>software</dt><dd>{oltDetalhe.sw_version}</dd></div>
								<div><dt>slots</dt><dd>{oltDetalhe.slots}</dd></div>
								<div>
									<dt>uptime</dt>
									<dd>
										{oltDetalhe.uptime_dias === null
											? 'não informado pelo NE'
											: `${oltDetalhe.uptime_dias} dias (${oltDetalhe.uptime_horas} h)`}
									</dd>
								</div>
								<div>
									<dt>temperatura</dt>
									<dd>
										{oltDetalhe.temperatura_c === null ? 'não informada pelo NE' : `${oltDetalhe.temperatura_c} °C`}
									</dd>
								</div>
								<div>
									<dt>PONs</dt>
									<dd>{oltDetalhe.pons === null ? 'não foi possível contar agora' : oltDetalhe.pons}</dd>
								</div>
							</dl>
							<p class="nota">
								serial vem de <code>get_olt_info</code>; a contagem de PONs vem de
								<code>list_pon_ports</code>. São duas operações canônicas distintas — a tela não
								esconde uma falha de uma atrás do número da outra.
							</p>
						{:else}
							<p class="vazio">lendo o detalhe da OLT…</p>
						{/if}
						<p class="nota">clique numa PON, na árvore à esquerda, para listar as ONUs.</p>
					</section>
				{:else if ponSel && !onuSel}
					<section data-resultado="pon">
					<header class="cabecalho">
						<h1 data-op="list_onus" tabindex="-1">PON {ponSel.rotulo} · {oltSel?.modelo ?? ponSel.olt}</h1>
						{@render origem(fonteSel?.modulo, 'list_onus')}
						{#if !aoVivo}
							<span class="meta">
								{ponSel.tecnologia} · {ponSel.admin_up ? 'admin up' : 'admin down'}{ponSel.split_ratio
									? ` · split 1:${ponSel.split_ratio}`
									: ''}
							</span>
						{/if}
						<div class="controles">
							{#if aoVivo}
								<button onclick={recarregarPon}>recarregar a PON</button>
								<span class="meta">
									leitura ao vivo: massiva por hora de queda e escritas estão desligadas nesta
									versão
								</span>
							{:else}
								<label>
									janela
									<select bind:value={janela} onchange={analisar}>
										{#each [1, 3, 5, 10, 15] as j}<option value={j}>{j} min</option>{/each}
									</select>
								</label>
								<button onclick={analisar} disabled={analisando}>{analisando ? 'analisando…' : 'reanalisar'}</button>
								<button onclick={exportarCsv} disabled={!massiva?.clusters.length}>exportar CSV</button>
								<button onclick={() => (mostrandoAutorizar = !mostrandoAutorizar)}>＋ autorizar ONU</button>
							{/if}
						</div>
					</header>

					{#if mostrandoAutorizar && !aoVivo}
						<section class="dialogo" aria-label="Autorizar ONU">
							<header class="linha">
								<strong>autorizar ONU na PON {ponSel.rotulo}</strong>
								<span class="meta">authorize_onu · nada é enviado antes da prévia e da confirmação</span>
							</header>
							<div class="linha">
								<input
									bind:value={formAut.sn}
									data-op="authorize_onu"
									placeholder="SN (ex.: 48575443A1B2C3D1)"
									class="mono"
								/>
								<label>
									modo
									<select bind:value={formAut.modo}>
										<option value="sn">SN</option>
										<option value="loid">LOID</option>
										<option value="password">senha</option>
										<option value="none">nenhum</option>
									</select>
								</label>
								<input bind:value={formAut.perfil} placeholder="perfil (opcional)" />
								<button onclick={pedirPreviaAutorizacao} disabled={!formAut.sn.trim()}>gerar prévia</button>
								<button class="link" onclick={() => (mostrandoAutorizar = false)}>cancelar</button>
							</div>
						</section>
					{/if}

					{@render dialogoEscrita()}

					{#if massiva}
						<div class="resumo">
							<div><span class="num">{massiva.com_hora}</span><span class="rot">ONUs com hora de queda</span></div>
							<div><span class="num">{massiva.sem_hora}</span><span class="rot">sem hora informada</span></div>
							<div><span class="num">{massiva.clusters.length}</span><span class="rot">janelas de {massiva.janela_min} min</span></div>
							<div class:alerta={massiva.maior_cluster > 2}>
								<span class="num">{massiva.maior_cluster}</span><span class="rot">maior agrupamento</span>
							</div>
						</div>

						{#if !massiva.clusters.length && massiva.sem_hora > 0}
							<p class="vazio">
								este NE não informou hora de queda para nenhuma ONU desta PON — não há como agrupar.
							</p>
						{/if}

						{#each massiva.clusters as c, i (c.inicio + c.fim)}
							<section class="cluster" class:destaque={i === maiorIndice && c.tamanho > 2}>
								<header class="linha">
									<strong>{c.tamanho} ONU{c.tamanho > 1 ? 's' : ''}</strong>
									<span class="mono">{horaCurta(c.inicio)} → {horaCurta(c.fim)}</span>
									<span class="meta">{c.duracao_min} min de duração</span>
									{#if i === maiorIndice && c.tamanho > 2}
										<span class="selo">possível massiva</span>
									{/if}
								</header>
								<table class="tabela">
									<thead>
										<tr>
											<th>SN</th>
											<th>ALIAS</th>
											<th>LAST DOWN TIME</th>
											<th>LAST UP TIME</th>
											<th>MOTIVO QUEDA</th>
										</tr>
									</thead>
									<tbody>
										{#each c.quedas as q (q.id)}
											<tr>
												<td>
													<button class="link mono" onclick={() => verOnuPorId(q.id)} title="abrir o cliente">
														{q.sn}
													</button>
												</td>
												<td>
													<button class="link" onclick={() => verOnuPorId(q.id)} title="abrir o cliente">
														{q.nome || '—'}
													</button>
												</td>
												<td>{horaCurta(q.quando)}</td>
												<td>{q.ultimo_up ? horaCurta(q.ultimo_up) : 'não informado'}</td>
												<td>{q.motivo ?? 'não informado'}</td>
											</tr>
										{/each}
									</tbody>
								</table>
							</section>
						{/each}
					{:else if !analisando}
						<p class="vazio">sem análise ainda.</p>
					{/if}

					<h2 class="secao">
						ONUs desta PON <span class="meta">{onusDaPon.length} autorizada(s)</span>
					</h2>

					<section class="filtros" aria-label="filtros da PON">
						{#each FILTROS_PON as f (f.id)}
							<button
								class="chip"
								class:ativo={filtroPon === f.id}
								onclick={() => (filtroPon = f.id)}
								title={f.dica}
							>
								{f.rotulo}<span class="conta">{contar(onusDaPon, f.id)}</span>
							</button>
						{/each}
						{#each FILTROS_BLOQUEADOS as b (b.rotulo)}
							<span class="chip bloqueado" title={b.motivo}>{b.rotulo}</span>
						{/each}
					</section>

					{#if !onusDaPon.length}
						<p class="vazio">
							a PON não devolveu nenhuma ONU autorizada — não há o que filtrar. (ONU descoberta e
							ainda não autorizada é o <b>autofind</b>, que não está no contrato da Fase 1.)
						</p>
					{:else if !onusFiltradas.length}
						<p class="vazio">nenhuma ONU no filtro "{rotuloFiltroAtual}".</p>
					{:else}
						<table class="tabela">
							<thead>
								<tr>
									<th>SN</th>
									<th>ALIAS</th>
									<th>ESTADO</th>
									<th>LAST DOWN TIME</th>
									<th>LAST UP TIME</th>
									<th>MOTIVO QUEDA</th>
									<th>DIST. (m)</th>
								</tr>
							</thead>
							<tbody>
								{#each onusFiltradas as o (o.id)}
									<tr class="clicavel" onclick={() => verOnu(o)} title="abrir o cliente">
										<td class="mono">{o.sn}</td>
										<td>{o.nome || '—'}</td>
										<td>{o.estado}</td>
										<td>{o.ultima_queda ? horaCurta(o.ultima_queda) : 'não informado'}</td>
										<td>{o.ultimo_up ? horaCurta(o.ultimo_up) : 'não informado'}</td>
										<td>{o.motivo_queda ?? 'não informado'}</td>
										<td>{o.distancia_m ?? 'não informado'}</td>
									</tr>
								{/each}
							</tbody>
						</table>
					{/if}
					</section>
				{:else if onuSel}
					<section class="detalhe" data-resultado="onu">
						<header class="cabecalho">
							<h1 data-op="get_onu" tabindex="-1">{onuSel.nome || onuSel.sn}</h1>
							{@render origem(fonteSel?.modulo, 'get_onu')}
							<button class="link" onclick={() => (onuSel = null)}>← voltar para a PON</button>
						</header>
						<dl class="campos">
							<div><dt>Alias</dt><dd>{onuSel.nome || '—'}</dd></div>
							<div><dt>SN</dt><dd class="mono">{onuSel.sn}</dd></div>
							<div><dt>Running Status</dt><dd>{onuSel.estado}</dd></div>
							<div class="destaque"><dt>Operational Status</dt><dd>{statusOperacional(onuSel.estado)}</dd></div>
							<div class="destaque">
								<dt>Down reason</dt>
								<dd>{lido(operacionalAtual, operacionalAtual?.dto?.down_reason ?? onuSel.motivo_queda)}</dd>
							</div>
							<div class="destaque"><dt>Rx (dBm)</dt><dd>{lido(opticaAtual, opticaAtual?.dto?.rx_dbm)}</dd></div>
							<div class="destaque"><dt>Tx (dBm)</dt><dd>{lido(opticaAtual, opticaAtual?.dto?.tx_dbm)}</dd></div>
							<div><dt>Terminal Type</dt><dd>{lido(operacionalAtual, onuSel.modelo_hw || ficha?.equip_id)}</dd></div>
							<div><dt>Software Version</dt><dd>{lido(operacionalAtual, onuSel.modelo_sw || ficha?.sw_ver_act)}</dd></div>
						<div><dt>Vendor</dt><dd>{lido(operacionalAtual, onuSel.vendor || ficha?.vendor_id)}</dd></div>
						<div><dt>MAC</dt><dd class="mono">{onuSel.mac || 'não informado'}</dd></div>
							<div><dt>Ranging Value (m)</dt><dd>{onuSel.distancia_m ?? 'não informado'}</dd></div>
							<div><dt>PON</dt><dd>{caminhoPon(onuSel.rack, onuSel.subrack, onuSel.slot, onuSel.porta)}</dd></div>
							<div><dt>descrição</dt><dd>{onuSel.descricao || '—'}</dd></div>
							<div><dt>Last Down Time</dt><dd>{onuSel.ultima_queda ?? 'não informado'}</dd></div>
							<div><dt>Last Up Time</dt><dd>{onuSel.ultimo_up ?? 'não informado'}</dd></div>

							<div>
								<dt>modo de autenticação</dt>
								<dd data-op="get_onu_auth_mode" tabindex="-1">
									{#if modoAutenticacao?.chave !== chaveAuth}
										<button class="link sem-margem" onclick={consultarModoAuth}>consultar</button>
									{:else if modoAutenticacao.lendo}
										consultando…
									{:else if modoAutenticacao.dto}
										{modoAutenticacao.dto.modo}
										{@render origem(modoAutenticacao.dto.modulo, 'get_onu_auth_mode')}
									{:else}
										<span class="falha">{modoAutenticacao.erro}</span>
									{/if}
								</dd>
							</div>
						</dl>
						<p class="nota">
							<b>Service Profile</b>, <b>Line Profile</b>, <b>ONU Service Level Profile</b>
							e <b>Number of Learned MAC Addresses</b> não fazem parte do
							contrato da Fase 1 — dependem de operação de Fase 2 (perfis aplicados na ONU e tabela
							MAC). A tela não inventa esses campos.
						</p>

						<h2 class="secao">Dados operacionais</h2>
						{@render origem(fonteSel?.modulo, 'get_onu')}
						{#if operacional?.chave !== chaveAuth}
							<button class="link" onclick={lerOperacional}>ler dados operacionais</button>
						{:else if operacional.lendo}
							<p class="vazio">lendo dados operacionais…</p>
						{:else if operacional.dto}
							{@const d = operacional.dto}
							<dl class="campos">
								<div><dt>Loss of signal</dt><dd>{simNao(d.loss_of_signal)}</dd></div>
								<div><dt>Loss of ack</dt><dd>{simNao(d.loss_of_ack)}</dd></div>
								<div><dt>Loss of GEM</dt><dd>{simNao(d.loss_of_gem)}</dd></div>
								<div><dt>ONT disabled</dt><dd>{simNao(d.ont_disabled)}</dd></div>
								<div><dt>ONT inactive</dt><dd>{simNao(d.ont_inactive)}</dd></div>
								<div><dt>Dying gasp</dt><dd>{simNao(d.dying_gasp)}</dd></div>
								<div><dt>ont-olt distance (valor do NE)</dt><dd>{d.distance ?? 'não informado'}</dd></div>
								<div><dt>TOD sync</dt><dd>{simNao(d.tod_sync)}</dd></div>
								<div><dt>Last restart reason</dt><dd>{d.last_restart_reason ?? 'não informado'}</dd></div>
								<div><dt>Down reason</dt><dd>{d.down_reason ?? 'não informado'}</dd></div>
							</dl>
							<button class="link" onclick={lerOperacional}>ler de novo</button>
						{:else}
							<p class="erro-linha" role="alert">
								não foi possível ler os dados operacionais: {operacional.erro}
							</p>
							<button class="link" onclick={lerOperacional}>tentar de novo</button>
						{/if}

						<h2 class="secao">Inventário e estado administrativo</h2>
						{@render origem(fonteSel?.modulo, 'get_onu')}
						{#if ficha}
							{#if ficha.aviso_ficha}
								<p class="erro-linha" role="alert">ficha incompleta: {ficha.aviso_ficha}</p>
							{/if}
							<dl class="campos">
								{#each CAMPOS_FICHA as [rotulo, campo] (campo)}
									<div><dt>{rotulo}</dt><dd>{ficha[campo] ?? 'não informado'}</dd></div>
								{/each}
							</dl>
							<button class="link" onclick={lerOperacional}>ler de novo</button>
						{:else if operacionalAtual?.lendo}
							<p class="vazio">lendo inventário…</p>
						{:else}
							<p class="vazio">inventário não lido (vem junto com os dados operacionais).</p>
							<button class="link" onclick={lerOperacional}>ler inventário</button>
						{/if}

						<h2 class="secao" data-op="get_performance" tabindex="-1">
							Contadores TC (intervalo corrente)
						</h2>
						{@render origem(fonteSel?.modulo, 'get_performance')}
						<p class="nota">
							Contagens do intervalo corrente; o NE não informa a duração nem o início dele.
						</p>
						{#if desempenho?.chave !== chaveAuth}
							<button class="link" onclick={lerDesempenho}>ler contadores TC</button>
						{:else if desempenho.lendo}
							<p class="vazio">lendo contadores TC…</p>
						{:else if desempenho.dto}
							{@const p = desempenho.dto}
							<dl class="campos">
								<div><dt>Lost frags down</dt><dd>{p.lost_frags_down ?? 'não informado'}</dd></div>
								<div><dt>Lost frags up</dt><dd>{p.lost_frags_up ?? 'não informado'}</dd></div>
								<div><dt>Receive frags</dt><dd>{p.receive_frags ?? 'não informado'}</dd></div>
								<div><dt>Transmit frags</dt><dd>{p.transmit_frags ?? 'não informado'}</dd></div>
								<div><dt>Receive blocks</dt><dd>{p.receive_blocks ?? 'não informado'}</dd></div>
								<div><dt>Transmit blocks</dt><dd>{p.transmit_blocks ?? 'não informado'}</dd></div>
								<div><dt>Bad headers</dt><dd>{p.bad_headers ?? 'não informado'}</dd></div>
							</dl>
							<button class="link" onclick={lerDesempenho}>ler de novo</button>
						{:else}
							<p class="erro-linha" role="alert">
								não foi possível ler os contadores TC: {desempenho.erro}
							</p>
							<button class="link" onclick={lerDesempenho}>tentar de novo</button>
						{/if}

						<h2 class="secao" data-op="get_onu_optical" tabindex="-1">Óptica</h2>
						{@render origem(fonteSel?.modulo, 'get_onu_optical')}
						{#if optica?.chave !== chaveAuth}
							<button class="link" onclick={lerOptica}>ler óptica</button>
						{:else if optica.lendo}
							<p class="vazio">lendo óptica…</p>
						{:else if optica.dto}
							{@const o = optica.dto}
							<dl class="campos">
								<div><dt>Rx (dBm)</dt><dd>{o.rx_dbm ?? 'não informado'}</dd></div>
								<div><dt>Tx (dBm)</dt><dd>{o.tx_dbm ?? 'não informado'}</dd></div>
								<div><dt>Temperatura (°C)</dt><dd>{o.temperatura_c ?? 'não informado'}</dd></div>
								<div><dt>Tensão (V)</dt><dd>{o.tensao_v ?? 'não informado'}</dd></div>
								<div><dt>Laser bias (valor do NE)</dt><dd>{o.laser_bias ?? 'não informado'}</dd></div>
								<div><dt>Rx na OLT (dBm)</dt><dd>{o.olt_rx_dbm ?? 'não informado'}</dd></div>
							</dl>
							<button class="link" onclick={lerOptica}>ler de novo</button>
						{:else}
							<p class="erro-linha" role="alert">não foi possível ler a óptica: {optica.erro}</p>
							<button class="link" onclick={lerOptica}>tentar de novo</button>
						{/if}

						{#if aoVivo}
							<p class="nota">leitura ao vivo — escrita desligada nesta versão.</p>
						{:else}
						<div class="acoes">
							<button data-op="reset_onu" onclick={() => pedirPrevia('reset')}>reiniciar ONU</button>
							<button data-op="deauthorize_onu" class="perigo" onclick={pedirPreviaDesautorizacao}
								>desautorizar ONU</button
							>
							<button
								data-op="set_onu_description"
								onclick={() => {
									editandoDesc = !editandoDesc;
									novoTexto = onuSel?.descricao ?? '';
								}}>editar descrição</button
							>
							{#if editandoDesc}
								<input bind:value={novoTexto} placeholder="nova descrição" maxlength="128" />
								<button onclick={() => pedirPrevia('descricao')} disabled={!novoTexto.trim()}>
									gerar prévia
								</button>
							{/if}
						</div>
						{/if}

						{@render dialogoEscrita()}
					</section>
				{:else}
					<p class="vazio">
						{fontes.length || carregando
							? 'selecione uma PON na árvore para ver as quedas agrupadas.'
							: 'escolha o servidor NM no topo ou cadastre em “+ Servidor”.'}
					</p>
				{/if}
			{:else if area === 'alarmes'}
				<section data-resultado="alarmes">
				<header class="cabecalho">
					<h1>Alarmes</h1>
					{@render origem(alarmesModulo, 'list_alarms')}
				</header>
				{#if !alarmes.length}
					<p class="vazio">nenhum alarme ativo na fonte selecionada.</p>
				{:else}
					<table class="tabela">
						<thead><tr><th>severidade</th><th>NE</th><th>objeto</th><th>tipo</th><th>primeira</th><th>última</th><th>ack</th></tr></thead>
						<tbody>
							{#each alarmes as a (a.id)}
								<tr>
									<td class="sev {a.severidade}">{a.severidade}</td>
									<td>{a.ne}</td><td>{a.objeto}</td><td>{a.tipo}</td>
									<td>{horaCurta(a.primeira)}</td><td>{horaCurta(a.ultima)}</td>
									<td>{a.ack ? 'sim' : 'não'}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				{/if}
				</section>
			{:else if area === 'auditoria'}
				<section data-sem-modulo="registro local das escritas desta sessão">
				<header class="cabecalho">
					<h1>Auditoria</h1>
					<span class="meta">{auditoria.length} registro(s) nesta sessão</span>
					<button class="link" onclick={carregarAuditoria}>atualizar</button>
				</header>
				{#if !auditoria.length}
					<p class="vazio">nenhuma escrita tentada nesta sessão.</p>
				{:else}
					<table class="tabela compacta">
						<thead><tr><th>quando (UTC)</th><th>operação</th><th>alvo</th><th>resumo</th><th>resultado</th></tr></thead>
						<tbody>
							{#each auditoria as r, i (i)}
								<tr>
									<td class="mono">{r.quando}</td>
									<td><code>{r.operacao}</code></td>
									<td class="mono">{r.alvo}</td>
									<td>{r.resumo}</td>
									<td class:falha={r.resultado !== 'ok'}>{r.resultado}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				{/if}
				</section>
			{:else if area === 'matriz'}
				<section data-sem-modulo="manifesto de capacidades, não é dado lido de módulo">
				<header class="cabecalho">
					<h1>Matriz de capacidades</h1>
					<span class="meta">{opsDisponiveis.length} de {operacoes.length} operações canônicas · Ctrl+Shift+C</span>
				</header>
				<p class="nota">
					E = comando nomeado em disco · P = caminho plausível · ? = insuficiente · — = nenhuma evidência no cliente
				</p>
				{#if !operacoes.length}
					<p class="vazio">a lista de operações vem do núcleo — só está disponível dentro do app.</p>
				{:else if !modulosConectados.length}
					<p class="vazio">nenhum módulo conectado — conecte uma fonte para ver a matriz.</p>
				{:else}
					<table class="tabela compacta">
						<thead>
							<tr>
								<th>#</th>
								<th>operação</th>
								{#each modulosConectados as m (m)}<th title={nomeModulo(m)}>{m}</th>{/each}
								<th>evidência (manifesto A)</th>
							</tr>
						</thead>
						<tbody>
							{#each opsDisponiveis as op (op.id)}
								<tr>
									<td class="mono">{op.n}</td>
									<td>
										<code>{op.id}</code>{#if op.destrutiva}<span class="marca"> ⚠</span>{/if}
										{#if ehExperimental(op)}<span class="experimental">experimental</span>{/if}
									</td>
									{#each modulosConectados as m (m)}
										<td class:celula-ativa={serve(op.evidencias[m])}>{op.evidencias[m]}</td>
									{/each}
									<td class="meta">
										{modulosConectados.includes('A') && serve(op.evidencias.A)
											? (manifesto[op.id]?.evidencia ?? '')
											: ''}
									</td>
								</tr>
							{/each}
						</tbody>
					</table>
					{#if opsAusentes.length}
						<p class="nota">
							sem evidência nos módulos conectados (não disponíveis):
							{opsAusentes.map((op) => op.id).join(', ')}
						</p>
					{/if}
				{/if}
				</section>
			{:else if area === 'perfis'}
				<section data-resultado="perfis">
				<header class="cabecalho">
					<h1>Perfis{fonteSel ? ` · ${fonteSel.rotulo}` : ''}</h1>
					{@render origem(fonteSel?.modulo, 'list_profiles')}
					<div class="controles">
						<label>
							tipo
							<select bind:value={tipoPerfil}>
								{#each tiposDePerfil(fonteSel?.modulo) as t (t)}<option value={t}>{t}</option>{/each}
							</select>
						</label>
						<button data-op="list_profiles" onclick={listarPerfis} disabled={!fonteSel || (perfis?.chave === chavePerfis && perfis.lendo)}>
							listar perfis
						</button>
					</div>
				</header>
				{#if !fonteSel}
					<p class="vazio">selecione uma fonte na árvore.</p>
				{:else if perfis?.chave !== chavePerfis}
					<p class="vazio">clique em "listar perfis" para ler os perfis {tipoPerfil} desta fonte.</p>
				{:else if perfis.lendo}
					<p class="vazio">lendo perfis…</p>
				{:else if perfis.erro}
					<p class="erro-linha" role="alert">não foi possível ler os perfis: {perfis.erro}</p>
				{:else if !perfis.itens?.length}
					<p class="vazio">o NE não devolveu nenhum perfil {tipoPerfil}.</p>
				{:else}
					<table class="tabela compacta">
						<thead><tr><th>nome</th><th>detalhe</th></tr></thead>
						<tbody>
							{#each perfis.itens as p, i (i)}
								<tr class="clicavel" onclick={() => verPerfil(p.tipo, p.nome)}>
									<!-- o clique (ou Enter) no botão sobe para a linha: uma consulta só -->
									<td class="mono"><button class="link sem-margem">{p.nome}</button></td>
									<td>{p.detalhe}</td>
								</tr>
							{/each}
						</tbody>
					</table>
					{#if perfilDetalhe?.lista === chavePerfis}
						<section class="detalhe">
							<h2 class="secao">Perfil {perfilDetalhe.nome}</h2>
							{#if perfilDetalhe.lendo}
								<p class="vazio">lendo perfil…</p>
							{:else if perfilDetalhe.dto}
								{@render origem(fonteSel?.modulo, 'get_profile')}
								<dl class="campos">
									<div><dt>nome</dt><dd class="mono">{perfilDetalhe.dto.nome}</dd></div>
									<div><dt>tipo</dt><dd>{perfilDetalhe.dto.tipo}</dd></div>
									<div>
										<dt>versão / detalhe</dt>
										<dd>{perfilDetalhe.dto.detalhe || 'não informado'}</dd>
									</div>
								</dl>
							{:else}
								<p class="erro-linha" role="alert">não foi possível ler o perfil: {perfilDetalhe.erro}</p>
							{/if}
						</section>
					{/if}
				{/if}
				</section>
			{/if}
		</main>
	</div>

	<footer class="tarefas" class:fechado={!painelAberto} data-sem-modulo="log de eventos desta sessão">
		<header class="linha">
			<strong>tarefas</strong>
			<span class="meta">{tarefas.length} evento(s)</span>
			<button class="link" onclick={() => (painelAberto = !painelAberto)}>
				{painelAberto ? 'recolher' : 'expandir'}
			</button>
		</header>
		{#if painelAberto}
			<ul>
				{#each tarefas as t, i (i)}
					<li class:falha={t.tipo === 'erro'}><span class="mono">{t.hora}</span> {t.texto}</li>
				{/each}
				{#if !tarefas.length}<li class="vazio">nenhuma operação nesta sessão.</li>{/if}
			</ul>
		{/if}
	</footer>
</div>

<DialogoServidorAms bind:this={dialogoServidor} aoCadastrar={escolherServidor} />

<Paleta
	bind:this={paleta}
	{operacoes}
	{manifesto}
	conectados={modulosConectados}
	contexto={contextoDaPaleta}
	aoIr={irPara}
/>

<dialog
	data-sem-modulo="ajuda: lista de operações, não dado lido de módulo"
	class="f1-painel"
	bind:this={dialogoF1}
	aria-labelledby="f1-titulo"
	onclose={() => focoAntesDoF1?.focus()}
>
	<header class="cabecalho">
		<h1 id="f1-titulo">O que mudou para você</h1>
		<button class="link" onclick={() => dialogoF1?.close()}>fechar (Esc)</button>
	</header>

	<h2 class="secao">1. Onde ficou</h2>
	<p class="f1-linha">{SEM_CONFIRMACAO}</p>

	<h2 class="secao">2. O que deixou de existir</h2>
	{#each DESCARTADAS as grupo (grupo.modulo)}
		{#each grupo.ops as nome (nome)}
			<p class="f1-linha">
				<strong>{grupo.modulo}</strong> <code>{nome}</code> — {estadoDaDescartada(nome, grupo.modulo)}
			</p>
		{/each}
	{/each}

	<h2 class="secao">3. Para onde ir em vez disso</h2>
	{#if !operacoes.length || !modulosConectados.length}
		<p class="f1-linha">precisa do manifesto do núcleo e de uma fonte conectada.</p>
	{:else if !semCaminho.length}
		<p class="f1-linha">todas as operações com evidência em algum módulo também servem os módulos conectados.</p>
	{:else}
		{#each semCaminho as { op, atual } (`${atual}|${op.id}`)}
			<p class="f1-linha">
				sem caminho em {atual}: {caminhoAlternativo(op.id, atual)}
				{#each outrosModulos(op, atual) as m (m)}{@render origem(m, op.id)}{/each}
			</p>
		{/each}
	{/if}

	<h2 class="secao">4. O que virou experimental</h2>
	<p class="f1-linha">escritas de A não validadas em NE real (desligadas em fonte ao vivo):</p>
	{#each viraramExperimentais as [id, c] (id)}
		<p class="f1-linha"><code>{id}</code> <span class="experimental">experimental</span> — {c.evidencia}</p>
	{/each}

	<h2 class="secao">5. O que ainda não sabemos</h2>
	<p class="f1-linha">{SEM_CONFIRMACAO}</p>

	<!-- A §4.1 ainda não tem nenhuma linha observada; o checkbox do P1 nasce junto com a primeira. -->
	<footer class="f1-rodape">última atualização: nunca · 0 de 0 linhas confirmadas</footer>
</dialog>

<style>
	.fonte-nova {
		padding: 0.5rem;
	}
	.form-fonte {
		display: flex;
		flex-direction: column;
		gap: 0.35rem;
		margin-top: 0.4rem;
	}
	.form-fonte input {
		font: inherit;
		padding: 0.3rem;
	}
	.app {
		display: grid;
		grid-template-rows: auto auto 1fr auto;
		height: 100vh;
		background: var(--cor-fundo);
		color: var(--cor-texto);
		font-size: var(--fonte-tamanho);
	}

	.oculto {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
	}

	.faixa-demo {
		background: #fef3c7;
		color: #7c2d12;
		padding: 4px 12px;
		border-bottom: 1px solid var(--cor-borda);
		font-size: 12px;
	}

	.topo {
		display: flex;
		align-items: center;
		gap: 12px;
		height: 44px;
		padding: 0 12px;
		background: var(--cor-superficie);
		border-bottom: 1px solid var(--cor-borda);
	}

	.titulo {
		font-weight: 600;
		margin-right: 8px;
	}

	.find {
		display: flex;
		gap: 4px;
		flex: 1;
		max-width: 460px;
	}
	.find select,
	.find input,
	.find button {
		height: 28px;
		border: 1px solid var(--cor-borda);
		background: var(--cor-fundo);
		color: var(--cor-texto);
		border-radius: 2px;
		padding: 0 6px;
		font: inherit;
	}
	.find input {
		flex: 1;
	}
	.find button {
		cursor: pointer;
	}
	.find button:disabled {
		opacity: 0.5;
		cursor: default;
	}

	.modulos {
		display: flex;
		gap: 2px;
		margin-left: auto;
	}
	.modulo {
		width: 24px;
		height: 24px;
		display: grid;
		place-items: center;
		border: 1px solid var(--cor-borda);
		border-radius: 2px;
		color: var(--cor-texto-suave);
		font-size: 12px;
	}
	.modulo.ativo {
		background: var(--cor-acento);
		color: #fff;
		border-color: var(--cor-acento);
	}

	.servidor-nm {
		display: flex;
		gap: 4px;
	}
	.servidor-nm select {
		max-width: 220px;
	}
	.servidor-nm select,
	.servidor-nm button,
	.tema {
		height: 24px;
		border: 1px solid var(--cor-borda);
		background: var(--cor-fundo);
		color: var(--cor-texto);
		border-radius: 2px;
		cursor: pointer;
		font: inherit;
		padding: 0 8px;
	}

	.erro {
		background: #fee2e2;
		color: #7f1d1d;
		padding: 6px 12px;
		border-bottom: 1px solid var(--cor-borda);
	}
	.erro button {
		margin-left: 8px;
		font: inherit;
		color: var(--cor-texto);
		background: var(--cor-superficie);
		border: 1px solid var(--cor-borda);
		cursor: pointer;
	}

	.corpo {
		display: grid;
		grid-template-columns: 264px 1fr;
		min-height: 0;
	}

	.lateral {
		border-right: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
		display: flex;
		flex-direction: column;
		min-height: 0;
	}

	.areas {
		display: flex;
		flex-wrap: wrap;
		gap: 0;
		border-bottom: 1px solid var(--cor-borda);
	}
	.areas button.ajuda {
		flex-basis: 100%;
		border-top: 1px solid var(--cor-borda);
	}
	.areas button {
		flex: 1 0 33%;
		height: 30px;
		border: 0;
		border-right: 1px solid var(--cor-borda);
		background: transparent;
		color: var(--cor-texto-suave);
		cursor: pointer;
		font: inherit;
		font-size: 12px;
	}
	.areas button.ativo {
		color: var(--cor-texto);
		box-shadow: inset 0 -2px 0 var(--cor-acento);
	}

	.arvore .mais {
		padding: 0 8px 0 24px;
		font-size: 11px;
		color: var(--cor-texto-suave);
	}
	.arvore p.nota {
		margin: 2px 0 4px 24px;
		font-size: 11px;
	}
	.arvore p.falha-linha {
		color: #b45309;
	}

	.nav-rotulo {
		display: block;
		padding: 6px 10px;
		font-size: 11px;
		text-transform: uppercase;
		letter-spacing: 0.04em;
		color: var(--cor-texto-suave);
	}

	.arvore-caixa {
		overflow: auto;
		min-height: 0;
	}

	.arvore,
	.arvore ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.arvore ul {
		padding-left: 10px;
		border-left: 1px solid var(--cor-borda);
		margin-left: 14px;
	}

	.no {
		display: flex;
		align-items: center;
		gap: 6px;
		width: 100%;
		height: var(--altura-linha);
		border: 0;
		background: transparent;
		color: var(--cor-texto);
		cursor: pointer;
		font: inherit;
		text-align: left;
		padding: 0 8px;
	}
	.no:hover {
		background: var(--cor-fundo);
	}
	.no.sel {
		background: var(--cor-fundo);
		box-shadow: inset 2px 0 0 var(--cor-acento);
	}
	.no .seta {
		color: var(--cor-texto-suave);
		width: 10px;
	}
	.no .rotulo {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.no .meta {
		color: var(--cor-texto-suave);
		font-size: 11px;
	}

	.conteudo {
		overflow: auto;
		padding: 12px 16px;
		min-height: 0;
	}

	.cabecalho {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-bottom: 10px;
	}
	h1 {
		font-size: 15px;
		font-weight: 600;
		margin: 0;
	}
	.controles {
		display: flex;
		align-items: center;
		gap: 8px;
		margin-left: auto;
	}
	.controles select,
	.controles button {
		height: 26px;
		border: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
		color: var(--cor-texto);
		border-radius: 2px;
		font: inherit;
		padding: 0 6px;
		cursor: pointer;
	}

	.resumo {
		display: flex;
		gap: 1px;
		background: var(--cor-borda);
		border: 1px solid var(--cor-borda);
		margin-bottom: 12px;
	}
	.resumo > div {
		flex: 1;
		background: var(--cor-superficie);
		padding: 8px 10px;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.resumo .num {
		font-size: 18px;
		font-weight: 600;
	}
	.resumo .rot {
		font-size: 11px;
		color: var(--cor-texto-suave);
	}
	.resumo .alerta .num {
		color: #b45309;
	}

	.cluster {
		border: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
		margin-bottom: 10px;
	}
	.cluster.destaque {
		border-color: #b45309;
	}
	.linha {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 6px 10px;
		border-bottom: 1px solid var(--cor-borda);
	}
	.selo {
		margin-left: auto;
		background: #fef3c7;
		color: #7c2d12;
		border: 1px solid #f59e0b;
		padding: 1px 8px;
		font-size: 11px;
	}

	.tabela {
		width: 100%;
		border-collapse: collapse;
	}
	.tabela th,
	.tabela td {
		text-align: left;
		padding: 4px 10px;
		height: var(--altura-linha);
		border-bottom: 1px solid var(--cor-borda);
	}
	.tabela th {
		font-weight: 500;
		font-size: 11px;
		text-transform: uppercase;
		letter-spacing: 0.03em;
		color: var(--cor-texto-suave);
	}
	.tabela tbody tr:last-child td {
		border-bottom: 0;
	}
	.clicavel {
		cursor: pointer;
	}
	.clicavel:hover {
		background: var(--cor-fundo);
	}
	.compacta td {
		height: 26px;
	}
	.celula-ativa {
		color: var(--cor-acento);
		font-weight: 600;
	}

	.mono {
		font-family: ui-monospace, 'SF Mono', Menlo, Consolas, monospace;
		font-size: 12px;
	}
	.meta {
		color: var(--cor-texto-suave);
		font-size: 11px;
	}
	.badge {
		border: 1px solid var(--cor-borda);
		background: transparent;
		padding: 1px 6px;
		font-size: 12px;
		color: var(--cor-texto-suave);
	}
	.experimental {
		border: 1px solid var(--cor-borda);
		padding: 0 4px;
		margin-left: 4px;
		font-size: 11px;
		color: #b45309;
	}
	.acoes-fonte {
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
		padding: 0 8px 0 18px;
	}
	.acoes-fonte .link,
	.link.sem-margem {
		margin-left: 0;
		padding-left: 0;
	}
	.retorno {
		margin: 4px 8px 6px 18px;
		padding: 6px 8px;
		border: 1px solid var(--cor-borda);
		font-size: 12px;
		overflow-wrap: anywhere;
		user-select: text;
	}
	.marca {
		color: #b45309;
	}
	.nota {
		color: var(--cor-texto-suave);
		font-size: 12px;
		margin: 10px 0 0;
	}
	.vazio {
		color: var(--cor-texto-suave);
		padding: 10px;
	}

	.secao {
		font-size: 11px;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.03em;
		color: var(--cor-texto-suave);
		margin: 18px 0 6px;
	}
	.secao .meta {
		text-transform: none;
		letter-spacing: 0;
		font-weight: 400;
		margin-left: 6px;
	}
	.filtros {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		align-items: center;
		margin-bottom: 8px;
	}
	.chip {
		display: inline-flex;
		align-items: center;
		border: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
		color: inherit;
		font: inherit;
		font-size: 12px;
		height: 26px;
		padding: 0 10px;
		cursor: pointer;
	}
	.chip.ativo {
		border-color: var(--cor-acento);
		color: var(--cor-acento);
		font-weight: 600;
	}
	.chip .conta {
		margin-left: 6px;
		font-size: 11px;
		color: var(--cor-texto-suave);
	}
	.chip.ativo .conta {
		color: var(--cor-acento);
	}
	.chip.bloqueado {
		border-style: dashed;
		color: var(--cor-texto-suave);
		cursor: not-allowed;
	}

	.busca-caixa {
		border: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
		margin-bottom: 14px;
	}
	.erro-linha {
		color: #b91c1c;
		padding: 8px 10px;
		margin: 0;
	}
	.aviso-linha {
		color: #92400e;
		padding: 6px 10px;
		margin: 0;
		background: #fffbeb;
	}

	.campos {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 1px;
		background: var(--cor-borda);
		border: 1px solid var(--cor-borda);
		margin: 0;
	}
	.campos > div {
		background: var(--cor-superficie);
		padding: 8px 10px;
	}
	.campos dt {
		font-size: 11px;
		color: var(--cor-texto-suave);
		text-transform: uppercase;
		letter-spacing: 0.03em;
	}
	.campos dd {
		margin: 2px 0 0;
	}
	.campos .destaque dd {
		font-size: 16px;
		font-weight: 700;
	}

	.acoes {
		display: flex;
		gap: 8px;
		align-items: center;
		margin-top: 12px;
	}
	.acoes button,
	.acoes input {
		height: 28px;
		border: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
		color: var(--cor-texto);
		font: inherit;
		padding: 0 8px;
		border-radius: 2px;
		cursor: pointer;
	}
	.acoes input {
		cursor: text;
		min-width: 220px;
	}
	.acoes .perigo {
		border-color: #b45309;
		color: #b45309;
		font-weight: 600;
	}

	.dialogo {
		margin-top: 12px;
		border: 1px solid #b45309;
		background: var(--cor-superficie);
		padding: 10px 12px;
	}
	.dialogo .resumo-acao {
		margin: 0 0 4px;
		font-weight: 600;
	}

	.resultado-escrita {
		margin-top: 12px;
		border: 1px solid var(--cor-borda);
		border-left: 3px solid #15803d;
		background: var(--cor-superficie);
		padding: 8px 12px;
		display: flex;
		gap: 10px;
		align-items: center;
	}
	.resultado-escrita.falhou {
		border-left-color: #b91c1c;
	}
	.falha {
		color: #b91c1c;
	}

	.f1-painel {
		width: min(90vw, 860px);
		max-height: 85vh;
		overflow: auto;
		padding: 12px 16px;
		border: 1px solid var(--cor-borda);
		border-radius: 0;
		background: var(--cor-fundo);
		color: var(--cor-texto);
		font-size: var(--fonte-tamanho);
		user-select: text;
	}
	.f1-linha {
		margin: 0;
		min-height: 32px;
		line-height: 32px;
		border-bottom: 1px solid var(--cor-borda);
	}
	.f1-rodape {
		margin-top: 12px;
		font-size: 12px;
		color: var(--cor-texto-suave);
	}

	.tarefas {
		border-top: 1px solid var(--cor-borda);
		background: var(--cor-superficie);
		max-height: 160px;
		overflow: auto;
	}
	.tarefas.fechado {
		max-height: none;
	}
	.tarefas ul {
		list-style: none;
		margin: 0;
		padding: 4px 10px 8px;
	}
	.tarefas li {
		height: 22px;
		display: flex;
		gap: 8px;
		align-items: center;
	}
	.tarefas li.falha {
		color: #b91c1c;
	}

	.link {
		margin-left: auto;
		border: 0;
		background: transparent;
		color: var(--cor-acento);
		cursor: pointer;
		font: inherit;
		font-size: 12px;
	}

	.sev.critical {
		color: #b91c1c;
		font-weight: 600;
	}
	.sev.major {
		color: #b45309;
	}
</style>
