// The machine, inside its container: a certificate made up for its name, a TLS door on 443 that hands every byte to
// Snowkite (as `tailscale serve` does, the Host included), and the Snowkite of this checkout.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import net from 'node:net';
import tls from 'node:tls';
import { serve } from './serve.ts';

// a server's certificate and no authority (CA:FALSE): the laptop trusts it by name, and refuses an authority shown as a server
/** the name the laptop reaches it by: an alias on the lab's network */
const name = 'box.example.ts.net';
execFileSync('/usr/bin/openssl', ['req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:P-256', '-nodes', '-days', '30',
  '-subj', `/CN=${name}`, '-addext', `subjectAltName=DNS:${name}`, '-addext', 'basicConstraints=critical,CA:FALSE', '-keyout', '/lab/key.pem', '-out', '/lab/cert.pem'], { stdio: 'ignore' });

tls.createServer({ key: readFileSync('/lab/key.pem'), cert: readFileSync('/lab/cert.pem') }, (from) => {
  const to = net.connect(Number(process.env.PORT), '127.0.0.1');
  from.on('error', () => to.destroy());
  to.on('error', () => from.destroy());
  from.pipe(to).pipe(from);
}).listen(443);

serve();
