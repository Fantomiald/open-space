export function pickSessionName(taken: ReadonlySet<string>): string {
  for (let number = 1; ; number++) if (!taken.has(`Session ${number}`)) return `Session ${number}`;
}
