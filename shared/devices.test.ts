import assert from 'node:assert/strict';
import { it } from 'node:test';
import { guessedDeviceName, verificationCode } from './devices.ts';

it('cuts the HMAC-SHA256 down to 6 digits as TOTP does (RFC 6238 test vector, T = 1)', async () => {
  // RFC 6238 appendix B, SHA-256 seed, time 59 s: 46119246 on 8 digits, so 119246 on 6
  assert.equal(await verificationCode('12345678901234567890123456789012', `${'\u0000'.repeat(7)}\u0001`), '119246');
});

it('names a device after the browser and the device it runs on, whichever other browsers its user agent claims to be', () => {
  const chromeLike = 'AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Mobile Safari/537.36';
  const cases: [string, number, string][] = [
    ['Mozilla/5.0 (Android 14; Mobile; rv:130.0) Gecko/130.0 Firefox/130.0', 5, 'Firefox · Android'],
    [`Mozilla/5.0 (Linux; Android 14; Pixel 8) ${chromeLike}`, 5, 'Chrome · Android'],
    [`Mozilla/5.0 (Linux; Android 14; Pixel 8) ${chromeLike} EdgA/130.0.0.0`, 5, 'Edge · Android'],
    ['Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1', 5, 'Safari · iPhone'],
    ['Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/130.0 Mobile/15E148 Safari/604.1', 5, 'Chrome · iPhone'],
    ['Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15', 5, 'Safari · iPad'],
    ['Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0', 0, 'Firefox'],
    ['curl/8.0', 0, 'Téléphone'],
  ];
  for (const [agent, touch, expected] of cases) assert.equal(guessedDeviceName(agent, touch, 'Téléphone'), expected, agent);
});
