// The section "Start a model on Runpod" of the operator console's page model_gateway (story
// runpod-model-presets): pick the runpod provider, then the model with its cost, then OK. The
// models are the presets each runpod provider of the control host's GET /weft/providers offers,
// each with the price of the GPU type a start takes now; OK sends POST /weft/providers/<name>/start
// with the preset's id only, so nothing but a preset of the catalogue the provider offers can be
// started from here (the control host refuses any other). A preset with no GPU type in stock at or
// under its ceiling cannot be picked. In fixture mode the answer of the start comes from the
// fixture's `control.starts`, per <provider>/<preset>.

import { useId, useMemo, useState } from 'react';
import { useApp } from '../renderer/runtime.tsx';
import type { HostComponent } from '../renderer/runtime.tsx';
import { callerHeader, readLiveConfig } from '../renderer/live.ts';
import { Button, EmptyState } from '../ui/kit.tsx';
import type { Json } from '../renderer/types.ts';
import { Answered, PROVIDER_READER, useAnswer } from './gateway.tsx';
import { costText, offerProviders, presetOffers, startBody, startKey, startPath, startText, startable, usd } from './presets-data.ts';
import type { PresetOffer } from './presets-data.ts';

type Start = { kind: 'idle' } | { kind: 'sending' } | { kind: 'done'; ok: boolean; text: string };

/** Sends the start of `offer` to the control host, or answers it from the fixture. */
async function sendStart(offer: PresetOffer, fixture: Json, model: Parameters<typeof callerHeader>[0], actor: Parameters<typeof callerHeader>[2]): Promise<{ ok: boolean; text: string }> {
  const live = readLiveConfig();
  if (!live) {
    const recorded = fixture?.starts?.[startKey(offer)];
    if (!recorded || typeof recorded.status !== 'number') return { ok: false, text: `No fixture answers the start of ${startKey(offer)}.` };
    return { ok: recorded.status === 201, text: startText(recorded.status, recorded.body) };
  }
  try {
    const res = await fetch(`${live.base}${startPath(offer)}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', accept: 'application/json', 'X-Weft-Caller': callerHeader(model, PROVIDER_READER, actor) },
      body: startBody(offer),
    });
    let body: Json;
    try {
      body = JSON.parse(await res.text());
    } catch {
      body = undefined;
    }
    return { ok: res.status === 201, text: startText(res.status, body) };
  } catch {
    return { ok: false, text: 'The control host is unreachable' };
  }
}

/** The runpod provider, then a preset with its cost, then OK. */
const RunpodPresets: HostComponent = () => {
  const app = useApp();
  const answer = useAnswer('control', '/providers');
  const id = useId();
  const [provider, setProvider] = useState<string | undefined>(undefined);
  const [picked, setPicked] = useState<string | undefined>(undefined);
  const [start, setStart] = useState<Start>({ kind: 'idle' });
  const offers = useMemo(() => (answer.state === 'ready' ? presetOffers(answer.body) : []), [answer]);
  const providers = offerProviders(offers);
  const current = provider && providers.includes(provider) ? provider : providers[0];
  const shown = offers.filter((o) => o.provider === current);
  const chosen = shown.find((o) => o.id === picked && startable(o));
  const ok = async () => {
    if (!chosen) return;
    setStart({ kind: 'sending' });
    const done = await sendStart(chosen, app.bundle.hosts?.ModelGateway?.control, app.bundle.model, app.actor);
    setStart({ kind: 'done', ...done });
  };
  return (
    <Answered part="control" path="/weft/providers" answer={answer}>
      {() => (offers.length ? (
        <div className="form rp-presets">
          <label className="form-field">
            <span className="form-label">Provider</span>
            <select value={current} onChange={(e) => { setProvider(e.target.value); setPicked(undefined); setStart({ kind: 'idle' }); }}>
              {providers.map((p) => <option key={p} value={p}>{p}</option>)}
            </select>
          </label>
          <fieldset className="form-field rp-models">
            <legend className="form-label">Model</legend>
            <div className="radios">
              {shown.map((o) => (
                <label key={o.id} className="rp-model">
                  <input type="radio" name={`${id}-model`} value={o.id} checked={picked === o.id} disabled={!startable(o)} onChange={() => { setPicked(o.id); setStart({ kind: 'idle' }); }} />
                  <span>
                    <code className="gw-code">{o.served}</code> <span className="muted">{o.model}</span>
                    <br />
                    {costText(o)} · ceiling {usd(o.ceiling)}
                  </span>
                </label>
              ))}
            </div>
          </fieldset>
          {chosen ? (
            <p className="rp-summary">
              Starts one pod of <code className="gw-code">{chosen.served}</code> on {chosen.machine} at {usd(chosen.perHr!)} on Runpod's secure cloud. It costs money while it runs.
            </p>
          ) : (
            <p className="muted rp-summary">Pick a model to see what it costs.</p>
          )}
          <div>
            <Button kind="primary" onClick={ok} disabled={!chosen || start.kind === 'sending'}>OK</Button>
          </div>
          <p role="status" className={`gw-probe-answer${start.kind === 'done' && !start.ok ? ' gw-probe-bad' : ''}`}>
            {start.kind === 'sending' ? 'Starting…' : start.kind === 'done' ? start.text : ''}
          </p>
        </div>
      ) : <EmptyState message="No runpod provider offers a preset: name the presets in its settings.presets." />)}
    </Answered>
  );
};

export const presetHosts: Record<string, HostComponent> = { RunpodPresets };
