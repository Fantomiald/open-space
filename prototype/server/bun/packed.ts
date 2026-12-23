// The entry of the packed program. The folder of the program holds a `node` (build.ts): it comes last on the PATH, so
// that a computer with no Node still finds one for what asks for `node` by name, and one that has Node keeps its own.
import path from 'node:path';

process.env.PATH = [process.env.PATH, path.dirname(process.execPath)].filter(Boolean).join(path.delimiter);
await import('../../../server/index.ts');
