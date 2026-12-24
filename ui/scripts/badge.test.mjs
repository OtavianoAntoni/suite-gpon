// Auditoria do selo de origem (SPEC §7.3): dado de módulo na tela precisa de `origem(...)`.
//
// Regra, sobre a AST de todo `.svelte` de `src`:
//   - `<table>`, `<dl>`, `{#each}` de dado e qualquer leitura de `.dto` precisam estar dentro de um
//     elemento `data-resultado` ou `data-sem-modulo="motivo"`;
//   - em `data-resultado`, o `{@render origem(...)}` tem de aparecer sempre que o dado aparecer
//     (mesmo ramo de `{#if}` ou um ramo acima).

import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { parse } from 'svelte/compiler';

const BLOCOS = new Set(['IfBlock', 'EachBlock', 'AwaitBlock', 'KeyBlock', 'SnippetBlock']);

function auditar(fonte, arquivo) {
	const ast = parse(fonte, { modern: true });
	const achados = [];
	const regioes = [];
	const dados = [];
	const texto = (n) => fonte.slice(n.start, n.end);

	function andar(no, regiao, ramos) {
		if (Array.isArray(no)) {
			for (const f of no) andar(f, regiao, ramos);
			return;
		}
		if (!no || typeof no.type !== 'string') return;

		if (no.type === 'RegularElement') {
			const marca = no.attributes.find(
				(a) => a.name === 'data-resultado' || a.name === 'data-sem-modulo'
			);
			if (marca) {
				const motivo = Array.isArray(marca.value) ? marca.value[0]?.data : undefined;
				assert.ok(motivo?.trim(), `${arquivo}: ${marca.name} sem valor`);
				regiao = { isenta: marca.name === 'data-sem-modulo', selos: [] };
				regioes.push(regiao);
			}
			if (no.name === 'table' || no.name === 'dl') dados.push({ no, regiao, ramos, o: `<${no.name}>` });
		}
		if (no.type === 'RenderTag' && /^origem\s*\(/.test(texto(no.expression))) {
			regiao?.selos.push(ramos);
		}
		// lista literal ou constante em MAIÚSCULAS é opção de tela, não dado lido
		if (no.type === 'EachBlock' && !/^(\[|[A-Z_]+\b)/.test(texto(no.expression))) {
			dados.push({ no, regiao, ramos, o: `{#each ${texto(no.expression)}}` });
		}
		if (['ExpressionTag', 'ConstTag', 'HtmlTag'].includes(no.type) && /\.dto\b/.test(texto(no))) {
			dados.push({ no, regiao, ramos, o: texto(no) });
		}

		for (const [chave, filho] of Object.entries(no)) {
			if (!filho || typeof filho !== 'object') continue;
			// cada ramo de um bloco (consequent/alternate/body/…) é um caminho próprio
			const proximo =
				BLOCOS.has(no.type) && filho.type === 'Fragment' ? [...ramos, `${no.start}:${chave}`] : ramos;
			if (Array.isArray(filho) || typeof filho.type === 'string') andar(filho, regiao, proximo);
		}
	}
	andar(ast.fragment, null, []);

	for (const d of dados) {
		const linha = fonte.slice(0, d.no.start).split('\n').length;
		const onde = `${arquivo}:${linha} ${d.o.replace(/\s+/g, ' ').slice(0, 60)}`;
		if (!d.regiao) achados.push(`${onde} → fora de data-resultado / data-sem-modulo`);
		else if (!d.regiao.isenta && !d.regiao.selos.some((s) => s.every((r, i) => d.ramos[i] === r)))
			achados.push(`${onde} → aparece sem origem(...)`);
	}
	return { achados, dados: dados.length, regioes: regioes.length };
}

// a auditoria precisa falhar quando deve
const ruim = (m) => auditar(m, 'exemplo').achados.length;
assert.equal(ruim('<table></table>'), 1);
assert.equal(ruim('<section data-resultado="x"><table></table></section>'), 1);
assert.equal(ruim('<div data-resultado="x">{#if a}{@render origem(m)}{/if}<dl></dl></div>'), 1);
assert.equal(ruim('{#each linhas as l}<p>{l}</p>{/each}'), 1);
assert.equal(ruim('<p>{c.dto.mensagem}</p>'), 1);
assert.equal(
	ruim('<div data-resultado="x"><b data-resultado="y">{@render origem(m)}</b><dl></dl></div>'),
	1
);
assert.equal(ruim('<div data-resultado="x">{@render origem(m)}{#if a}<dl></dl>{/if}</div>'), 0);
assert.equal(ruim('<div data-sem-modulo="registro local"><table></table></div>'), 0);

const src = new URL('../src/', import.meta.url);
const arquivos = readdirSync(src, { recursive: true })
	.map((p) => p.replaceAll('\\', '/'))
	.filter((p) => p.endsWith('.svelte'));
assert.ok(arquivos.includes('routes/+page.svelte'));

const problemas = [];
let blocos = 0;
for (const a of arquivos) {
	const r = auditar(readFileSync(fileURLToPath(new URL(a, src)), 'utf8'), a);
	problemas.push(...r.achados);
	blocos += r.dados;
}
assert.ok(blocos > 0, 'a auditoria não achou nenhum bloco de dado');
assert.equal(problemas.length, 0, `selo de origem faltando:\n  ${problemas.join('\n  ')}`);

console.log(`  ok  selo de origem: ${blocos} blocos de dado em ${arquivos.length} arquivos`);
