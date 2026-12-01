// Réglages › Machines: the other computers sessions can run on (a Raspberry Pi on the network, a VPS over Tailscale) by
// SSH. Each with how its link is doing, its working folders, and the pairing (the command to paste on it, then the
// fingerprint of its host key to compare) that has to be done once. The server does the rest (server/machines.ts).
import { useState } from 'react';
import type { Machine, MachineLinkState, MachineNetwork } from '../../shared/machines.ts';
import { t } from '../i18n/index.ts';
import {
  asksNewHostKey, backToCommand, closePairing, linkOf, machineProblem, parseRoots, startScan, useMachines,
  type MachineForm, type MachineProblem, type Pairing,
} from '../state/machines.ts';
import { useSessions } from '../state/sessions.ts';
import { Copyable } from './Copyable.tsx';
import { AlertIcon, MachineIcon, PlusIcon } from './Icons.tsx';

export function MachinesPanel() {
  const machines = useMachines((s) => s.machines);
  const links = useMachines((s) => s.links);
  const [adding, setAdding] = useState(false);
  const words = t.machines;
  return (
    <section className="cp-prefs__group cp-machines" aria-label={t.settings.prefs.sections.machines}>
      <div className="cp-keys__tools">
        {!adding && <button type="button" className="cp-button" data-variant="primary" data-size="small" onClick={() => setAdding(true)}><PlusIcon />{words.add}</button>}
      </div>
      {adding && <MachineFormCard onDone={() => setAdding(false)} />}
      {machines.length ? machines.map((machine) => <MachineCard key={machine.id} machine={machine} link={linkOf(links, machine.id)} />)
        : !adding && <p className="cp-prefs__empty">{words.empty}</p>}
    </section>
  );
}

const problemText = (problem: MachineProblem) => (problem.problem === 'invalid' ? t.machines.problems[problem.field] : t.machines.problems[problem.problem]);

const NETWORKS: readonly MachineNetwork[] = ['lan', 'tailscale'];

/** A machine to add, or the name, address, port, user and network of one (`machine`) to change. */
function MachineFormCard({ machine, onDone }: { machine?: Machine; onDone: () => void }) {
  const send = useSessions((s) => s.send);
  const [form, setForm] = useState<MachineForm>(() => ({
    name: machine?.name ?? '', host: machine?.host ?? '', port: String(machine?.port ?? 22), user: machine?.user ?? '', network: machine?.network ?? 'lan',
  }));
  // shown once something was typed in the field, not on a form just opened
  const [touched, setTouched] = useState<ReadonlySet<string>>(new Set());
  const words = t.machines.form;
  const set = (changes: Partial<MachineForm>) => { setForm((current) => ({ ...current, ...changes })); setTouched((current) => new Set([...current, ...Object.keys(changes)])); };
  const problem = machineProblem(form);
  const shown = problem && (touched.has(problem.field) || touched.has('network')) ? problem : null;
  const candidate = { host: form.host.trim(), port: Number(form.port), network: form.network };
  const newKey = machine !== undefined && asksNewHostKey(machine, candidate);

  const submit = () => {
    if (problem) { setTouched(new Set(['name', 'host', 'port', 'user', 'network'])); return; }
    const values = { name: form.name.trim(), host: form.host.trim(), port: Number(form.port), user: form.user.trim(), network: form.network };
    if (!machine) { if (send({ t: 'machineAdd', machine: values })) onDone(); return; }
    const changes = Object.fromEntries(Object.entries(values).filter(([key, value]) => machine[key as keyof typeof values] !== value));
    if (!Object.keys(changes).length || send({ t: 'machineUpdate', id: machine.id, changes })) onDone();
  };

  return (
    <form className="cp-prefs__card cp-keys__form" aria-label={machine ? words.editTitle(machine.name) : words.addTitle} onSubmit={(e) => { e.preventDefault(); submit(); }}>
      <h5 className="cp-keys__form-title">{machine ? words.editTitle(machine.name) : words.addTitle}</h5>
      <div className="cp-form">
        <label>{words.name}<input value={form.name} maxLength={40} placeholder={words.namePlaceholder} spellCheck={false} onChange={(e) => set({ name: e.target.value })} /></label>
        <div className="cp-machines__address">
          <label>{words.host}<input value={form.host} placeholder={words.hostPlaceholder} spellCheck={false} autoCapitalize="off" onChange={(e) => set({ host: e.target.value })} /></label>
          <label>{words.port}<input value={form.port} inputMode="numeric" onChange={(e) => set({ port: e.target.value })} /></label>
          <label>{words.user}<input value={form.user} placeholder={words.userPlaceholder} spellCheck={false} autoCapitalize="off" onChange={(e) => set({ user: e.target.value })} /></label>
        </div>
        <div className="cp-machines__network">
          <span id="machine-network">{words.network}</span>
          <div className="cp-segmented" role="group" aria-labelledby="machine-network">
            {NETWORKS.map((network) => <button key={network} type="button" aria-pressed={form.network === network} onClick={() => set({ network })}>{words[network]}</button>)}
          </div>
          <p className="cp-trigger__note">{form.network === 'lan' ? words.lanHint : words.tailscaleHint}</p>
        </div>
      </div>
      {shown && <p className="cp-keys__warning" role="alert"><AlertIcon />{problemText(shown)}</p>}
      {newKey && <p className="cp-keys__warning" role="status"><AlertIcon />{words.newHostKey}</p>}
      <div className="cp-form__actions">
        <button type="button" className="cp-button" onClick={onDone}>{words.cancel}</button>
        <button type="submit" className="cp-button" data-variant="primary">{machine ? words.save : words.submit}</button>
      </div>
    </form>
  );
}

