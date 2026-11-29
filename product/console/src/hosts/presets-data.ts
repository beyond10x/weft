// What the section "Start a model on Runpod" of the model gateway page computes (story
// runpod-model-presets): the presets each runpod provider of the control host's GET /weft/providers
// offers, with the price of the GPU type a start would take, and the request and answer of the
// control host's POST /weft/providers/<name>/start. No React here: test/presets.test.ts tests it.

import type { Json } from '../renderer/types.ts';

/** One preset a provider offers: the provider, the preset id, the model and what a start costs now. */
export interface PresetOffer {
  provider: string;
  id: string;
  /** The model as the gateway routes it, `<name>@<version>`. */
  served: string;
  /** The Hugging Face model the pod serves. */
  model: string;
  /** The GPU type a start takes now; null when none is in stock at or under the ceiling. */
  machine: string | null;
  /** That type's price per hour in US dollars; null with no machine. */
  perHr: number | null;
  /** The most the preset may cost per hour, in US dollars. */
  ceiling: number;
}

const num = (v: Json): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const text = (v: Json): string | null => (typeof v === 'string' && v ? v : null);

/** The presets of the Ready runpod providers of an answer of GET /weft/providers, in its order. */
export function presetOffers(body: Json): PresetOffer[] {
  const rows: Json[] = Array.isArray(body?.rows) ? body.rows : [];
  const out: PresetOffer[] = [];
  for (const row of rows) {
    if (row?.adapter !== 'runpod' || row?.state !== 'Ready' || typeof row?.name !== 'string') continue;
    for (const o of Array.isArray(row.offerings) ? row.offerings : []) {
      const price = o?.price;
      const ceiling = num(price?.ceiling_per_hr_usd);
      if (!price || typeof o?.id !== 'string' || ceiling === null) continue;
      const machine = text(price.machine);
      out.push({ provider: row.name, id: o.id, served: text(o.name) ?? o.id, model: text(price.model) ?? '', machine, perHr: machine ? num(price.per_hr_usd) : null, ceiling });
    }
  }
  return out;
}

/** The providers of `offers`, each once, in their order. */
export const offerProviders = (offers: PresetOffer[]): string[] => [...new Set(offers.map((o) => o.provider))];

/** US dollars with two decimals. */
export const usd = (v: number): string => `${v.toFixed(2)} USD/hr`;

/** Whether a start of `offer` would be sent: a GPU type is in stock at or under its ceiling. */
export const startable = (o: PresetOffer): boolean => o.machine !== null && o.perHr !== null && o.perHr <= o.ceiling;

/** What a start of `offer` costs, in one line. */
export function costText(o: PresetOffer): string {
  return startable(o) ? `${usd(o.perHr!)} on ${o.machine}` : `No GPU type in stock at or under ${usd(o.ceiling)}`;
}

/** The path of the start below the control host's base, `providers/<name>/start`. */
export const startPath = (o: PresetOffer): string => `providers/${encodeURIComponent(o.provider)}/start`;

/** The body of the start: the preset's id only. */
export const startBody = (o: PresetOffer): string => JSON.stringify({ preset: o.id });

/** The fixture key of a start's recorded answer. */
export const startKey = (o: PresetOffer): string => `${o.provider}/${o.id}`;

/** The answer to a start in one line: the pod, its GPU and price, or the refusal with the prices read. */
export function startText(status: number, body: Json): string {
  if (status === 201 && typeof body?.pod === 'string') {
    const price = num(body.per_hr_usd);
    return `Started pod ${body.pod} on ${body.gpu ?? 'its GPU'}${price === null ? '' : ` at ${usd(price)}`}; ${body.model ?? 'the model'} is a pod of ${body.provider ?? 'the provider'}`;
  }
  const refused = typeof body?.refused === 'string' ? body.refused : `The control host answered ${status}`;
  return status ? `${status}: ${refused}` : refused;
}
