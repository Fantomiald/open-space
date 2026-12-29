import { t } from '../i18n/index.ts';
import { homeRelative } from '../lib/format.ts';
import { agentName } from '../state/agent-name.ts';
import { useSessions } from '../state/sessions.ts';
import { homeOf } from '../state/machines.ts';
import { Modal } from './Modal.tsx';

/**
 * Asked before the first session in a folder that runs code of its own (hooks, MCP servers, settings) and was never trusted,
 * here or in Claude Code: Claude Code asks this in a terminal, but not when Snowkite runs it (server/common/src/files/guard/trust.rs). Another
 * agent only runs in a trusted folder: without trust, the session starts on Claude, and the dialog says so.
 */
export function TrustDialog() {
  const request = useSessions((s) => s.trustRequest);
  const answerTrust = useSessions((s) => s.answerTrust);
  // trusting a folder's own code is the desktop's decision: a linked phone may only start it without (server/src/devices/linked/device_scope.rs)
  const trusts = useSessions((s) => s.device === null);
  const agents = useSessions((s) => homeOf(s, { machine: s.trustRequest?.machine }).preferences?.agents);
  const machine = useSessions((s) => (s.trustRequest?.machine ? s.machines[s.trustRequest.machine]?.name : undefined));
  if (!request) return null;
  const { cwd, code, options } = request;
  const words = t.composer.trust;
  const agent = options.provider && options.provider !== 'claude' ? agentName(options.provider, { agents }) : null;
  return (
    <Modal title={words.title} onClose={() => answerTrust(null)} wide>
      <div className="cp-trust">
        <p>
          <strong>{homeRelative(cwd)}</strong> {machine && `${words.onMachine(machine)} `}{words.neverTrusted}
        </p>
        {code.hooks.length > 0 && (
          <section>
            <h3>{words.hooks}</h3>
            <ul>{code.hooks.map((hook) => <li key={hook}><code>{hook}</code></li>)}</ul>
          </section>
        )}
        {code.mcpServers.length > 0 && (
          <section>
            <h3>{words.mcpServers}</h3>
            <ul>{code.mcpServers.map((server) => <li key={server}><code>{server}</code></li>)}</ul>
          </section>
        )}
        {code.settings.length > 0 && (
          <section>
            <h3>{words.settings}</h3>
            <ul>{code.settings.map((setting) => <li key={setting}><code>{setting}</code></li>)}</ul>
          </section>
        )}
        {agent && <p>{trusts ? words.agentUntrusted(agent) : words.agentUntrustedPhone(agent)}</p>}
        <p className="cp-muted">
          {words.withoutSettings}
          {code.instructions ? words.instructionsRead : ''}
        </p>
        <div className="cp-form__actions">
          <button type="button" className="cp-button" onClick={() => answerTrust(null)}>{words.cancel}</button>
          {trusts && <button type="button" className="cp-button" onClick={() => answerTrust('folder')}>{words.trustFolder}</button>}
          <button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={() => answerTrust('restricted')}>{agent ? words.startOnClaude : words.startRestricted}</button>
        </div>
      </div>
    </Modal>
  );
}
