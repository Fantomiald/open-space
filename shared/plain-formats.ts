const FORMATS = /(^[ \t]*(`{3,}|~{3,})[\s\S]*?(?:^[ \t]*\2.*$|$(?![\s\S]))|`[^`\n]+`)|<details>\s*<summary>([^\n]*?)<\/summary>\s*|\s*<\/details>|^([ \t]*> ?)\[!(?:note|tip|important|warning|caution)\][ \t]*(?:\n[ \t]*> ?|$)/gim;

export const withoutFormats = (text: string) => text.replace(FORMATS, (_found, code?: string, _fence?: string, title?: string, quote?: string) =>
  code ?? (title === undefined ? quote ?? '' : `${title.trim()}\n`));
