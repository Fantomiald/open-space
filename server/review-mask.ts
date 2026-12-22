// What a diff goes through before it leaves for a reviewer (server/pre-review.ts): the files whose name says they hold
// keys are left out by secretPath, and maskPatch hides, in the others, what the masks of the logs (shared/redact.ts)
// miss because they read one line of text at a time and know nothing of code: a private key over several lines, a
// password written in the code or in a configuration file.
import path from 'node:path';
import { MASK } from '../shared/redact.ts';

/** A file whose name says it holds keys: environments, private keys and key stores, the credentials of the usual tools, a Terraform state. */
const SECRET_FILE = new RegExp(`^(?:${[
  String.raw`\.env.*`, String.raw`.*\.env`, String.raw`\.dev\.vars.*`, String.raw`.*\.(?:pem|key|p8|p12|pfx|jks|keystore|kdbx|ppk|tfvars|tfstate|mobileprovision)(?:\.(?:json|backup))?`,
  String.raw`id_(?:rsa|dsa|ecdsa|ed25519)(?!.*\.pub$).*`, 'credentials.*', String.raw`\.git-credentials`, String.raw`\.(?:npmrc|yarnrc|pypirc|netrc|pgpass|htpasswd|dockercfg)`, '_netrc',
  String.raw`(?:.*[-_.])?secrets?\.(?:json|ya?ml|toml|ini|txt|properties|xml)`, String.raw`(?:.*[-_.])?service[-_]?account.*\.json`, 'kubeconfig.*',
].join('|')})$`, 'i');
/** A folder where tools keep their credentials. */
const SECRET_FOLDER = /(?:^|\/)\.(?:ssh|aws|gnupg|kube|docker)\//i;

/** Whether a file, by its path (forward slashes), is one whose diff never goes to a reviewer. */
export const secretPath = (file: string) => SECRET_FILE.test(path.posix.basename(file)) || SECRET_FOLDER.test(file);

const NAME = '[A-Za-z0-9_.-]{0,60}(?:(?:api|access|private|secret|client|signing|encryption|auth|account)[_-]?key|token|secret|passw(?:or)?d|passphrase|pwd|credential|connection[_-]?string)[A-Za-z0-9_.-]{0,60}';
/** apiKey = 'value', 'db-password': "value", secret: string = `value` */
const LITERAL = new RegExp(String.raw`(?<![A-Za-z0-9_.-])(${NAME}["'\x60]?\]?\s{0,8}(?::\s{0,4}[A-Za-z]{1,20}\s{0,4})?(?::=|=>|[:=])\s{0,8})(["'\x60])((?:\\.|(?!\2)[^\\])+)\2`, 'gi');
/** password: value, in a file that is only configuration */
const SETTING = new RegExp(String.raw`^([+\- ]?\s*(?:-\s+)?["']?${NAME}["']?\s*[:=]\s*)([^\s"'#].*)$`, 'i');
/** - name: DB_PASSWORD, the line before its value in a Kubernetes or Compose file */
const NAMED = new RegExp(String.raw`^[+\- ]?\s*(?:-\s+)?(?:name|key):\s*["']?${NAME}["']?\s*$`, 'i');
const VALUE = /^([+\- ]?\s*(?:-\s+)?value:\s*)(\S.*)$/i;
const SETTINGS_FILE = /\.(?:ya?ml|toml|ini|conf|cfg|cnf|properties|tf|hcl)$/i;
/** A value that only names where the key is: ${VAR}, ${{ secrets.X }}, $VAR, {{ .Values.x }} */
const REFERENCE = /^["']?(?:\$\{\{?[^{}]*\}\}?|\$[A-Z_][A-Z0-9_]*|\{\{[^{}]*\}\})["']?$/;

const BEGIN_KEY = /-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----/;
const END_KEY = /-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----/;
const KEY_BODY = /^[+\- ]?[\s"'\x60]*[A-Za-z0-9+/=]+(?:\\n)?[\s"'\x60,;+]*$/;

const hidden = (line: string) => `${/^[+\- ]/.exec(line)?.[0] ?? ''}${MASK}`;
const keep = (value: string) => value === MASK || REFERENCE.test(value.trim());

/** Every line of a private key, its first and last ones included; also when the hunk starts in the middle of it. */
function withoutKeys(lines: readonly string[]): string[] {
  const out: string[] = [];
  let inKey = false;
  for (const line of lines) {
    if (inKey && line.startsWith('@@')) inKey = false;
    const ends = END_KEY.test(line);
    if (ends && !inKey) for (let index = out.length - 1; index >= 0 && KEY_BODY.test(out[index]); index--) out[index] = hidden(out[index]);
    const begins = BEGIN_KEY.test(line);
    out.push(inKey || begins || ends ? hidden(line) : line);
    inKey = (inKey || begins) && !ends;
  }
  return out;
}

/** The lines of one file's diff with its keys masked: `mask` on each line, then what only the file's lines and kind tell. */
export function maskPatch(file: string, patch: string, mask: (text: string) => string): string {
  const settings = SETTINGS_FILE.test(file);
  let named = false;
  return withoutKeys(patch.split('\n')).map((raw) => {
    const line = mask(raw).replace(LITERAL, (match, name: string, quote: string, value: string) => (keep(value) ? match : `${name}${quote}${MASK}${quote}`));
    if (!settings) return line;
    const found = (named ? VALUE.exec(line) : null) ?? SETTING.exec(line);
    named = NAMED.test(line);
    return found && !keep(found[2]) ? `${found[1]}${MASK}` : line;
  }).join('\n');
}
