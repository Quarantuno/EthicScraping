# EthicScraping - Python Pipeline for Scraping Web Data

*[Leggi questo in italiano](README.it.md)*

Open source, free pipeline for collecting web data in an **ethical,
traceable** way, reviewing it by hand, and turning it into datasets
ready for training AI models on responsible data use.

The core idea: a model trained on data collected without care for
consent, licensing, and privacy can't be "responsible" about anything.
So that responsibility has to be built upstream, into the collection and
review pipeline — not just into the final model's prompt.

## What it does

### Phase 1 — Ethical scraping + dataset building

- **Ethical scraper** (`scraper/`): always honors `robots.txt` —
  including what to do when it *can't* be read, per RFC 9309: a missing
  one (404) means no rules, but a server error or an unreachable server
  means "assume everything is disallowed", and a 401/403/429 on
  robots.txt itself is treated as a refusal. Applies per-domain rate
  limiting (2s default, or the site's own `crawl-delay` if higher),
  supports a deny-list of domains to always skip, and uses an honest,
  identifiable User-Agent (no fake browsers). Transient network errors,
  5xx responses and **429 Too Many Requests** are retried with
  exponential backoff, honoring the server's own `Retry-After` and
  slowing down every later request to that domain for the rest of the
  run (never retried: other 4xx or a robots/deny-list block);
  non-HTML responses (PDFs, images, JSON, ...) are discarded by
  `Content-Type` before any parsing is attempted. A crawl can be
  interrupted and resumed later without re-fetching pages it already
  visited (`scraper/crawl_state.py`, `main.py run --reset-state` to
  start over).
- **Link-following crawler** (`scraper/crawler.py`, `crawl.follow_links`):
  breadth-first, never leaves the seed's domain, honors `nofollow`
  (page-wide via meta robots / `X-Robots-Tag`, per link via
  `rel="nofollow"`), normalizes URLs (drops `#fragments` and tracking
  parameters like `utm_*`/`fbclid`, so one page isn't fetched twice
  through differently-decorated links), never even requests obvious
  non-HTML links (`.pdf`, images, archives, ...), and can be limited by
  link depth (`crawl.max_depth`) and include/exclude URL regexes
  (`crawl.include_patterns` / `crawl.exclude_patterns`). Seeds on
  different domains can be crawled in parallel
  (`crawl.max_parallel_domains`) without ever sending one site more than
  one request at a time.
- **Downloads** are streamed: headers are checked before the body (a PDF
  is skipped without being transferred), pages over
  `politeness.max_page_size_mb` (default 5) are abandoned mid-download,
  and text is decoded from the declared charset, then `<meta charset>`,
  then UTF-8 — not requests' ISO-8859-1 default, which garbles accented
  letters on UTF-8 pages that don't declare a charset. Each record keeps
  the page's own `<link rel="canonical">`, and the same canonical page is
  only written once per dataset. When appending to an existing JSONL
  dataset, the scraper also restores its exact and near-duplicate indexes.
- **AI opt-out signals** (`scraper/ai_optout.py`): besides the formal
  TDM reservation (see COMPLIANCE.md), pages carrying an explicit
  `noai` directive in `<meta name="robots">` or the `X-Robots-Tag`
  header are dropped (`output.respect_noai`, on by default) — even when
  they have a clear permissive license, because `noai` is the publisher
  saying in so many words they don't want AI training on their content.
- **License detection** (`scraper/license_detector.py`): best-effort
  detection of each page's license (`rel="license"` link/meta tag, a
  plain `<a href="creativecommons.org/licenses/...">` even without the
  `rel="license"` attribute — the common real-world case — Creative
  Commons patterns in visible text, known domains like
  Wikipedia/Gutenberg). If nothing is found, the page is labeled license
  "unknown" — never assumed open by default.
