// The laptop, inside its container: the Snowkite of this checkout, which listens to 127.0.0.1 alone, and a door on the
// container's own address for the pages of this computer, under the same port, so that the Host stays the right one.
import net from 'node:net';
import os from 'node:os';
import { serve } from './serve.ts';

const port = Number(process.env.PORT);
const own = Object.values(os.networkInterfaces()).flat().find((each) => each?.family === 'IPv4' && !each.internal)!.address;
net.createServer((from) => {
  const to = net.connect(port, '127.0.0.1');
  from.on('error', () => to.destroy());
  to.on('error', () => from.destroy());
  from.pipe(to).pipe(from);
}).listen(port, own);

serve();