/** The link's state as a badge: its tone, and what to say of it. */
function linkLook(link: MachineLinkState): { tone: 'work' | 'reply' | 'error' | 'permission'; text: string } {
  const words = t.machines.link;
  switch (link.state) {
    case 'online': return { tone: 'reply', text: words.online(link.node, link.claude) };
    case 'offline': return { tone: 'error', text: words.offline(link.reason) };
    case 'unpaired': return { tone: 'permission', text: words.unpaired };
    case 'connecting': return { tone: 'work', text: words.connecting };
  }
}

function MachineCard({ machine, link }: { machine: Machine; link: MachineLinkState }) {
  const send = useSessions((s) => s.send);
  const pairing = useMachines((s) => s.pairing[machine.id]);
  const [editing, setEditing] = useState(false);
  const [removing, setRemoving] = useState(false);
  const words = t.machines;
  const look = linkLook(link);
  const unpaired = !machine.hostKey;
  return (
    <article className="cp-prefs__card cp-machines__card" aria-label={machine.name}>
      <header className="cp-machines__head">
        <span className="cp-machines__icon"><MachineIcon /></span>
        <div className="cp-machines__who">
          <strong>{machine.name}</strong>
          <span className="cp-machines__address-line"><code>{machine.user}@{machine.host}:{machine.port}</code> · {words.networks[machine.network]}</span>
        </div>
        <span className="cp-badge" data-tone={look.tone}>{look.text}</span>
      </header>
      {link.state === 'online' && link.nodeOutdated && <p className="cp-keys__warning" role="status"><AlertIcon />{words.nodeOutdated(machine.name)}</p>}
      {link.state === 'online' && link.agentPending && <p className="cp-trigger__note">{words.agentPending}</p>}
      {pairing && <PairingSteps machine={machine} pairing={pairing} />}
      {editing ? <MachineFormCard machine={machine} onDone={() => setEditing(false)} /> : <RootsEditor machine={machine} />}
      <div className="cp-machines__actions">
        {unpaired && !pairing && <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={() => { startScan(machine.id); send({ t: 'machineScan', id: machine.id }); }}>{words.card.verify}</button>}
        {!pairing && <button type="button" className="cp-button" data-size="small" onClick={() => send({ t: 'machineSetup', id: machine.id })}>{words.card.command}</button>}
        {!editing && <button type="button" className="cp-button" data-size="small" onClick={() => setEditing(true)}>{words.card.edit}</button>}
        {removing ? (
          <span className="cp-machines__confirm" role="group" aria-label={words.card.removeAsk(machine.name)}>
            <span>{words.card.removeAsk(machine.name)}</span>
            <button type="button" className="cp-button" data-size="small" data-variant="danger" onClick={() => { send({ t: 'machineRemove', id: machine.id }); setRemoving(false); }}>{words.card.removeConfirm}</button>
            <button type="button" className="cp-button" data-size="small" onClick={() => setRemoving(false)}>{words.card.keepIt}</button>
          </span>
        ) : <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => setRemoving(true)}>{words.card.remove}</button>}
      </div>
    </article>
  );
}

