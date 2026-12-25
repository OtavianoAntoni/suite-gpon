// Paleta de comandos (Ctrl+K): lógica pura, testada em `scripts/paleta.test.mjs`.
//
// A lista de operações, o nível e a evidência vêm do núcleo (`operacoes_canonicas` e
// `manifesto_capacidades`). Aqui mora só o que é da tela: o nome em português e para onde ir.

import type { Modulo, Operacao } from './ipc';

/** `fonte` = nó da fonte na árvore; `busca` = campo do topo; `servidor` = botão "+ Servidor". */
export type Tela =
	| 'inventario'
	| 'fonte'
	| 'olt'
	| 'pon'
	| 'onu'
	| 'busca'
	| 'perfis'
	| 'alarmes'
	| 'ams'
	| 'servidor';

export interface Rota {
	nome: string;
	/** `null` = não há tela; `motivo` diz por quê. */
	tela: Tela | null;
	/** Há um elemento `data-op="<id>"` que recebe o foco. Nada é clicado. */
	foco?: boolean;
	escrita?: boolean;
	motivo?: string;
}

const semTela = (nome: string, motivo = 'ainda não há tela para esta operação nesta versão'): Rota => ({
	nome,
	tela: null,
	motivo
});

export const ROTAS: Record<string, Rota> = {
	list_sources: { nome: 'listar fontes', tela: 'inventario' },
	test_connectivity: { nome: 'testar conexão', tela: 'fonte', foco: true },
	list_olts: { nome: 'listar OLTs', tela: 'fonte' },
	get_olt_info: { nome: 'detalhe da OLT', tela: 'olt', foco: true },
	list_pon_ports: { nome: 'listar portas PON', tela: 'olt' },
	list_onus: { nome: 'listar ONUs da PON', tela: 'pon', foco: true },
	find_onu_by_sn: { nome: 'buscar ONU por SN', tela: 'busca', foco: true },
	get_onu: { nome: 'detalhe da ONU', tela: 'onu', foco: true },
	get_onu_optical: { nome: 'óptica da ONU', tela: 'onu', foco: true },
	get_onu_auth_mode: { nome: 'modo de autenticação da ONU', tela: 'onu', foco: true },
	list_onu_register_history: semTela('histórico de registro de ONUs'),
	list_profiles: { nome: 'listar perfis', tela: 'perfis', foco: true },
	get_profile: { nome: 'detalhe do perfil (clique no nome na lista)', tela: 'perfis' },
	list_services: semTela('serviços da ONU'),
	list_alarms: { nome: 'alarmes ativos', tela: 'alarmes' },
	'ack_alarm/clear_alarm': semTela(
		'reconhecer / limpar alarme',
		'a tela de alarmes é só leitura nesta versão'
	),
	get_performance: { nome: 'contadores TC da ONU (intervalo corrente)', tela: 'onu', foco: true },
	'list_tasks/get_task': semTela(
		'tarefas do NE',
		'não há tela; o painel "tarefas" do rodapé é o registro desta sessão, não as tarefas do NE'
	),
	export_inventory: { nome: 'exportar inventário', tela: 'fonte', foco: true },
	download_backup: semTela('baixar backup'),
	authorize_onu: { nome: 'autorizar ONU', tela: 'pon', foco: true, escrita: true },
	deauthorize_onu: { nome: 'desautorizar ONU', tela: 'onu', foco: true, escrita: true },
	reset_onu: { nome: 'reiniciar ONU', tela: 'onu', foco: true, escrita: true },
	set_onu_description: { nome: 'editar descrição da ONU', tela: 'onu', foco: true, escrita: true },
	'create_profile/delete_profile/apply_profile': semTela('criar / apagar / aplicar perfil'),
	add_service: semTela('adicionar serviço'),
	remove_service: semTela('remover serviço'),
	upgrade_ont_firmware: semTela('atualizar firmware da ONT'),
	batch_upgrade: semTela('atualização de firmware em lote'),
	'backup_ne/restore_ne': semTela('backup / restauração do NE'),
	discover_ne: { nome: 'OLTs do domínio no servidor AMS', tela: 'ams' },
	set_source_credentials: { nome: 'credenciais de fonte / servidor', tela: 'servidor', foco: true },
	cancel_task: semTela('cancelar tarefa')
};

