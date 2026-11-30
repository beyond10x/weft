// The section "Start a model on Runpod" of the model gateway page (story runpod-model-presets):
// what src/hosts/presets-data.ts computes from the control host's GET /weft/providers and the
// answers of its POST /weft/providers/<name>/start. The rows are those of the recorded control host
// (e2e/live-stub.ts).

import { describe, expect, it } from 'vitest';
import { costText, offerProviders, presetOffers, startBody, startKey, startPath, startText, startable } from '../src/hosts/presets-data.ts';
import { PRESET_STARTED, PROVIDERS } from '../e2e/live-stub.ts';

describe('the presets of the runpod providers', () => {
  const offers = presetOffers({ rows: PROVIDERS });

  it('lists the priced offerings of Ready runpod providers only, with their cost', () => {
    expect(offers.map((o) => `${o.provider}/${o.id}`)).toEqual(['rec-preset-cloud/rec-preset-a', 'rec-preset-cloud/rec-preset-b']);
    expect(offerProviders(offers)).toEqual(['rec-preset-cloud']);
    const [a, b] = offers;
    expect(a).toEqual({ provider: 'rec-preset-cloud', id: 'rec-preset-a', served: 'rec-chat@fp8', model: 'Rec/Chat-FP8', machine: 'rec-gpu-48', perHr: 0.59, ceiling: 2 });
    expect(costText(a)).toBe('0.59 USD/hr on rec-gpu-48');
    expect(startable(a)).toBe(true);
    expect(costText(b)).toBe('No GPU type in stock at or under 2.00 USD/hr');
    expect(startable(b)).toBe(false);
  });

  it('takes no provider that is not Ready, not runpod, or offers no price', () => {
    const rows = [
      { ...PROVIDERS[2], state: 'Failing' },
      { ...PROVIDERS[2], adapter: 'claude' },
      PROVIDERS[1],
      { ...PROVIDERS[2], offerings: [{ contract: 'model_endpoint', id: 'x', name: 'x', price: { model: 'm', machine: 'g', per_hr_usd: 2.5, ceiling_per_hr_usd: 2 } }] },
    ];
    const got = presetOffers({ rows });
    expect(got.map((o) => o.id)).toEqual(['x']);
    expect(startable(got[0])).toBe(false);
    expect(presetOffers(undefined)).toEqual([]);
  });

  it('sends the preset id only, to the provider\'s start', () => {
    const [a] = offers;
    expect(startPath(a)).toBe('providers/rec-preset-cloud/start');
    expect(startBody(a)).toBe('{"preset":"rec-preset-a"}');
    expect(startKey(a)).toBe('rec-preset-cloud/rec-preset-a');
    expect(startPath({ ...a, provider: 'a/b' })).toBe('providers/a%2Fb/start');
  });

  it('reads the answer of a start: the pod, or the refusal', () => {
    expect(startText(201, PRESET_STARTED)).toBe('Started pod rec-pod-7 on rec-gpu-48 at 0.59 USD/hr; rec-chat@fp8 is a pod of rec-preset-cloud');
    expect(startText(409, { refused: 'no GPU type of preset rec-preset-a is in stock at or under 2.00 USD/hr: rec-gpu-48 out of stock', reason: 'no-gpu-under-ceiling' }))
      .toBe('409: no GPU type of preset rec-preset-a is in stock at or under 2.00 USD/hr: rec-gpu-48 out of stock');
    expect(startText(502, undefined)).toBe('502: The control host answered 502');
  });
});
