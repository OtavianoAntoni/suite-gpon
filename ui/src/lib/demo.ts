/**
 * Modo demonstração — **só** quando a UI roda fora do Tauri (navegador, teste de layout).
 *
 * É um espelho mínimo das fixtures do `mock-ne-huawei`, com o mesmo formato de campo. A tela
 * anuncia "modo demonstração" no topo: dado de demo nunca se passa por dado de OLT.
 */
import type {
	Alarme,
	AuditoriaItem,
	Busca,
	BuscaTodas,
	Cluster,
	ConectividadeDto,
	ConfigFonteAoVivo,
	OperacionalDto,
	DesempenhoDto,
	OpticaDto,
	Confirmacao,
	Fonte,
	InventarioDto,
	Massiva,
	ModoAuthDto,
	PerfilDto,
	Olt,
	OltDetalhe,
	Onu,
	PaginaOnus,
	Pon,
	Ponte,
	Previa
} from './ipc';

const FONTE: Fonte = {
	id: 'demo-lab',
	rotulo: 'demo-lab',
	perfil: 'ma5800',
	modelo: 'MA5800-X7',
	host: '10.0.0.10',
	protocolo: 'ssh',
	modulo: 'A',
	ao_vivo: false,
	conectada: true,
	motivo: null
};

const OLT: Olt = {
	id: 'olt-ma5800-1',
	modelo: 'MA5800-X7',
	vendor: 'Huawei',
	ip: '10.0.0.11',
	sw_version: 'MA5800V100R019C10SPC300',
	slots: 17,
	uptime_dias: 15,
	temperatura_c: 43
};

const PONS: Pon[] = [
	{ olt: OLT.id, rack: 1, subrack: 1, slot: 1, porta: 1, rotulo: '1/1/1/1', tecnologia: 'GPON', admin_up: true, split_ratio: 128, onus: 5 },
	{ olt: OLT.id, rack: 1, subrack: 1, slot: 1, porta: 2, rotulo: '1/1/1/2', tecnologia: 'GPON', admin_up: true, split_ratio: 128, onus: 0 }
];

function onu(
	i: number,
	nome: string,
	estado: string,
	queda: string | null,
	up: string | null,
	motivo: string | null
): Onu {
	return {
		id: `onu-${i}`,
		olt: OLT.id,
		rack: 1,
		subrack: 1,
		slot: 1,
		porta: 1,
		sn: `48575443A1B2C3D${i}`,
		nome,
		descricao: '',
		estado,
		modelo_hw: 'HG8245H',
		modelo_sw: 'V5R019C10S270',
		vendor: 'Huawei',
		distancia_m: 1200 + i * 10,
		ultima_queda: queda,
		ultimo_up: up,
		motivo_queda: motivo
	};
}

const ONUS: Onu[] = [
	onu(1, 'cliente-0001', 'online', '2026-10-17T14:02:10-03:00', '2026-10-17T14:06:40-03:00', 'LOS'),
	// LOS de verdade na fixture: sem ele o filtro "LOS" do demo mostraria sempre zero.
	onu(2, 'cliente-0002', 'los', '2026-10-17T14:04:00-03:00', null, 'LOS'),
	onu(3, 'cliente-0003', 'offline', '2026-10-17T14:06:30-03:00', null, 'DyingGasp'),
	onu(4, 'cliente-0004', 'online', '2026-10-17T09:15:00-03:00', '2026-10-17T09:16:10-03:00', 'LOS'),
	// Uma ONU sem hora: é o caso real em que o NE não informa a queda e a tela não pode
	// transformar ausência em "agora" (SPEC §7.4, "limite honesto").
	onu(5, 'cliente-0005', 'offline', null, null, null)
];

const JANELA_S = (min: number) => min * 60;
const seg = (texto: string) => Math.floor(new Date(texto).getTime() / 1000);

function clusters(min: number): Cluster[] {
	const grupos: Cluster[] = [];
	// Agrupa pela QUEDA, nunca pelo retorno: quem voltou junto não caiu junto.
	const comHora = ONUS.filter((o) => o.ultima_queda).sort(
		(a, b) => seg(b.ultima_queda!) - seg(a.ultima_queda!)
	);
	let atual: Onu[] = [];
	const fechar = () => {
		if (!atual.length) return;
		grupos.push({
			inicio: atual[atual.length - 1].ultima_queda!,
			fim: atual[0].ultima_queda!,
			tamanho: atual.length,
			duracao_min: Math.round((seg(atual[0].ultima_queda!) - seg(atual[atual.length - 1].ultima_queda!)) / 60),
			quedas: atual.map((o) => ({
				id: o.id,
				sn: o.sn,
				nome: o.nome,
				quando: o.ultima_queda!,
				ultimo_up: o.ultimo_up,
				motivo: o.motivo_queda
			}))
		});
		atual = [];
	};
	for (const o of comHora) {
		const anterior = atual.length ? atual[atual.length - 1] : null;
		if (anterior && seg(anterior.ultima_queda!) - seg(o.ultima_queda!) <= JANELA_S(min)) {
			atual.push(o);
		} else {
			fechar();
			atual.push(o);
		}
	}
	fechar();
	return grupos;
}

