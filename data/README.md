# Label data

Plain text that anyone, person or AI, can edit without touching code. Everything is plain TSV, so loading it needs no parser crate. Each file keeps its own license:

- `categories.tsv`: domain → Category, from the UT1 lists (CC BY-SA 4.0)
- `url-rules.tsv`: URL patterns → Content Type (ours)
- `topics.tsv`: Topics taxonomy v2 (W3C Software and Document License) plus Atoshi additions for programming, AI and science; sensitive Topics marked private
- `apps.tsv`: native app → Category and Activity (ours)

Sources and licenses: [browsing research §3](../docs/research/browsing-meaning.md).