/** The machine's working folders, one path per line. */
function RootsEditor({ machine }: { machine: Machine }) {
  const send = useSessions((s) => s.send);
  const saved = machine.roots.join('\n');
  const [text, setText] = useState(saved);
  // the server's roots changed (another tab, a saved edit): the field follows, unless the user has something typed there
  const [seen, setSeen] = useState(saved);
  const words = t.machines.card;
  const { roots, invalid } = parseRoots(text);
  if (saved !== seen) {
    setSeen(saved);
    if (roots.join('\n') === seen) setText(saved);
  }
  const changed = roots.join('\n') !== saved;
  return (
    <form className="cp-machines__roots" onSubmit={(e) => { e.preventDefault(); if (changed && !invalid.length) send({ t: 'machineUpdate', id: machine.id, changes: { roots } }); }}>
      <label>
        <span>{words.roots}</span>
        <textarea rows={Math.min(6, Math.max(2, roots.length + 1))} value={text} placeholder={words.rootsPlaceholder} spellCheck={false} onChange={(e) => setText(e.target.value)} />
      </label>
      <p className="cp-trigger__note">{machine.roots.length ? words.rootsHint : words.noRoots}</p>
      {invalid.length > 0 && <p className="cp-keys__warning" role="alert"><AlertIcon />{words.rootsInvalid(invalid.join(', '))}</p>}
      {changed && <div className="cp-form__actions"><button type="submit" className="cp-button" data-size="small" data-variant="primary" disabled={invalid.length > 0}>{words.saveRoots}</button></div>}
    </form>
  );
}

/** The pairing: the command to paste on the machine, then the fingerprint of its key to compare with the one it printed. */
function PairingSteps({ machine, pairing }: { machine: Machine; pairing: Pairing }) {
  const send = useSessions((s) => s.send);
  const [refused, setRefused] = useState(false);
  const words = t.machines.pairing;
  const scan = () => { startScan(machine.id); send({ t: 'machineScan', id: machine.id }); };
  return (
    <section className="cp-machines__pairing" aria-label={words.title(machine.name)}>
      {pairing.step === 'command' ? (
        <>
          <h5 className="cp-keys__form-title">{words.step1}</h5>
          {pairing.command && <Copyable text={pairing.command} block />}
          <p className="cp-trigger__note">{words.step1Text}</p>
          <div className="cp-form__actions">
            <button type="button" className="cp-button" data-size="small" onClick={() => closePairing(machine.id)}>{words.close}</button>
            <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={scan}>{words.pasted}</button>
          </div>
        </>
      ) : (
        <>
          <h5 className="cp-keys__form-title">{words.step2}</h5>
          {pairing.scanning && <p className="cp-trigger__note" role="status">{words.reading}</p>}
          {pairing.error && (
            <>
              <p className="cp-keys__warning" role="alert"><AlertIcon />{words.readFailed(pairing.error)}</p>
              <div className="cp-form__actions">
                <button type="button" className="cp-button" data-size="small" onClick={() => backToCommand(machine.id)}>{words.back}</button>
                <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={scan}>{words.retry}</button>
              </div>
            </>
          )}
          {pairing.fingerprint && !refused && (
            <>
              <p className="cp-trigger__note">{words.fingerprint}</p>
              <Copyable text={pairing.fingerprint} />
              <div className="cp-form__actions">
                <button type="button" className="cp-button" data-size="small" onClick={() => setRefused(true)}>{words.different}</button>
                <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={() => send({ t: 'machinePin', id: machine.id, fingerprint: pairing.fingerprint as string })}>{words.same}</button>
              </div>
            </>
          )}
          {refused && (
            <>
              <p className="cp-keys__warning" role="alert"><AlertIcon />{words.differentWarning}</p>
              <div className="cp-form__actions"><button type="button" className="cp-button" data-size="small" onClick={() => closePairing(machine.id)}>{words.close}</button></div>
            </>
          )}
        </>
      )}
    </section>
  );
}
