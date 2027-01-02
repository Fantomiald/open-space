# Libraries of the native window

The libraries `native/` asks for, and their licences. What each of them brings in turn keeps its own licence, listed by `cargo metadata`; among those, wry brings cssparser, selectors and option-ext (MPL-2.0).

| Library | Licence |
| --- | --- |
| aes, cbc, aes-gcm, pbkdf2, sha1, sha2 (RustCrypto) | MIT or Apache-2.0 |
| alacritty_terminal | Apache-2.0 |
| base64 | MIT or Apache-2.0 |
| block2, objc2, objc2-foundation | MIT |
| objc2-app-kit, objc2-core-foundation, objc2-core-media, objc2-core-video, objc2-quick-look-thumbnailing, objc2-quick-look-ui, objc2-video-toolbox, objc2-web-kit | Zlib, Apache-2.0 or MIT |
| fancy-regex | MIT |
| futures, serde, serde_json | MIT or Apache-2.0 |
| gtk (gtk-rs, Linux) | MIT |
| jiff | Unlicense or MIT |
| qrcode | MIT or Apache-2.0 |
| Rune and rune-kit (with the notices of its `THIRD_PARTY_NOTICES.md`) | MIT |
| rusty-leveldb | MIT |
| tungstenite, ureq | MIT or Apache-2.0 |
| unicode-normalization | MIT or Apache-2.0, with Unicode data under Unicode-3.0 |
| webkit2gtk (gtk-rs, Linux) | MIT |
| webview2-com (Windows) | MIT |
| wry | Apache-2.0 or MIT |
| zune-jpeg, zune-png | MIT, Apache-2.0 or Zlib |

## Fonts

In `app/assets/fonts`, unchanged, under the SIL Open Font License 1.1 (`OFL.txt` beside them, with who owns each).

| Font | From |
| --- | --- |
| Geist | [vercel/geist-font](https://github.com/vercel/geist-font) |
| Inter | [rsms/inter](https://github.com/rsms/inter) |
| JetBrains Mono | [JetBrains/JetBrainsMono](https://github.com/JetBrains/JetBrainsMono) |
| Kalam | Indian Type Foundry |
| Plus Jakarta Sans | [tokotype/PlusJakartaSans](https://github.com/tokotype/PlusJakartaSans) |

## Icons

In `app/assets/icons`, from [Lucide](https://lucide.dev) 1.50.0, under the ISC licence (`LICENSE` beside them), but for the marks of `brand-*.svg` ([README](app/assets/icons/README.md)).

## Logos of the tools

In `app/assets/tools`, as the page has them in `public/tools`. Each is the mark of its owner, shown only to name the tool. In `amplitude`, `growthbook` and `sonarqube` the colours are written another way, which Rune reads, and the green of `intercom` and of the yellow of `chroma` is one step lower; the shapes are the same.

| Logos | From | Licence |
| --- | --- | --- |
| airtable, apify, atlassian, browserbase, browserstack, chroma, cloudflare, figma, github, launchdarkly, linear, monday, notion, optimizely, pinecone, posthog, segment, sendgrid, sentry, stripe, supabase, typeform, vercel, weaviate, woocommerce, workos | [gilbarbara/logos](https://github.com/gilbarbara/logos) | CC0-1.0 |
| gitlab | [Devicon](https://github.com/devicons/devicon), copyright (c) 2015 konpa | MIT |
| aws, cohere, exa, fal, firecrawl, jina, smithery, tavily | [lobe-icons](https://github.com/lobehub/lobe-icons), copyright (c) 2023 LobeHub | MIT |
| file, folder, server | [Lucide](https://lucide.dev) | ISC |
| ahrefs, amplitude, attio, axiom, coinbase, context7, growthbook, playwright, scrapegraph, slack, sonarqube | their owners' own marks | the page names no source |
| all the others, and stripe-small | [Simple Icons](https://simpleicons.org) | CC0-1.0 |
