// The pages of the official mods shipped up to 2.14.0, as pagePrint (mods.ts) reads them: a copy installed then did not keep its own.
export const SHIPPED_PAGES: Record<string, readonly string[]> = {
  costs: ['41cb169f340767c4'],
  jira: ['704c8c83e603a0cb', '78c960fc02715c98', '451ca6e73867aae5', '96157e746e2d8240', '266c0f284e7b5285'],
  kanban: ['ac4ddc081baee6d1', 'e1e0ad5e2b21383e'],
  linear: ['152a630aaded217a', '350f1d0e0bcd3542', '9421a10794cd3c54', 'bf647e31a44af73b', '7ef5a8ec6a4b49c5'],
  sentry: ['6f36f5855da75cec', '2088f2670d0947ca', '8d9ec717f8f5b3f3'],
};
