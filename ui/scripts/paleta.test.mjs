// Cobertura de atalho (SPEC §7.3): toda operação do manifesto/canônica tem entrada na paleta,
// com tela ou motivo declarado. As listas são lidas do núcleo (só leitura), nunca copiadas aqui.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import { ROTAS, destinoDe, filtrarItens, itensDaPaleta, moverSelecao } from '../src/lib/paleta.ts';

const ler = (p) => readFileSync(new URL(p, import.meta.url), 'utf8');

const opsRs = ler('../../crates/domain/src/ops.rs');
const canonicas = [...opsRs.matchAll(/CanonicalOp\s*\{\s*n:\s*(\d+),\s*id:\s*"([^"]+)"/g)].map(
	(m) => ({ n: Number(m[1]), id: m[2] })
);
// `n` é sequencial: se o regex perder uma linha, a conta não fecha.
assert.ok(canonicas.length > 0, 'nenhuma operação lida de ops.rs');
assert.equal(canonicas.length, Math.max(...canonicas.map((o) => o.n)), 'leitura de ops.rs incompleta');

const toml = ler('../../crates/domain/capabilities.toml');
const manifesto = Object.fromEntries(
	[...toml.matchAll(/^\[operations\.(?:"([^"]+)"|(\w+))\]\s*\r?\nlevel\s*=\s*"(\w+)"/gm)].map(
		(m) => [m[1] ?? m[2], { nivel: m[3] }]
	)
);
assert.equal(
	Object.keys(manifesto).length,
	[...toml.matchAll(/^\[operations\./gm)].length,
	'leitura do manifesto incompleta'
);

const ids = canonicas.map((o) => o.id);
const faltam = ids.filter((id) => !ROTAS[id]);
assert.deepEqual(faltam, [], `operações sem entrada na paleta: ${faltam.join(', ')}`);
const sobram = Object.keys(ROTAS).filter((id) => !ids.includes(id));
assert.deepEqual(sobram, [], `rotas de operação que não existe: ${sobram.join(', ')}`);
for (const [id, r] of Object.entries(ROTAS)) {
	assert.ok(r.tela || r.motivo, `${id}: sem tela e sem motivo`);
}

const operacoes = canonicas.map((o) => ({
	...o,
	destrutiva: false,
	evidencias: { A: id_no_manifesto(o.id), B: '—', C: '—', D: '—' }
}));
function id_no_manifesto(id) {
	return manifesto[id] ? 'E' : '—';
}
const itens = itensDaPaleta(operacoes, manifesto);
for (const id of Object.keys(manifesto)) {
	const item = itens.find((i) => i.id === id);
	assert.ok(item, `${id}: fora da paleta`);
	assert.ok(['read_only', 'read_write', 'experimental'].includes(item.nivel), `${id}: sem nível`);
}

// atalho morto: quem promete foco precisa de um `data-op` na tela
const tela = ler('../src/routes/+page.svelte');
for (const [id, r] of Object.entries(ROTAS)) {
	if (!r.foco) continue;
	const re = new RegExp(`data-op=(?:"${id}"|\\{[^}]*'${id}'[^}]*\\})`);
	assert.match(tela, re, `${id}: rota promete foco, mas +page.svelte não tem data-op`);
}
assert.match(tela, /paleta\?\.alternar\(\)/, 'Ctrl+K não abre a paleta');
assert.doesNotMatch(tela, /Ctrl\+K ainda não existe/);

// destino
const tudo = { temFonte: true, temOlt: true, temPon: true, temOnu: true, temServidorAms: true, aoVivo: false };
const nada = { temFonte: false, temOlt: false, temPon: false, temOnu: false, temServidorAms: false, aoVivo: false };
assert.deepEqual(destinoDe('get_onu_optical', tudo), { ok: true, tela: 'onu', foco: true });
assert.equal(destinoDe('get_onu_optical', nada).ok, false);
assert.equal(destinoDe('add_service', tudo).ok, false);
assert.equal(destinoDe('set_source_credentials', nada).ok, true);
assert.match(destinoDe('reset_onu', { ...tudo, aoVivo: true }).motivo, /ao vivo/);
assert.equal(destinoDe('list_onus', { ...tudo, moduloNaoServe: 'só em C' }).motivo, 'só em C');
assert.equal(destinoDe('inexistente', tudo).ok, false);

// busca e teclado
const achar = (t) => filtrarItens(itens, t).map((i) => i.id);
assert.ok(achar('optica').includes('get_onu_optical'), 'busca sem acento');
assert.ok(achar('onu reset').includes('reset_onu'));
assert.ok(achar('experimental').every((id) => manifesto[id].nivel === 'experimental'));
assert.equal(achar('').length, canonicas.length);
assert.deepEqual(achar('zzz'), []);
assert.equal(moverSelecao(0, 'ArrowUp', 3), 2);
assert.equal(moverSelecao(2, 'ArrowDown', 3), 0);
assert.equal(moverSelecao(1, 'End', 3), 2);
assert.equal(moverSelecao(1, 'Home', 3), 0);
assert.equal(moverSelecao(0, 'ArrowDown', 0), 0);

console.log(
	`  ok  paleta: ${canonicas.length} operações canônicas, ${Object.keys(manifesto).length} no manifesto`
);