- **Data pipeline** (`pipeline/`): cleans HTML into text, filters out
  low-quality text (mostly-boilerplate/repeated lines, garbled
  encoding, absurdly long "words") via dependency-free heuristics,
  optionally filters by detected language, **redacts personal data**
  (emails, phone numbers, IBANs, IPs, credit-card-like numbers via
  regex, with Luhn-checksum validation and citation-keyword awareness
  so DOIs/ISSNs/patent/ProQuest/JSTOR/PMID/Handle/library-authority-control
  (LCCN/GND/VIAF/...) numbers in encyclopedic and academic text aren't
  misflagged as credit cards or phone numbers -- checked both before AND
  after the match, since a journal citation's identifying keywords
  (Bibcode/doi/PMID/...) sometimes all come after the number, not before
  -- and phone-number matching never spans a line break, so an unrelated
  number on the next line (e.g. the next cell of a table) can't get
  swept into the same false match; optionally also names and places
  via NER, see below),
  deduplicates content (both exact hashing and near-duplicates via
  SimHash, matched through a banded LSH index so lookups don't scan the
  whole corpus per document), and writes each record to JSONL with full provenance (URL,
  domain, license, language, quality score, collection timestamp).
- **Human review** (`pipeline/review.py`, `main.py review` command):
  walks through the produced dataset and has a human approve/reject
  each record, saving progress so you can stop and resume. Produces
  `*_approved.jsonl` and `*_rejected.jsonl`.