export interface Contexto {
	temFonte: boolean;
	temOlt: boolean;
	temPon: boolean;
	temOnu: boolean;
	temServidorAms: boolean;
	aoVivo: boolean;
	/** Mensagem quando o módulo da fonte selecionada não serve a operação. */
	moduloNaoServe?: string;
}

export type Destino = { ok: true; tela: Tela; foco: boolean } | { ok: false; motivo: string };

const EXIGE: Partial<Record<Tela, [keyof Contexto, string]>> = {
	fonte: ['temFonte', 'selecione uma fonte na árvore primeiro'],
	busca: ['temFonte', 'a busca do topo precisa de um servidor NM ou de uma fonte na árvore'],
	perfis: ['temFonte', 'selecione uma fonte na árvore primeiro'],
	alarmes: ['temFonte', 'selecione uma fonte na árvore primeiro'],
	olt: ['temOlt', 'selecione uma OLT na árvore primeiro'],
	pon: ['temPon', 'selecione uma PON na árvore primeiro'],
	onu: ['temOnu', 'abra uma ONU primeiro (tabela da PON ou busca por SN)'],
	ams: ['temServidorAms', 'escolha ou cadastre um servidor AMS no topo primeiro']
};

/** Para onde a operação leva agora, ou por que não leva. */
export function destinoDe(id: string, ctx: Contexto): Destino {
	const rota = ROTAS[id];
	if (!rota) return { ok: false, motivo: 'operação sem rota declarada nesta versão da tela' };
	if (!rota.tela) return { ok: false, motivo: rota.motivo ?? 'sem tela' };
	const usaFonte = !['inventario', 'ams', 'servidor'].includes(rota.tela);
	if (usaFonte && ctx.temFonte && ctx.moduloNaoServe) return { ok: false, motivo: ctx.moduloNaoServe };
	const exige = EXIGE[rota.tela];
	// a barra do topo também busca só com o servidor AMS
	const buscaNoAms = rota.tela === 'busca' && ctx.temServidorAms;
	if (exige && !ctx[exige[0]] && !buscaNoAms) return { ok: false, motivo: exige[1] };
	if (rota.escrita && ctx.aoVivo)
		return { ok: false, motivo: 'escrita desligada em fonte ao vivo nesta versão' };
	return { ok: true, tela: rota.tela, foco: !!rota.foco };
}

export interface ItemPaleta {
	id: string;
	n: number;
	nome: string;
	destrutiva: boolean;
	/** Nível do manifesto do módulo A; `null` = a operação não está no manifesto. */
	nivel: string | null;
	/** Módulos com alguma evidência (glifo diferente de `—`). */
	modulos: { tag: Modulo; glifo: string }[];
}

export function itensDaPaleta(
	operacoes: Operacao[],
	manifesto: Record<string, { nivel: string }>
): ItemPaleta[] {
	return operacoes.map((op) => ({
		id: op.id,
		n: op.n,
		nome: ROTAS[op.id]?.nome ?? op.id,
		destrutiva: op.destrutiva,
		nivel: manifesto[op.id]?.nivel ?? null,
		modulos: (Object.keys(op.evidencias) as Modulo[])
			.filter((m) => op.evidencias[m] !== '—')
			.map((tag) => ({ tag, glifo: op.evidencias[tag] }))
	}));
}

const normalizar = (s: string) =>
	s
		.normalize('NFD')
		.replace(/\p{Diacritic}/gu, '')
		.toLowerCase();

/** Todas as palavras digitadas precisam aparecer no nome, no id ou no nível (sem acento). */
export function filtrarItens(itens: ItemPaleta[], termo: string): ItemPaleta[] {
	const palavras = normalizar(termo).split(/\s+/).filter(Boolean);
	return itens.filter((i) => {
		const alvo = normalizar(`${i.nome} ${i.id} ${i.id.replaceAll('_', ' ')} ${i.nivel ?? ''}`);
		return palavras.every((p) => alvo.includes(p));
	});
}

/** Índice selecionado após ↑ ↓ Home End; a lista dá a volta. */
export function moverSelecao(atual: number, tecla: string, total: number): number {
	if (!total) return 0;
	if (tecla === 'ArrowDown') return (atual + 1) % total;
	if (tecla === 'ArrowUp') return (atual - 1 + total) % total;
	if (tecla === 'Home') return 0;
	if (tecla === 'End') return total - 1;
	return atual;
}