const PERFIS: PerfilDto[] = [
	{ nome: 'demo-banda-100M', tipo: 'bandwidth', detalhe: '(demonstração) 100 Mbit/s' },
	{ nome: 'demo-banda-500M', tipo: 'bandwidth', detalhe: '(demonstração) 500 Mbit/s' },
	{ nome: 'demo-line-residencial', tipo: 'line', detalhe: '(demonstração) line profile de exemplo' }
];

export const ponteDemo: Ponte = {
	async fontes() {
		return [FONTE];
	},
	async olts() {
		return [OLT];
	},
	// A demonstração devolve o MESMO formato do contrato — e diz na tela que é demo.
	async detalheOlt(): Promise<OltDetalhe> {
		return {
			id: OLT.id,
			fonte: FONTE.id,
			modelo: OLT.modelo,
			vendor: OLT.vendor,
			serial: '48575443A1B2C3D4',
			ip: OLT.ip,
			sw_version: OLT.sw_version,
			slots: OLT.slots,
			uptime_dias: OLT.uptime_dias,
			uptime_horas: OLT.uptime_dias === null ? null : OLT.uptime_dias * 24,
			temperatura_c: OLT.temperatura_c,
			pons: PONS.length
		};
	},
	async pons() {
		return PONS;
	},
	async detalheOnu(_fonte, id): Promise<Onu> {
		const achada = ONUS.find((o) => o.id === id);
		if (!achada) throw new Error(`get_onu: ONU ${id} não existe na demonstração`);
		return achada;
	},
	async onus(_fonte, _olt, pon): Promise<PaginaOnus> {
		const itens = pon ? ONUS.filter((o) => o.slot === pon.slot && o.porta === pon.porta) : ONUS;
		const sem = itens.filter((o) => !o.ultima_queda).length;
		return {
			total: itens.length,
			itens,
			aviso: sem ? `${sem} ONU(s) sem hora de registro informada pelo NE` : null,
			modulo: 'A'
		};
	},
	async buscar(_fonte, criterio, valor): Promise<Busca> {
		if (criterio === 'vlan') {
			throw new Error('indisponível nesta fase: busca por VLAN do cliente (depende do serviço da ONU — Fase 2)');
		}
		const alvo = valor.trim().toLowerCase();
		const itens = ONUS.filter((o) =>
			criterio === 'alias'
				? o.nome.toLowerCase().includes(alvo)
				: o.sn.toLowerCase() === alvo
		);
		if (!itens.length) throw new Error(`não encontrado: ONU com ${criterio.toUpperCase()}`);
		return {
			criterio,
			valor,
			itens,
			aviso: itens.length > 1 ? `ALIAS não é único: ${itens.length} ONUs atendem a este texto` : null,
			modulo: 'A'
		};
	},
	async buscarEmTodas(criterio, valor): Promise<BuscaTodas> {
		if (criterio !== 'sn') {
			throw new Error(`a busca em todas as OLTs é só por SN; para buscar por ${criterio}, escolha a OLT na árvore`);
		}
		const alvo = valor.trim().toLowerCase();
		const itens = ONUS.filter((o) => o.sn.toLowerCase() === alvo);
		const fonte = { id: FONTE.id, rotulo: FONTE.rotulo, host: FONTE.host };
		return {
			criterio,
			valor,
			itens,
			aviso: itens.length ? null : `SN não encontrado na única OLT consultada (${FONTE.rotulo})`,
			modulo: 'A',
			achada_em: itens.length ? fonte : null,
			consultadas: [fonte],
			nao_consultadas: []
		};
	},
	async alarmes(): Promise<Alarme[]> {
		return [
			{
				id: 'alarme-1',
				severidade: 'critical',
				ne: OLT.id,
				objeto: '0/1',
				tipo: 'LOS no ONT',
				primeira: '2026-10-17T14:02:00-03:00',
				ultima: '2026-10-17T14:07:00-03:00',
				ack: false
			}
		];
	},
	// A demonstração **não finge** escrita: mostra a prévia e diz que nada foi enviado.
	async previaEscrita(pedido): Promise<Previa> {
		const alvo = pedido.nome ? `${pedido.sn} — ${pedido.nome} (${pedido.onu})` : `${pedido.sn} (${pedido.onu})`;
		const resumo =
			pedido.tipo === 'reset'
				? `reiniciar a ONU ${alvo} na PON ${pedido.slot}/${pedido.porta}`
				: pedido.tipo === 'descricao'
					? `mudar a descrição de ${alvo}: "${pedido.atual}" → "${pedido.novo}"`
					: pedido.tipo === 'autorizar'
						? `autorizar a ONU ${pedido.sn} na PON ${pedido.slot}/${pedido.porta} (modo ${pedido.modo}${
								pedido.perfil ? `, perfil ${pedido.perfil}` : ''
							})`
						: `desautorizar a ONU ${alvo} da PON ${pedido.slot}/${pedido.porta}`;
		const operacao =
			pedido.tipo === 'reset'
				? 'reset_onu'
				: pedido.tipo === 'descricao'
					? 'set_onu_description'
					: pedido.tipo === 'autorizar'
						? 'authorize_onu'
						: 'deauthorize_onu';
		return {
			token: 'demo0000demo0000',
			token_curto: 'demo0000',
			validade_s: 120,
			operacao,
			alvo: pedido.onu || pedido.sn,
			resumo
		};
	},
	async confirmarEscrita(): Promise<Confirmacao> {
		return {
			ok: false,
			mensagem: '(demonstração) nenhuma escrita foi enviada a um NE',
			id_operacao: null,
			operacao: 'demo',
			aviso_auditoria: null
		};
	},
	async auditoria(): Promise<AuditoriaItem[]> {
		return [];
	},
	async adicionarFonteAoVivo() {
		throw new Error('modo demonstração: cadastro de fonte ao vivo só existe dentro do app');
	},
	async reconectarFonteAoVivo() {
		throw new Error('modo demonstração: cadastro de fonte ao vivo só existe dentro do app');
	},
	async avisosFontes(): Promise<string[]> {
		return [];
	},
	async testarConexao(): Promise<ConectividadeDto> {
		return {
			fonte: FONTE.id,
			modulo: FONTE.modulo,
			alcancou_servidor: true,
			alcancou_ne: true,
			latencia_ms: 3,
			mensagem: '(demonstração) mock em memória: nenhuma conexão de rede foi aberta',
			ressalva:
				'mede a conexão com o servidor AMS; o alcance até a OLT (AMS → NE) é o segundo passo da Fase 2'
		};
	},
	async perfis(_fonte, kind = 'bandwidth'): Promise<PerfilDto[]> {
		return PERFIS.filter((p) => p.tipo === kind);
	},
	async perfil(_fonte, kind, nome): Promise<PerfilDto> {
		const achado = PERFIS.find((p) => p.tipo === kind && p.nome === nome);
		if (!achado) throw new Error(`get_profile: perfil ${nome} não existe na demonstração`);
		return achado;
	},
	// ONU fora do ar não tem leitura: os campos voltam `null` ("não informado").
	async optica(_fonte, onu): Promise<OpticaDto> {
		const achada = ONUS.find((o) => o.id === onu);
		if (!achada) throw new Error(`get_onu_optical: ONU ${onu} não existe na demonstração`);
		const no_ar = achada.estado === 'online';
		return {
			onu,
			ont_idx: `(demo) ${onu}`,
			rx_dbm: no_ar ? -21.4 : null,
			tx_dbm: no_ar ? 2.3 : null,
			temperatura_c: no_ar ? 48.5 : null,
			tensao_v: no_ar ? 3.28 : null,
			laser_bias: no_ar ? 12500 : null,
			olt_rx_dbm: no_ar ? -23.1 : null,
			modulo: FONTE.modulo
		};
	},
	async operacional(_fonte, onu): Promise<OperacionalDto> {
		const achada = ONUS.find((o) => o.id === onu);
		if (!achada) throw new Error(`dados operacionais: ONU ${onu} não existe na demonstração`);
		return {
			onu,
			loss_of_signal: achada.estado.toLowerCase() === 'los',
			loss_of_ack: false,
			loss_of_gem: false,
			ont_disabled: false,
			ont_inactive: false,
			dying_gasp: false,
			distance: null,
			tod_sync: false,
			last_restart_reason: null,
			down_reason: achada.motivo_queda,
			modulo: FONTE.modulo
		};
	},
	async desempenho(_fonte: string, onu: string): Promise<DesempenhoDto> {
		// A demonstração não inventa contador: só diz que não tem.
		throw new Error(`modo demonstração: sem contadores TC medidos para ${onu}`);
	},
	async configFonteAoVivo(): Promise<ConfigFonteAoVivo> {
		throw new Error('modo demonstração: não há cadastro de fonte ao vivo');
	},
	async removerFonteAoVivo() {
		throw new Error('modo demonstração: não há cadastro para remover');
	},
	async removerFonteAms() {
		throw new Error('modo demonstração: não há cadastro para remover');
	},
	async modoAuth(_fonte, onu): Promise<ModoAuthDto> {
		return { onu, modo: 'sn', modulo: FONTE.modulo };
	},
	async exportarInventario(): Promise<InventarioDto> {
		return {
			fonte: FONTE.id,
			modulo: FONTE.modulo,
			caminho: '(demo) inventario.csv',
			linhas: ONUS.length,
			sha256: '(mock) sem arquivo',
			aviso: 'resultado do mock em memória: não é arquivo em disco'
		};
	},
	async massiva(_fonte, _olt, _pon, janelaMin): Promise<Massiva> {
		const c = clusters(janelaMin);
		const comHora = c.reduce((n, g) => n + g.tamanho, 0);
		return {
			janela_min: janelaMin,
			com_hora: comHora,
			sem_hora: ONUS.length - comHora,
			maior_cluster: c.reduce((n, g) => Math.max(n, g.tamanho), 0),
			clusters: c,
			modulo: 'A'
		};
	}
};
