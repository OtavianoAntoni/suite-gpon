/**
 * Árvore do inventário AMS (Rack > Subrack > Slot/LT > PON > ONU), espelhando a do laboratório.
 * Função pura: LT/PON e o estado da PON vêm prontos de `lista.lts` (núcleo); aqui só se agrupa.
 * Só `import type`: o teste carrega este arquivo direto no Node (strip de tipos).
 */
import type { OntDaOltAms, OntsDaOltAms } from './ipc';

export type OnuAms = OntDaOltAms & { indice: number };
export type PonAmsArvore = {
	pon: number;
	estado: 'com_onus' | 'sem_onu' | 'nao_carregada';
	onus: OnuAms[];
};
export type SlotAmsArvore = { slot: number; pons: PonAmsArvore[] };
export type SubrackAmsArvore = { subrack: number; slots: SlotAmsArvore[] };
export type RackAmsArvore = { rack: number; subracks: SubrackAmsArvore[] };

/**
 * Rack/subrack de uma PON: o `friendlyName` nem sempre existe. Vale o único valor informado pelas
 * ONUs dela; nenhum (inclusive PON vazia) ou valores divergentes → 1 (o 5520 medido é 1/1:
 * `moid` com `rackNr=1/subrackNr=1`).
 */
function posicaoDaPon(valores: (number | null)[]): number {
	const informados = new Set(valores.filter((v) => v !== null));
	const [unico] = informados;
	return informados.size === 1 ? unico : 1;
}

/** Filho de `mapa` na chave, criado na primeira vez. */
function obter<V>(mapa: Map<number, V>, chave: number, criar: () => V): V {
	let v = mapa.get(chave);
	if (v === undefined) mapa.set(chave, (v = criar()));
	return v;
}

const emOrdem = <V>(mapa: Map<number, V>) => [...mapa].sort(([a], [b]) => a - b);

/** Agrupa as ONUs em Rack > Subrack > Slot(LT) > PON > ONU, na ordem crescente. */
export function hierarquiaAms(lista: OntsDaOltAms): {
	raizes: RackAmsArvore[];
	semPosicao: OnuAms[];
} {
	const onu = (i: number): OnuAms => ({ ...lista.onts[i], indice: i });
	const racks = new Map<number, Map<number, Map<number, PonAmsArvore[]>>>();

	for (const { lt, pons } of lista.lts) {
		for (const { pon, estado, onts } of pons) {
			const onus = onts.map(onu);
			const rack = posicaoDaPon(onus.map((o) => o.rack));
			const subrack = posicaoDaPon(onus.map((o) => o.subrack));
			const subracks = obter(racks, rack, () => new Map<number, Map<number, PonAmsArvore[]>>());
			const slots = obter(subracks, subrack, () => new Map<number, PonAmsArvore[]>());
			obter(slots, lt, (): PonAmsArvore[] => []).push({ pon, estado, onus });
		}
	}

	const raizes = emOrdem(racks).map(([rack, subracks]) => ({
		rack,
		subracks: emOrdem(subracks).map(([subrack, slots]) => ({
			subrack,
			slots: emOrdem(slots).map(([slot, pons]) => ({
				slot,
				pons: pons.sort((a, b) => a.pon - b.pon)
			}))
		}))
	}));

	return { raizes, semPosicao: lista.sem_posicao.map(onu) };
}

/** Caminho físico curto da PON, ex.: "1/1/1/1" (rack/subrack/lt/pon). */
export function caminhoPonAms(rack: number, subrack: number, lt: number, pon: number): string {
	return `${rack}/${subrack}/${lt}/${pon}`;
}