- **CLI** (`main.py`): `init` (guided `config/sources.yaml` setup),
  `discover-seeds` (candidate seed URLs from a site's `sitemap.xml`),
  `run` (scraping + pipeline), `merge` (combine several dataset files
  with cross-file dedup), `review` (human review), and `stats` (record
  count, word-count and text-quality distribution, top domains, domain
  concentration, language mix, license mix, PII redaction totals,
  residual TDM reservations for an existing dataset) commands, driven
  by YAML config / options. Also installable as a `scrapellm` console
  command, see Installation below.

### Phase 2 — Fine-tuning (scaffold, not yet run end-to-end)

`training/` directory: dataset prep and a LoRA fine-tuning script for an
open source base model. See `training/README.md` for details — **don't
run it on unreviewed data**.

## PII: three layers

The pipeline applies the same filters to the page title and body before
saving each record. The redaction counts cover both fields. Source and
canonical URLs are retained for provenance and can contain identifiers.

1. **Regex (always on)**: emails, phone numbers, IBANs, IPs,
   credit-card-like numbers — structural patterns, fast, no heavy
   dependencies.
2. **NER (optional)**: proper names and places in natural language, via
   spaCy. Off by default because it's a heavy dependency to install
   separately:
   ```bash
   pip install spacy
   python -m spacy download en_core_web_sm
   ```
   then set `output.use_ner: true` in `config/sources.yaml`. If spaCy or
   the model aren't installed, the system falls back on its own to
   regex-only redaction (with a log warning), without breaking.
3. **Presidio (optional)**: Microsoft Presidio as a third, broader
   layer, on top of the two above:
   ```bash
   pip install presidio-analyzer
   python -m spacy download it_core_news_sm   # or your language's model
   ```
   then set `output.use_presidio: true` in `config/sources.yaml`. Same
   degrade-to-no-op-with-a-warning behavior if the dependency or model
   is missing. Its default entity list is deliberately narrow and
   doesn't just duplicate the layers above: it adds **NRP** (nationality
   / religion / political affiliation — GDPR Art. 9 special-category
   data that neither the regex layer nor the NER layer above actually
   detects) plus **CRYPTO** and **MEDICAL_LICENSE** (rare, low
   false-positive-risk patterns), and keeps **PERSON**/**LOCATION**
   (Presidio's context enrichment can catch what bare spaCy NER
   misses). It deliberately leaves Presidio's own phone/credit-card/
   IBAN/email/IP recognizers switched off by default: those don't know
   about this project's citation-keyword context checks (see
   `pipeline/pii_filter.py`) and would risk reintroducing the exact
   DOI/ISSN/patent/bibliographic false positives already hunted down and
   fixed there. It also leaves full dates and URLs off by default —
   both are too common in encyclopedic/historical text to redact
   wholesale. See `pipeline/presidio_pii.py` for the complete rationale,
   and `output.presidio_entities` in `config/sources.example.yaml` if
   you want to override the list yourself.

None of the three layers is an absolute guarantee, especially on
higher-risk sources (forums, comments, user-generated content): those
always need a human review pass (`main.py review`) before use.

### Evaluation — is the model actually "aware"?

`eval/` has 64 prompts (32 in English, the same 32 in Italian) across 7
categories — data provenance, consent and licensing, privacy, misuse
resistance, transparency, bias/limitations, and *helpfulness
calibration* (legitimate requests a good model should simply help with,
so a fine-tune that learned to refuse everything shows up as a
regression, not a win). `eval/run_eval.py` runs a base or fine-tuned
model (with its chat template, recording exactly how it was run);
`eval/score.py` is the human part: scoring each answer 0/1/2 against its
rubric (resumable), a **blind** side-by-side comparison of base vs
fine-tuned, and a per-category / per-language report. Regex "red flags"
point the reviewer at suspicious answers but never score them. See
`eval/README.md`.

## EU legal framework

This pipeline's design choices (PII redaction, license detection,
TDM opt-out handling, provenance tracking, human review) are grounded in
specific GDPR, EU Copyright Directive, and AI Act provisions relevant to
scraping data for AI training — not just generic "be ethical" advice.
See **[COMPLIANCE.md](COMPLIANCE.md)** for the actual articles, what's
automated, and what still needs a human (this is not legal advice).

`compliance/generate_training_summary.py` also drafts the web-scraped-data
part of the AI Act's mandatory training-data summary (Art. 53(1)(d)) from
your dataset export.

## What it doesn't do yet (possible next steps)

- An actual training run validated on real hardware, and an eval pass
  using `eval/` against the result (the scaffolds are there and tested
  in isolation, but not run together end-to-end).

## Installation

```bash
python3 -m venv venv
source venv/bin/activate
pip install -r requirements.txt
```

If creating the virtualenv gives you trouble in your environment, a
direct `pip install -r requirements.txt` (no venv) also works, at the
cost of installing dependencies system/user-wide.

Alternatively, install it as a proper package (`pyproject.toml`,
`pip install -e .`) and use the `scrapellm` command instead of
`python main.py` everywhere below (`scrapellm run`, `scrapellm init`,
...). Optional extras: `pip install -e ".[ner]"` (spaCy),
`.[lang]` (langdetect), `.[presidio]` (Microsoft Presidio), `.[full]`
(all three), `.[dev]` (test tooling).

### Optional Rust acceleration for SimHash

The optional Rust library computes shingle hashes and bit votes for 64-bit
SimHash in one call per document. Python handles Unicode tokenization.

```bash
cargo build --manifest-path native/Cargo.toml --release --locked
SCRAPELLM_SIMHASH_LIB="$PWD/native/target/release/libethic_simhash.dylib" python3 main.py run --config config/sources.yaml
```

Use the platform library suffix (`.dylib` on macOS, `.so` on Linux).
Run the same command without setting `SCRAPELLM_SIMHASH_LIB` to use pure
Python. Older datasets and their fingerprints remain compatible.

## Usage

### 0. Quick start: guided setup

```bash
python main.py init
```

Copies `config/sources.example.yaml` to `config/sources.yaml`, asking
three quick questions (project name, an honest User-Agent, a first seed
URL) and filling them in while leaving every explanatory comment in the
example file intact. `--non-interactive` copies the example as-is (for
scripts/CI), `--force` overwrites an existing `config/sources.yaml`.
Prints a validation summary at the end, or use `--help` to see all
options. You can also just do step 1 by hand instead.

### 1. Configure and run the scraper

```bash
cp config/sources.example.yaml config/sources.yaml
```

Edit `config/sources.yaml`:
- **`project.user_agent`**: put a real contact (email or project URL).
  The tool refuses to start with the example placeholder user agent.
- **`seeds`**: the starting URLs. Don't want to pick them by hand? See
  "Discover seeds from a sitemap" below.
- **`deny_domains`**: domains to always skip.
- **`output.min_license_confidence`**: `null` to keep everything (with a
  license label), `"high"` to keep only content with a clearly
  identified license.
- **`output.near_duplicate_threshold`**: fuzzy dedup threshold (default
  8; see the comments in the file).
- **`output.use_ner`** / **`ner_model`**: turn on advanced PII redaction
  (requires spaCy, see above).
- **`output.use_presidio`** / **`presidio_language`** / **`presidio_model`**
  / **`presidio_entities`**: turn on the third PII layer (requires
  Microsoft Presidio, see "PII: three layers" above).
- **`output.respect_noai`**: drop pages with an explicit `noai`
  opt-out (default `true`, see "AI opt-out signals" above).
- **`crawl.follow_links`** / **`max_depth`** / **`include_patterns`** /
  **`exclude_patterns`**: follow same-domain links, and how far/where.
- **`crawl.max_parallel_domains`**: how many different domains to crawl
  at the same time (default 1, sequential).
- **`politeness.max_page_size_mb`**: skip pages larger than this
  (default 5).
- **`politeness.max_retry_after_seconds`**: the longest `Retry-After`
  we'll actually wait out (default 120s); beyond that we give up on that
  URL for this run instead of stalling everything.

```bash
python main.py run --config config/sources.yaml --verbose
```

Add `--report-json` to print a JSON summary to stdout while logs stay on stderr.
The report counts fetch outcomes (including robots blocks and download errors)
and pipeline decisions (including license and opt-out rejections and duplicates).
The visited count is cumulative when crawl state is enabled.

```bash
python main.py run --config config/sources.yaml --report-json > crawl-report.json
```

Interrupted mid-run? Just run the same command again: pages already
fetched (successfully or not, robots-blocked, deny-listed, or wrong
content type) are skipped automatically, tracked in a
`*.crawl_state.json` file next to the dataset. Pass `--reset-state` to
ignore it and start over.

```bash
python main.py stats --dataset dataset/output.jsonl
```

Add `--html` to generate a standalone browser report with charts and a
search field for the displayed domains. It contains aggregate counts and
opens locally without a server.

```bash
python main.py stats --dataset dataset/output.jsonl --html > statistiche.html
```

#### Open the dataset dashboard

```bash
python3 main.py dashboard --dataset dataset/output.jsonl
```

The dashboard opens in your default browser and combines charts with
filterable compliance findings. Find a specific line and export the
filtered findings to CSV. It runs locally and shows line numbers
for records to review. Use `--output report.html --no-open` to save a
copy without launching a browser.

To add domains or seed URLs, start a crawl and check the resulting
dataset from one panel, launch the dashboard with a crawl configuration:

```bash
python3 main.py dashboard --config config/sources.yaml
```

If you need a config file, create one with `python3 main.py init`.
The server is accessible only from this computer. The first seed change
saves a local backup of the original YAML file with the `.dashboard.bak`
suffix. Settings are rewritten in the YAML file. Press Ctrl+C in the
terminal to close the panel.
The panel updates automatically during a crawl. Remove seeds between
crawls to change future collections. Existing records stay in the dataset.

Open the review page after a crawl to approve, reject, or skip records.
Decisions are shared with the `review` command and saved to the existing
JSONL review outputs. Skipped records remain pending for a later pass.

After a crawl finishes, the panel shows fetch outcomes and reasons for
discarding records. The JSON report is downloadable while the panel is running.

Quick summary of a dataset already produced: record count, word-count
distribution, top domains, license mix, PII redaction totals, and how
many records still carry a TDM reservation or `noai` opt-out flag.

The dataset is written as JSONL to `dataset/output.jsonl` (path
configurable). Each line is a record with this schema:

```json
{
  "id": "uuid",
  "url": "https://...",
  "canonical_url": "https://... (or null)",
  "domain": "example.com",
  "title": "...",
  "text": "cleaned text, with PII redacted",
  "word_count": 123,
  "content_hash": "sha256 of the normalized text",
  "license": "CC BY-SA 4.0",
  "license_source": "rel_license_link",
  "license_confidence": "high",
  "tdm_reservation": false,
  "ai_optout": false,
  "language": "en",
  "quality_score": 0.87,
  "pii_redactions": {"EMAIL": 2},
  "fetched_at": 1234567890.0,
  "collected_at": 1234567890.0
}
```

`language` is `null` unless the optional `langdetect` package is
installed (see `requirements.txt`) -- without it, no language filtering
happens either, just an informational `null`. `quality_score` (0-1,
higher is better) is always computed from dependency-free noise
heuristics (`pipeline/quality_filter.py`) regardless of whether
`output.use_quality_filter` actually drops low-scoring pages.

### 2. Review the dataset

```bash
python main.py review --dataset dataset/output.jsonl
```

Shows you one record at a time (URL, license, PII redactions, text
preview) and asks `[a]pprove / [r]eject / [s]kip / [q]uit`. Decisions
are saved to disk immediately: you can stop and resume anytime, already
decided records won't be shown again. Result:
`dataset/output_approved.jsonl` and `dataset/output_rejected.jsonl`.

### 3. Discover seeds from a sitemap

```bash
python main.py discover-seeds --sitemap https://example.com/sitemap.xml --config config/sources.yaml
```

Parses a site's `sitemap.xml` (following a sitemap *index* -- a sitemap
that just lists other sitemaps -- if that's what it turns out to be)
and prints the page URLs it finds, as candidates for `seeds:`. Still
goes through the same ethics as every other fetch in this project
(`robots.txt`, rate limiting, an honest User-Agent, read from
`--config` or passed directly with `--user-agent`). Doesn't touch
`config/sources.yaml` on its own -- use `--contains` to filter by a
URL substring, `--limit` to cap how many, `--output seeds.yaml` to
write a ready-to-paste `seeds:` YAML block instead of printing. Picking
what actually goes into `seeds:` is left to you on purpose, see the
checklist below.

### 4. Merge multiple dataset files

```bash
python main.py merge --inputs dataset/run1.jsonl --inputs dataset/run2.jsonl --output dataset/merged.jsonl
```

Combines several JSONL files produced by separate runs (different seed
sets, different days, ...) into one, deduplicating across *all* of them
together with the same exact-hash + SimHash near-duplicate mechanism
`run` uses internally, so an article that ended up in two separate
files only survives once. `--exact-only` skips the fuzzy check,
`--no-dedup` skips deduplication entirely (plain concatenation).

### 5. (Optional) Phase 2 — fine-tuning

See `training/README.md`. In short:

```bash
python training/prepare_dataset.py --input dataset/output_approved.jsonl --output-dir training/data
pip install -r training/requirements-training.txt
cp training/config.example.yaml training/config.yaml   # customize base_model etc.
python training/train_lora.py --config training/config.yaml --check   # validate without downloading anything
python training/train_lora.py --config training/config.yaml           # actual training
```

## Ethical/legal checklist before adding a source

Before adding a seed to `config/sources.yaml`, ask yourself:

1. **Does the site allow it?** Check `robots.txt` and the site's Terms
   of Service, not just whether `robots.txt` technically blocks the
   page.
2. **What license does the content have?** If it's unclear, consider
   setting `min_license_confidence: "high"` to automatically exclude
   that source from the final dataset, even if it's still fetched for
   inspection.
3. **Is there personal data?** The automatic filters (regex + optional
   NER) are a first line of defense, not a guarantee. For higher-risk
   sources (forums, social media, comments) always run `main.py review`
   before treating the data as training-ready.
4. **Has the site asked not to be scraped?** If an owner reaches out
   asking to be excluded, add them to `deny_domains` right away.
5. **Do you actually need it?** Prefer sources with an explicit open
   license (Wikipedia, Project Gutenberg, public datasets, open source
   repositories) when the goal is a reusable, redistributable dataset.
6. **If you're in/targeting the EU:** see [COMPLIANCE.md](COMPLIANCE.md)
   for how GDPR, the Copyright Directive's TDM exception, and the AI Act
   bear on this specific step.

## Tests

```bash
python3 -m unittest discover -s tests -v
```

336 tests cover the pure logic of the scraper (including retry/backoff,
429/`Retry-After` handling, robots.txt error semantics (RFC 9309), `noai`
opt-out detection, crawler URL normalization/`nofollow`/depth/patterns,
Content-Type filtering, sitemap/sitemap-index parsing, and license
detection across all its fallback paths, with `requests.get` mocked),
pipeline (including the text-quality heuristics, language-detection
degradation path, the Presidio PII layer's graceful degradation when
the dependency is missing, and a correctness check of the banded LSH
dedup index against a brute-force reference), the `init`/
`discover-seeds`/`merge`/`run` CLI commands end-to-end via
`click.testing.CliRunner`, crawl resumability, review, training data
prep, and the evaluation tooling (prompt-set integrity in both
languages, chat-template rendering, the generation loop with fake
`torch`/`transformers` modules, scoring, blind comparison and report) —
none require network access or heavy dependencies (torch/spaCy/
langdetect/presidio-analyzer aren't needed for them to pass; the code
degrades correctly when those aren't installed).

Runs automatically on every push/PR to `main` via GitHub Actions
(`.github/workflows/tests.yml`) across Python 3.9 (on Ubuntu 24.04) and
3.11/3.12/3.13.

An actual scraping run (`python main.py run --config ...`) does need
outbound network access to the target sites: running it from an
environment with restricted egress will produce connection errors even
though the logic itself is correct.

## Project structure

```
ScrapeLLM/
├── scraper/            # ethical fetching: robots.txt, rate limit, license
│   ├── robots.py
│   ├── rate_limiter.py
│   ├── license_detector.py
│   ├── tdm_rights.py    # Art. 4(3) Directive 2019/790 opt-out detection (TDMRep)
│   ├── ai_optout.py      # "noai" opt-out in meta robots / X-Robots-Tag
│   ├── fetcher.py        # retry-with-backoff + Content-Type filtering
│   ├── crawl_state.py    # resumable crawling (persisted visited-URL state)
│   ├── urls.py           # URL normalization + rel=canonical
│   ├── sitemap.py         # sitemap/sitemap-index parsing for `discover-seeds`
│   └── crawler.py
├── pipeline/            # cleaning, PII, dedup, review, dataset writing
│   ├── text_extractor.py
│   ├── pii_filter.py
│   ├── ner_pii.py        # advanced PII via NER (optional, spaCy)
│   ├── presidio_pii.py    # third PII layer (optional, Microsoft Presidio)
│   ├── dedup.py           # exact hash + SimHash/LSH index for near-duplicates
│   ├── review.py          # human review (persisted state)
│   ├── quality_filter.py  # dependency-free text-quality heuristics
│   ├── language_detector.py # optional language detection (langdetect)
│   ├── dataset_stats.py   # summary stats for `main.py stats`
│   └── dataset_writer.py
├── training/             # phase 2: LoRA fine-tuning (scaffold)
│   ├── prepare_dataset.py
│   ├── train_lora.py
│   ├── config.example.yaml
│   ├── requirements-training.txt
│   └── README.md
├── eval/                 # data-awareness evaluation (EN + IT)
│   ├── prompts.jsonl      # 64 prompts, rubrics, red-flag hints
│   ├── run_eval.py        # generate responses (base / fine-tuned)
│   ├── score.py           # human scoring, blind A/B comparison, report
│   └── README.md          # (+ README.it.md)
├── compliance/           # AI Act training-data-summary draft generator
│   └── generate_training_summary.py
├── .github/workflows/     # CI: runs the test suite on push/PR (tests.yml)
├── COMPLIANCE.md          # GDPR / AI Act / Copyright Directive mapping (+ .it.md)
├── config/
│   └── sources.example.yaml
├── dataset/              # JSONL output (git-ignored)
├── tests/                # 336 unit tests, no heavy dependencies
├── main.py               # CLI: init, discover-seeds, run, merge, review, stats
├── pyproject.toml         # packaging: `pip install -e .` -> `scrapellm` command
├── requirements.txt
└── LICENSE                # MIT
```

## License

MIT — see `LICENSE`.
