// Teste da árvore do inventário AMS: erro aqui põe a ONU na PON errada.
// Importa o `.ts` direto, sem cópia da lógica: `node --experimental-strip-types` (Node 22 do host).

import assert from 'node:assert/strict';

import { caminhoPonAms, hierarquiaAms } from '../src/lib/ams-arvore.ts';

const ont = (serial, extra = {}) => ({
	moid: null,
	nome_amigavel: null,
	rack: null,
	subrack: null,
	lt: null,
	pon: null,
	ont: null,
	serial,
	alias1: null,
	alias2: null,
	loc_id: null,
	...extra
});
const pon = (n, onts = [], estado = onts.length ? 'com_onus' : 'sem_onu') => ({
	pon: n,
	estado,
	onts
});
const lista = (onts, lts, extra = {}) => ({
	origem: 'AMS',
	ne_id: 81,
	olt: 'OLT-TESTE',
	onts,
	lts,
	sem_posicao: [],
	lt_pelo_slot: false,
	no_teto: false,
	bytes: 0,
	...extra
});
/** Árvore achatada: "rack/subrack/lt/pon estado serial,serial". */
const linhas = ({ raizes }) =>
	raizes.flatMap((r) =>
		r.subracks.flatMap((s) =>
			s.slots.flatMap((l) =>
				l.pons.map((p) =>
					[
						caminhoPonAms(r.rack, s.subrack, l.slot, p.pon),
						p.estado,
						p.onus.map((o) => o.serial).join(',')
					]
						.join(' ')
						.trim()
				)
			)
		)
	);

let casos = 0;
const caso = (nome, fn) => {
	fn();
	casos++;
	console.log(`  ok  ${nome}`);
};

caso('caminho curto da PON', () => {
	assert.equal(caminhoPonAms(1, 1, 2, 16), '1/1/2/16');
});

caso('lista vazia', () => {
	assert.deepEqual(hierarquiaAms(lista([], [])), { raizes: [], semPosicao: [] });
});

caso('1 LT, 2 PONs (2 ONUs e sem_onu), com índice; rack/subrack nulos → 1/1', () => {
	const h = hierarquiaAms(lista([ont('A'), ont('B')], [{ lt: 1, pons: [pon(1, [0, 1]), pon(2)] }]));
	assert.deepEqual(linhas(h), ['1/1/1/1 com_onus A,B', '1/1/1/2 sem_onu']);
	assert.deepEqual(
		h.raizes[0].subracks[0].slots[0].pons[0].onus,
		[ont('A'), ont('B')].map((o, indice) => ({ ...o, indice }))
	);
});

caso('rack/subrack preenchidos são respeitados, mesmo com parte nula', () => {
	const onts = [ont('A', { rack: 2, subrack: 3 }), ont('B')];
	const h = hierarquiaAms(lista(onts, [{ lt: 4, pons: [pon(5, [0, 1])] }]));
	assert.deepEqual(linhas(h), ['2/3/4/5 com_onus A,B']);
});

caso('rack/subrack divergentes na mesma PON → 1/1', () => {
	const onts = [ont('A', { rack: 2, subrack: 3 }), ont('B', { rack: 4, subrack: 5 })];
	const h = hierarquiaAms(lista(onts, [{ lt: 1, pons: [pon(1, [0, 1])] }]));
	assert.deepEqual(linhas(h), ['1/1/1/1 com_onus A,B']);
});

caso('estado e LT/PON vêm de lista.lts, com ou sem lt_pelo_slot/no_teto', () => {
	// `lt`/`pon` da ONT de propósito diferentes da árvore do núcleo.
	const onts = [ont('A', { lt: 9, pon: 9 })];
	const lts = [{ lt: 1, pons: [pon(1, [0]), pon(2, [], 'nao_carregada')] }];
	for (const extra of [{}, { lt_pelo_slot: true, no_teto: true }]) {
		assert.deepEqual(linhas(hierarquiaAms(lista(onts, lts, extra))), [
			'1/1/1/1 com_onus A',
			'1/1/1/2 nao_carregada'
		]);
	}
});

caso('sem_posicao cai em semPosicao, na ordem', () => {
	const h = hierarquiaAms(
		lista([ont('A'), ont('B'), ont('C')], [{ lt: 1, pons: [pon(1, [1])] }], {
			sem_posicao: [0, 2]
		})
	);
	assert.deepEqual(
		h.semPosicao.map((o) => [o.indice, o.serial]),
		[
			[0, 'A'],
			[2, 'C']
		]
	);
});

caso('ordem crescente de rack/subrack/lt/pon; ONUs na ordem de `onts`; não muta a entrada', () => {
	const onts = [ont('A'), ont('B'), ont('R2', { rack: 2, subrack: 1 })];
	const entrada = lista(onts, [
		{ lt: 10, pons: [pon(2), pon(1, [1, 0])] },
		{ lt: 3, pons: [pon(1, [2])] },
		{ lt: 2, pons: [pon(16), pon(3)] }
	]);
	const antes = structuredClone(entrada);
	assert.deepEqual(linhas(hierarquiaAms(entrada)), [
		'1/1/2/3 sem_onu',
		'1/1/2/16 sem_onu',
		'1/1/10/1 com_onus B,A',
		'1/1/10/2 sem_onu',
		'2/1/3/1 com_onus R2'
	]);
	assert.deepEqual(entrada, antes);
});

console.log(`  ok  árvore do AMS (${casos} casos)`);
