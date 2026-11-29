#!/usr/bin/env python3
"""Builds Atoshi's root Distil Labs Dataset (`train.jsonl` + `test.jsonl`) using pure Python stdlib.

- `train.jsonl`: 12 hand-crafted gold seed examples (strictly disjoint from `test.jsonl`).
- `test.jsonl`: 120 balanced, realistic evaluation cases across:
  1. Multi-Episode Task Intent (72 rows: 9 per Intent, rich with hard negatives)
  2. Unknown-Domain Site Category (24 rows across 8 Categories + Unclassified)
  3. Context-Aware Agent `Ask` over sanitized Twin totals (24 rows: breaks, negations, deep focus, format constraints)
- Option letters (`A`..`I`) are deterministically shuffled per row so letter-position bias cannot inflate scores.
- Optional `--gemini-augment N`: calls Google `gemini-4-hydrogen` (`GEMINI_API_KEY`) to append N additional synthetic edge cases.
"""

from __future__ import annotations

import argparse
import http.client
import json
import os
import random
from pathlib import Path

LETTERS = "ABCDEFGHIJKLMNOP"

INTENT_OPTIONS = [
    ("Debugging", "Debugging & Error Triage: investigating test/build failures, stack traces, errors, or fixes across terminal, docs, Q&A, or videos"),
    ("CodeReview", "PR & Code Review: inspecting pull requests, diffs, commits, issues, or repository code changes"),
    ("DocsLookup", "API & Docs Lookup: consulting reference documentation, SDK guides, or specs for implementation details"),
    ("DeepReading", "Deep Reading & Study: sustained reading or watching of long-form articles, papers, essays, or educational talks"),
    ("Writing", "Drafting & Authoring: actively writing prose, notes, docs, messages, or code with sustained typing"),
    ("Research", "Topic & Thread Research: exploring search queries, discussion threads, forums, or multi-source comparisons"),
    ("Shopping", "Comparative Shopping: evaluating product pages, pricing, reviews, or marketplaces"),
    ("FeedSkimming", "Passive Feed Skimming: scrolling social feeds, short clips, or casual streams with brief attention"),
]

CATEGORY_OPTIONS = [
    ("Work", "Work: software engineering, IDEs, terminals, developer/design/productivity tools, cloud consoles, system utilities"),
    ("Learning", "Learning: tutorials, courses, educational lectures, study/flashcard apps, academic papers"),
    ("Reference", "Reference: documentation, wikis, dictionaries, API specs, manuals"),
    ("News", "News: journalism, current events, tech/world news articles, newsletters"),
    ("Social", "Social: social networks, community forums, microblogging, creator feeds"),
    ("Entertainment", "Entertainment: cinema, video/media players, music/audio apps, games, sports, leisure streams"),
    ("Shopping", "Shopping: e-commerce, product listings, marketplaces, hardware/software store"),
    ("AI", "AI: AI assistants, agentic coding/chat tools, model playgrounds, ML platforms"),
    ("Unclassified", "Unclassified: OS lock screen, generic login, local port, captive portal, or unclear purpose"),
]

INTENT_QUESTION = "What concrete task is the user performing in the final Episode given this sequence?"
CATEGORY_QUESTION = "Which site Category best fits this unknown site?"
APP_CATEGORY_QUESTION = "Which Category best fits this unknown desktop or CLI application?"


def make_row(evidence: str, criterion: str, pairs: list[tuple[str, str]], target_key: str, rng: random.Random) -> dict:
    shuffled = list(pairs)
    rng.shuffle(shuffled)
    lines = [f"Evidence: {evidence}", f"Criterion: {criterion}", "Options:"]
    answer_letter = None
    for idx, (key, desc) in enumerate(shuffled):
        letter = LETTERS[idx]
        lines.append(f"{letter}: {desc}")
        if key == target_key:
            answer_letter = letter
    if answer_letter is None:
        raise ValueError(f"target {target_key} missing from options")
    return {
        "messages": [
            {"role": "user", "content": "\n".join(lines)},
            {"role": "assistant", "content": answer_letter},
        ]
    }


def build_seed_rows(rng: random.Random) -> list[dict]:
    seeds = [
        # Hard negative: YouTube video during cargo test failure -> Debugging (NOT Entertainment / FeedSkimming)
        (
            "[iTerm2 native 'cargo test --workspace (2 failed)' 48s keys=36 clicks=2 scroll=0% words=0 -> Brave youtube.com/watch 'Fixing Tokio Send + static lifetime errors in Rust' 215s keys=4 clicks=2 scroll=15% words=310] category=Entertainment content_type=Video",
            INTENT_QUESTION,
            INTENT_OPTIONS,
            "Debugging",
        ),
        # Hard negative: GitHub PR with low keys and long scroll -> CodeReview (NOT Writing)
        (
            "[Brave github.com/tokio-rs/tokio/pulls 'Pull requests · tokio-rs/tokio' 22s keys=2 clicks=4 scroll=30% words=480 -> Brave github.com/tokio-rs/tokio/pull/* 'io: fix epoll readiness race #6812' 240s keys=6 clicks=14 scroll=88% words=1950] category=Work content_type=Code",
            INTENT_QUESTION,
            INTENT_OPTIONS,
            "CodeReview",
        ),
        # Docs lookup
        (
            "[Zed native 'main.rs — atoshi' 110s keys=64 clicks=5 scroll=0% words=0 -> Brave doc.rust-lang.org/std/sync/struct.OnceLock.html 'OnceLock in std::sync - Rust' 75s keys=3 clicks=4 scroll=62% words=1180] category=Reference content_type=Docs",
            INTENT_QUESTION,
            INTENT_OPTIONS,
            "DocsLookup",
        ),
        # Deep reading on Substack / essay
        (
            "[Brave matklad.github.io/*/* 'Notes on Paxos and State Machine Replication' 340s keys=2 clicks=3 scroll=92% words=4200] category=Learning content_type=Article",
            INTENT_QUESTION,
            INTENT_OPTIONS,
            "DeepReading",
        ),
        # Active drafting / writing in browser doc
        (
            "[Brave linear.app/*/issue/* 'RFC: Sealed daily episode store' 290s keys=412 clicks=11 scroll=45% words=860] category=Work content_type=Other",
            INTENT_QUESTION,
            INTENT_OPTIONS,
            "Writing",
        ),
        # Multi-tab topic research
        (
            "[Brave google.com/search?q=* 'sqlite wal vs append only aead file' 18s keys=28 clicks=3 scroll=40% words=290 -> Brave news.ycombinator.com/item 'Ask HN: Local-first encrypted stores' 145s keys=0 clicks=9 scroll=76% words=2600] category=Social content_type=Thread",
            INTENT_QUESTION,
            INTENT_OPTIONS,
            "Research",
        ),
        # Comparative shopping
        (
            "[Brave geizhals.de/* 'Sony WH-1000XM5 Preisvergleich' 95s keys=8 clicks=12 scroll=70% words=1100 -> Brave amazon.de/*/dp/* 'Bose QuietComfort Ultra Wireless Headphones' 110s keys=0 clicks=9 scroll=65% words=1450] category=Shopping content_type=Product",
            INTENT_QUESTION,
            INTENT_OPTIONS,
            "Shopping",
        ),
        # Passive feed skimming
        (
            "[Brave x.com/home 'Home / X' 165s keys=0 clicks=3 scroll=95% words=900 -> Brave youtube.com/shorts/* 'Funny cat jump #shorts' 19s keys=0 clicks=1 scroll=10% words=40] category=Entertainment content_type=Short",
            INTENT_QUESTION,
            INTENT_OPTIONS,
            "FeedSkimming",
        ),
        # Unknown-site Category: AI playground
        (
            "[Brave openrouter.ai/models 'OpenRouter — Unified LLM API & Model Rankings' 130s keys=14 clicks=8 scroll=68% words=980] category=Unclassified content_type=Other",
            CATEGORY_QUESTION,
            CATEGORY_OPTIONS,
            "AI",
        ),
        # Unknown-site Category: Reference spec
        (
            "[Brave datatracker.ietf.org/doc/html/* 'RFC 8439: ChaCha20 and Poly1305 for IETF Protocols' 210s keys=0 clicks=4 scroll=55% words=5400] category=Unclassified content_type=Other",
            CATEGORY_QUESTION,
            CATEGORY_OPTIONS,
            "Reference",
        ),
        # Conditional Agent Ask: short break after long coding -> pick secondary light interest, NOT 45m coding talk
        (
            "{topics: [Programming Languages 45%, Soccer 25%, Electronic Music 15%], formats: [Article 50%, Video 35%], task_intents: [Debugging 40%, DeepReading 30%], median_focus_min: 48, checks: 4}",
            "The user has 7 minutes before a team standup after 95 minutes of intense debugging and wants a quick mental break; which option fits best?",
            [
                ("rust", "45-minute deep dive into Rust pin projections and self-referential structs"),
                ("soccer", "5-minute Champions League tactical goal breakdown video"),
                ("paper", "3,800-word distributed database serializability paper"),
                ("knit", "Beginner macrame wall-hanging pattern"),
            ],
            "soccer",
        ),
        # Conditional Agent Ask: negation ("outside tech") -> pick culinary/travel match
        (
            "{topics: [Artificial Intelligence 50%, Japanese Cuisine 20%, Cycling 15%], formats: [Article 65%, Thread 20%], task_intents: [DeepReading 45%, Research 30%], median_focus_min: 32, checks: 5}",
            "Recommend a weekend long-read strictly outside software and AI that still matches the user's Taste.",
            [
                ("llm", "How speculative decoding accelerates small language models"),
                ("ramen", "The chemistry of regional tare and dashi in Fukuoka tonkotsu ramen"),
                ("stocks", "Quarterly European bond yield forecast"),
                ("clips", "30-second viral TikTok dance compilation"),
            ],
            "ramen",
        ),
        # Unknown Native App Category: AI-native IDE
        (
            "[Cursor-Nightly native 'backends.rs — atoshi' 310s keys=220 clicks=11 scroll=0% words=0] category=Unclassified content_type=Other",
            APP_CATEGORY_QUESTION,
            CATEGORY_OPTIONS,
            "Work",
        ),
        # Unknown Native App Category: OS lock screen -> Unclassified
        (
            "[ScreenSaverEngine native '' 180s keys=0 clicks=0 scroll=0% words=0] category=Unclassified content_type=Other",
            APP_CATEGORY_QUESTION,
            CATEGORY_OPTIONS,
            "Unclassified",
        ),
        # Personal Taste / Movie Inference ("Ask Your Twin")
        (
            "{topics: [Distributed Systems 38%, Science Fiction & Fantasy Films 24%, Electronic Music 18%, Philosophy 12%], formats: [Video 48%, Article 42%], task_intents: [DeepReading 45%, Debugging 35%], median_focus_min: 44, checks: 3, x_topics: [AI, Sci-Fi Cinema]}",
            "User asks their Twin: 'What kind of movie should I watch tonight that genuinely fits my taste?'",
            [
                ("scifi", "Cerebral neo-noir sci-fi thriller with synthesizer score and philosophical AI themes (e.g. Blade Runner 2049 / Ex Machina)"),
                ("romcom", "Lighthearted wedding-season romantic comedy set in Malibu"),
                ("slapstick", "90-minute slapstick cartoon sequel for young kids"),
                ("soap", "Daytime reality-show reunion special"),
            ],
            "scifi",
        ),
        # Personal Taste / Music & Rhythm Inference ("Ask Your Twin")
        (
            "{topics: [Programming Languages 46%, Jazz 24%, Architecture 18%], formats: [Docs 45%, Article 40%], task_intents: [Writing 45%, CodeReview 30%], median_focus_min: 52, checks: 2}",
            "User asks their Twin: 'What album or audio vibe fits my late-evening 50-minute deep writing blocks?'",
            [
                ("jazz", "Cool modal acoustic jazz trio instrumental session (e.g. Bill Evans / Miles Davis Kind of Blue)"),
                ("edm", "150 BPM festival hardstyle workout drops with MC vocals"),
                ("talk", "Rapid-fire morning stock-market shouting panel"),
                ("kids", "Nursery rhyme sing-along playlist"),
            ],
            "jazz",
        ),
    ]
    return [make_row(ev, crit, opts, target, rng) for ev, crit, opts, target in seeds]


def build_test_rows(rng: random.Random) -> list[dict]:
    rows: list[dict] = []

    # 1. Multi-Episode Task Intent (72 rows: 9 per Intent, including tricky cross-domain cases)
    intent_cases = {
        "Debugging": [
            "[iTerm2 native 'pytest tests/test_auth.py — AssertionError' 55s keys=42 clicks=2 scroll=0% words=0 -> Brave stackoverflow.com/questions/* 'FastAPI Depends async session closed error' 130s keys=4 clicks=6 scroll=74% words=1620] category=Reference content_type=Docs",
            "[Alacritty native 'cargo build — error[E0597]: borrowed value does not live long enough' 62s keys=29 clicks=1 scroll=0% words=0 -> Brave users.rust-lang.org/t/* 'Lifetime mismatch in closure returning future' 145s keys=0 clicks=5 scroll=81% words=1340] category=Social content_type=Thread",
            "[Cursor native 'server.ts — TypeError: Cannot read properties of undefined' 80s keys=35 clicks=6 scroll=0% words=0 -> Brave youtube.com/watch 'Debugging Next.js App Router hydration mismatches' 195s keys=2 clicks=3 scroll=20% words=290] category=Entertainment content_type=Video",
            "[iTerm2 native 'kubectl logs pod/api-7f9c — CrashLoopBackOff' 40s keys=31 clicks=1 scroll=0% words=0 -> Brave github.com/kubernetes/ingress-nginx/issues/* 'OOMKilled on reload with large lua dict' 160s keys=6 clicks=7 scroll=79% words=2100] category=Work content_type=Code",
            "[Ghostty native 'zig build test — thread panic: index out of bounds' 50s keys=27 clicks=2 scroll=0% words=0 -> Brave google.com/search?q=* 'zig slice sentinel termination panic' 25s keys=22 clicks=3 scroll=35% words=310] category=Search content_type=Search",
            "[Warp native 'npm run build — Module not found: Can not resolve fs' 38s keys=19 clicks=2 scroll=0% words=0 -> Brave nextjs.org/docs/messages/* 'Module Not Found — Client Component Server Import' 95s keys=0 clicks=4 scroll=68% words=890] category=Reference content_type=Docs",
            "[iTerm2 native 'lldb target/debug/atoshi — EXC_BAD_ACCESS' 90s keys=44 clicks=3 scroll=0% words=0 -> Brave docs.rs/objc2/* 'objc2::rc::Retained safety invariants' 115s keys=2 clicks=5 scroll=72% words=1540] category=Reference content_type=Docs",
            "[Terminal native 'docker compose up — bind: address already in use 5432' 30s keys=24 clicks=1 scroll=0% words=0 -> Brave serverfault.com/questions/* 'Find process holding port 5432 on macOS' 65s keys=0 clicks=3 scroll=60% words=740] category=Reference content_type=Docs",
            "[Xcode native 'Thread 1: Fatal error: Unexpectedly found nil' 75s keys=18 clicks=8 scroll=0% words=0 -> Brave developer.apple.com/forums/thread/* 'WKWebView snapshot nil image on offscreen window' 140s keys=3 clicks=5 scroll=83% words=1280] category=Reference content_type=Thread",
        ],
        "CodeReview": [
            "[Brave github.com/anthropics/claude-code/pull/* 'feat: add MCP stdio timeout guard #419' 210s keys=8 clicks=16 scroll=84% words=1840] category=Work content_type=Code",
            "[Brave gitlab.com/org/payments/-/merge_requests/* 'Refactor Stripe webhook idempotency keys (!88)' 265s keys=12 clicks=19 scroll=91% words=2420] category=Work content_type=Code",
            "[Slack native 'engineering-prs' 20s keys=0 clicks=2 scroll=0% words=0 -> Brave github.com/ggml-org/llama.cpp/pull/* 'metal: optimize q8_0 matrix-vector kernel' 185s keys=4 clicks=14 scroll=77% words=1690] category=Work content_type=Code",
            "[Brave github.com/vercel/next.js/commit/* 'fix(turbopack): invalidate css module graph' 125s keys=0 clicks=9 scroll=73% words=1120] category=Work content_type=Code",
            "[Brave reviewable.io/reviews/*/* 'Review CR-302: seal ledger entries with SHA-256 chain' 230s keys=15 clicks=21 scroll=89% words=1980] category=Work content_type=Code",
            "[Brave github.com/rust-lang/rust/pull/* 'Rollup of 7 pull requests — files changed (24)' 175s keys=3 clicks=17 scroll=82% words=2750] category=Work content_type=Code",
            "[Brave phabricator.intern.example/D* 'D9412: Add rate-limit bucket per peer PID' 195s keys=9 clicks=13 scroll=86% words=1530] category=Work content_type=Code",
            "[Brave github.com/astral-sh/uv/pull/* 'resolver: avoid duplicate wheel metadata fetch' 150s keys=2 clicks=11 scroll=79% words=1410] category=Work content_type=Code",
            "[Brave bitbucket.org/team/core/pull-requests/* 'PR #74: Migrate key storage to macOS Keychain' 205s keys=11 clicks=15 scroll=88% words=1760] category=Work content_type=Code",
        ],
        "DocsLookup": [
            "[Neovim native 'src/mcp.rs' 140s keys=95 clicks=2 scroll=0% words=0 -> Brave modelcontextprotocol.io/specification/* 'Tools — Model Context Protocol Specification' 88s keys=2 clicks=5 scroll=64% words=1580] category=Reference content_type=Docs",
            "[Zed native 'extension/background.js' 95s keys=70 clicks=3 scroll=0% words=0 -> Brave developer.chrome.com/docs/extensions/reference/api/history 'chrome.history — Chrome Developers' 72s keys=0 clicks=4 scroll=58% words=1390] category=Reference content_type=Docs",
            "[VS Code native 'queries.sql' 110s keys=82 clicks=4 scroll=0% words=0 -> Brave postgresql.org/docs/current/* '9.16. JSON Functions and Operators — PostgreSQL' 80s keys=4 clicks=6 scroll=55% words=2200] category=Reference content_type=Docs",
            "[Cursor native 'app.py' 85s keys=61 clicks=3 scroll=0% words=0 -> Brave ai.google.dev/gemini-api/docs/* 'Decisions API Reference — Google AI for Developers' 92s keys=1 clicks=5 scroll=69% words=1740] category=Reference content_type=Docs",
            "[Xcode native 'MenuBar.swift' 120s keys=74 clicks=5 scroll=0% words=0 -> Brave developer.apple.com/documentation/appkit/nsstatusitem 'NSStatusItem | Apple Developer Documentation' 64s keys=0 clicks=3 scroll=52% words=920] category=Reference content_type=Docs",
            "[iTerm2 native 'fish' 25s keys=18 clicks=1 scroll=0% words=0 -> Brave man7.org/linux/man-pages/man7/* 'unix(7) — Linux manual page (SO_PEERCRED)' 78s keys=0 clicks=2 scroll=61% words=1890] category=Reference content_type=Docs",
            "[Zed native 'Cargo.toml' 45s keys=29 clicks=2 scroll=0% words=0 -> Brave docs.rs/chacha20poly1305/latest/* 'XChaCha20Poly1305 in chacha20poly1305 - Rust' 68s keys=0 clicks=4 scroll=57% words=840] category=Reference content_type=Docs",
            "[VS Code native 'styles.css' 70s keys=53 clicks=3 scroll=0% words=0 -> Brave developer.mozilla.org/en-US/docs/Web/CSS/color_value/color-mix 'color-mix() — CSS: Cascading Style Sheets | MDN' 59s keys=0 clicks=3 scroll=63% words=1260] category=Reference content_type=Docs",
            "[PyCharm native 'train.py' 105s keys=68 clicks=4 scroll=0% words=0 -> Brave huggingface.co/docs/peft/* 'LoRA — Parameter-Efficient Fine-Tuning Methods' 84s keys=2 clicks=5 scroll=60% words=1650] category=Reference content_type=Docs",
        ],
        "DeepReading": [
            "[Brave arxiv.org/html/* 'Calibrated System-One Decision Models via Single-Pass Token Logits' 420s keys=0 clicks=4 scroll=94% words=6800] category=Learning content_type=Article",
            "[Brave stratechery.com/*/* 'Aggregators, Agents, and Local User Context' 310s keys=0 clicks=2 scroll=89% words=3450] category=News content_type=Article",
            "[Brave youtube.com/watch 'Andrej Karpathy — Deep Dive into LLMs and Post-Training (Full Lecture)' 600s keys=1 clicks=2 scroll=10% words=410] category=Entertainment content_type=Video",
            "[Brave lwn.net/Articles/* 'How io_uring handles registered ring buffers in Linux 6.12' 285s keys=0 clicks=3 scroll=91% words=3900] category=News content_type=Article",
            "[Brave gwern.net/* 'Scaling Laws for Small Specialist Models' 390s keys=0 clicks=5 scroll=86% words=7200] category=Learning content_type=Article",
            "[Brave ft.com/content/* 'The Big Read: Europe industrial energy transition' 260s keys=0 clicks=2 scroll=88% words=2950] category=News content_type=Article",
            "[Brave youtube.com/watch 'Jon Gjengset — Crust of Rust: Atomics and Memory Ordering' 540s keys=2 clicks=1 scroll=12% words=350] category=Entertainment content_type=Video",
            "[Brave inkandswitch.com/* 'Local-First Software: You Own Your Data, in spite of the Cloud' 375s keys=0 clicks=4 scroll=95% words=5600] category=Learning content_type=Article",
            "[Brave newyorker.com/magazine/*/* 'Annals of Science: Mapping the Human Connectome' 330s keys=0 clicks=2 scroll=90% words=4800] category=News content_type=Article",
        ],
        "Writing": [
            "[Brave docs.google.com/document/d/* 'HackBerlin Architecture Pitch & Demo Script' 300s keys=520 clicks=9 scroll=50% words=1150] category=Work content_type=Other",
            "[Obsidian native '0006-calibrated-decision-backends.md' 275s keys=468 clicks=6 scroll=0% words=0] category=Work content_type=Other",
            "[Brave github.com/org/atoshi/issues/new 'Proposal: Hash-chained consent ledger specification' 210s keys=340 clicks=7 scroll=42% words=620] category=Work content_type=Code",
            "[Brave mail.google.com/mail/u/* 'Compose: Follow-up on Series A technical due diligence' 185s keys=295 clicks=5 scroll=30% words=480] category=Communication content_type=Chat",
            "[Zed native 'crates/atoshi/src/backends.rs' 290s keys=490 clicks=8 scroll=0% words=0] category=Work content_type=Other",
            "[Brave notion.so/*/* 'Q4 Product Roadmap — Privacy & Twin Milestones' 250s keys=385 clicks=12 scroll=55% words=940] category=Work content_type=Other",
            "[Brave overleaf.com/project/* 'LaTeX: Evaluation of On-Device Small Language Models' 320s keys=510 clicks=10 scroll=48% words=2300] category=Learning content_type=Other",
            "[Slack native 'team-berlin' 150s keys=260 clicks=4 scroll=0% words=0] category=Communication content_type=Other",
            "[Brave substack.com/publish/post/* 'Draft: Why Your AI Agent Should Ask, Never Scrape' 280s keys=445 clicks=8 scroll=60% words=1320] category=Work content_type=Other",
        ],
        "Research": [
            "[Brave google.com/search?q=* 'model2vec vs fastembed rust memory footprint' 22s keys=34 clicks=4 scroll=45% words=340 -> Brave reddit.com/r/rust/comments/* 'Comparing lightweight embedding crates in pure Rust' 155s keys=0 clicks=8 scroll=82% words=2150] category=Social content_type=Thread",
            "[Brave x.com/search?q=* 'SemIf OpenJev llama.cpp logprobs' 65s keys=24 clicks=7 scroll=78% words=890 -> Brave x.com/*/status/* 'Thread: How we calibrated Qwen3-0.6B with temperature scaling (1/9)' 140s keys=0 clicks=6 scroll=88% words=1120] category=Social content_type=Thread",
            "[Brave news.ycombinator.com/item 'Show HN: Run 0.6B distilled classifiers in 35ms on M-series Macs' 175s keys=0 clicks=11 scroll=85% words=3100] category=Social content_type=Thread",
            "[Brave duckduckgo.com/?q=* 'hyprland ext-idle-notify-v1 wayland protocol' 19s keys=31 clicks=3 scroll=38% words=280 -> Brave wiki.hyprland.org/* 'Hyprland IPC & Socket2 Event Stream' 120s keys=0 clicks=6 scroll=74% words=1480] category=Reference content_type=Docs",
            "[Brave scholar.google.com/scholar?q=* 'implicit feedback dwell time calibration Hu Koren' 48s keys=36 clicks=6 scroll=62% words=780 -> Brave dl.acm.org/doi/* 'Collaborative Filtering for Implicit Feedback Datasets' 110s keys=0 clicks=4 scroll=58% words=1640] category=Learning content_type=Other",
            "[Brave perplexity.ai/search/* 'Compare XChaCha20-Poly1305 vs AES-256-GCM nonce misuse resistance' 135s keys=42 clicks=5 scroll=76% words=1290] category=AI content_type=Other",
            "[Brave lobste.rs/s/*/* 'Tradeoffs of Unix domain socket peer credentials on macOS vs Linux' 160s keys=0 clicks=9 scroll=84% words=2280] category=Social content_type=Thread",
            "[Brave google.com/search?q=* 'best night train Berlin to Zurich sleeper cabin' 24s keys=29 clicks=4 scroll=50% words=320 -> Brave seat61.com/* 'Nightjet sleeper trains from Berlin to Switzerland' 165s keys=0 clicks=7 scroll=80% words=2700] category=Reference content_type=Article",
            "[Brave github.com/search?q=* 'LOCAL_PEERPID rust getsockopt macos' 55s keys=26 clicks=8 scroll=70% words=940 -> Brave github.com/tokio-rs/tokio/blob/* 'tokio/src/net/unix/ucred.rs' 95s keys=0 clicks=4 scroll=66% words=1050] category=Work content_type=Code",
        ],
        "Shopping": [
            "[Brave idealo.de/preisvergleich/* 'Apple MacBook Air M4 24GB 512GB Preisvergleich' 115s keys=11 clicks=14 scroll=78% words=1320 -> Brave cyberport.de/* 'MacBook Air 13 Zoll M4 Mitternacht auf Lager' 90s keys=0 clicks=8 scroll=62% words=980] category=Shopping content_type=Product",
            "[Brave rtings.com/monitor/reviews/* 'Dell UltraSharp U2723QE vs LG 27GP950 Side-by-Side' 180s keys=4 clicks=12 scroll=85% words=3200 -> Brave amazon.de/*/dp/* 'Dell UltraSharp U2723QE 27 Zoll 4K USB-C Hub Monitor' 95s keys=0 clicks=7 scroll=64% words=1510] category=Shopping content_type=Product",
            "[Brave thomann.de/de/* 'Shure MV7+ Podcast Microphone Bundle' 130s keys=6 clicks=11 scroll=72% words=1180] category=Shopping content_type=Product",
            "[Brave decathlon.de/p/* 'Gravel Bike Triban GRVL 520 Rahmengröße M' 145s keys=3 clicks=15 scroll=80% words=1420] category=Shopping content_type=Product",
            "[Brave keychron.de/products/* 'Keychron Q1 Max QMK/VIA Wireless Custom Mechanical Keyboard' 120s keys=2 clicks=13 scroll=76% words=1290] category=Shopping content_type=Product",
            "[Brave zalando.de/* 'Patagonia Torrentshell 3L Regenjacke Herren' 105s keys=5 clicks=16 scroll=74% words=860] category=Shopping content_type=Product",
            "[Brave reichelt.de/* 'Raspberry Pi 5 8GB Starter Kit inkl. NVMe HAT' 110s keys=7 clicks=10 scroll=69% words=1040] category=Shopping content_type=Product",
            "[Brave wirecutter.nytimes.com/reviews/* 'The Best Carry-On Travel Backpacks of 2026' 150s keys=0 clicks=9 scroll=82% words=2800 -> Brave osprey.com/eu/* 'Farpoint 40 Travel Pack' 88s keys=0 clicks=8 scroll=66% words=920] category=Shopping content_type=Product",
            "[Brave bike-components.de/de/* 'Continental Grand Prix 5000 S TR 28-622 Tubeless Reifen' 98s keys=4 clicks=11 scroll=71% words=970] category=Shopping content_type=Product",
        ],
        "FeedSkimming": [
            "[Brave x.com/home 'Home / X' 140s keys=0 clicks=2 scroll=96% words=820] category=Social content_type=Feed",
            "[Brave instagram.com/reels/* 'Reels • Instagram' 95s keys=0 clicks=1 scroll=20% words=60] category=Social content_type=Short",
            "[Brave reddit.com/ 'Reddit — Dive into anything' 110s keys=0 clicks=3 scroll=92% words=1150] category=Social content_type=Feed",
            "[Brave youtube.com/ '(4) YouTube' 75s keys=0 clicks=2 scroll=85% words=540 -> Brave youtube.com/shorts/* 'Street food in Osaka in 30 seconds' 24s keys=0 clicks=1 scroll=10% words=35] category=Entertainment content_type=Short",
            "[Brave bsky.app/ 'Bluesky — Following Feed' 125s keys=0 clicks=2 scroll=94% words=790] category=Social content_type=Feed",
            "[Brave tiktok.com/foryou 'For You — TikTok' 130s keys=0 clicks=1 scroll=15% words=50] category=Social content_type=Short",
            "[Brave linkedin.com/feed/ 'Feed | LinkedIn' 85s keys=0 clicks=2 scroll=88% words=910] category=Social content_type=Feed",
            "[Brave news.ycombinator.com/ 'Hacker News' 28s keys=0 clicks=1 scroll=75% words=620 -> Brave x.com/explore 'Explore / X' 42s keys=0 clicks=1 scroll=89% words=480] category=Social content_type=Feed",
            "[Brave threads.net/ 'Threads' 90s keys=0 clicks=2 scroll=91% words=710] category=Social content_type=Feed",
        ],
    }

    for target, evidences in intent_cases.items():
        for ev in evidences:
            rows.append(make_row(ev, INTENT_QUESTION, INTENT_OPTIONS, target, rng))

    # 2. Unknown-Site Category (24 rows)
    unknown_site_cases = [
        ("[Brave fly.io/dashboard/* 'atoshi-relay · Machines · Fly.io' 140s keys=12 clicks=9 scroll=55% words=640] category=Unclassified content_type=Other", "Work"),
        ("[Brave grafana.internal.corp/d/* 'API p99 Latency & Error Budget' 165s keys=4 clicks=11 scroll=60% words=520] category=Unclassified content_type=Other", "Work"),
        ("[Brave raycast.com/store 'Raycast Store — Productivity Extensions' 95s keys=8 clicks=7 scroll=68% words=890] category=Unclassified content_type=Other", "Work"),
        ("[Brave mitpress.mit.edu/* 'Structure and Interpretation of Computer Programs — Chapter 4' 310s keys=0 clicks=4 scroll=87% words=4900] category=Unclassified content_type=Other", "Learning"),
        ("[Brave brilliant.org/courses/* 'Information Theory: Kullback-Leibler Divergence' 240s keys=9 clicks=16 scroll=72% words=1350] category=Unclassified content_type=Other", "Learning"),
        ("[Brave 3blue1brown.com/lessons/* 'Attention in Transformers, visually explained' 280s keys=0 clicks=5 scroll=84% words=3100] category=Unclassified content_type=Other", "Learning"),
        ("[Brave caniuse.com/* 'CSS oklch() and color-mix() browser support tables' 65s keys=6 clicks=4 scroll=58% words=980] category=Unclassified content_type=Other", "Reference"),
        ("[Brave devdocs.io/sqlite/* 'SQLite Pragma Statements — DevDocs' 82s keys=10 clicks=5 scroll=64% words=1760] category=Unclassified content_type=Other", "Reference"),
        ("[Brave unicode-explorer.com/b/* 'Geometric Shapes Block U+25A0..U+25FF' 50s keys=3 clicks=4 scroll=52% words=740] category=Unclassified content_type=Other", "Reference"),
        ("[Brave restofworld.org/*/* 'How Southeast Asia couriers built custom dispatch tools' 220s keys=0 clicks=3 scroll=88% words=2650] category=Unclassified content_type=Other", "News"),
        ("[Brave zeit.de/digital/* 'Digitalpolitik: Ende-zu-Ende-Verschlüsselung in Europa' 195s keys=0 clicks=2 scroll=83% words=2180] category=Unclassified content_type=News", "News"),
        ("[Brave semafor.com/article/*/* 'Chipmakers race to package HBM4 memory' 150s keys=0 clicks=2 scroll=79% words=1420] category=Unclassified content_type=Other", "News"),
        ("[Brave hachyderm.io/deck 'Hachyderm.io — Mastodon Home Timeline' 130s keys=5 clicks=6 scroll=90% words=1120] category=Unclassified content_type=Other", "Social"),
        ("[Brave tildes.net/~comp 'Tildes — ~comp programming discussions' 145s keys=0 clicks=8 scroll=81% words=1890] category=Unclassified content_type=Other", "Social"),
        ("[Brave letterboxd.com/films/popular 'Popular Films This Week • Letterboxd' 110s keys=4 clicks=9 scroll=77% words=960] category=Unclassified content_type=Other", "Social"),
        ("[Brave mubi.com/en/showing 'Now Showing on MUBI — Curated Cinema' 175s keys=2 clicks=7 scroll=65% words=820] category=Unclassified content_type=Other", "Entertainment"),
        ("[Brave bandcamp.com/discover 'Ambient & Modern Classical Releases | Bandcamp' 160s keys=3 clicks=10 scroll=74% words=910] category=Unclassified content_type=Other", "Entertainment"),
        ("[Brave lichess.org/* 'Bullet 1+0 Rated Chess Arena' 240s keys=2 clicks=68 scroll=10% words=210] category=Unclassified content_type=Other", "Entertainment"),
        ("[Brave manufactum.de/* 'Gusseiserner Bräter 26cm — Manufactum Warenkatalog' 125s keys=4 clicks=11 scroll=73% words=1140] category=Unclassified content_type=Other", "Shopping"),
        ("[Brave framework.work/products/* 'Framework Laptop 13 DIY Edition Configuration' 155s keys=6 clicks=14 scroll=78% words=1380] category=Unclassified content_type=Other", "Shopping"),
        ("[Brave distillabs.ai/docs/* 'Distil Labs — Fine-tuning Small Language Models' 170s keys=8 clicks=9 scroll=82% words=1620] category=Unclassified content_type=Other", "AI"),
        ("[Brave aistudio.google.com/apps/* 'Google AI Studio — Decisions Playground (gemini-decision-1)' 190s keys=38 clicks=12 scroll=50% words=740] category=Unclassified content_type=Other", "AI"),
        ("[Brave localhost/* '127.0.0.1:5173 — Loading...' 8s keys=0 clicks=1 scroll=0% words=4] category=Unclassified content_type=Other", "Unclassified"),
        ("[Brave captive.apple.com/hotspot-detect.html 'Success — Wi-Fi Portal' 6s keys=0 clicks=1 scroll=0% words=12] category=Unclassified content_type=Other", "Unclassified"),
    ]
    for ev, target in unknown_site_cases:
        rows.append(make_row(ev, CATEGORY_QUESTION, CATEGORY_OPTIONS, target, rng))

    # 3. Context-Aware Agent Ask over Twin totals (24 rows)
    ask_cases = [
        (
            "{topics: [Programming Languages 50%, Espresso & Coffee 20%, Running 15%], formats: [Article 55%, Video 30%], task_intents: [Debugging 45%, DeepReading 25%], median_focus_min: 42, checks: 3}",
            "The user just finished a 2-hour debugging marathon and has 6 minutes while making coffee; pick a light watch.",
            [("a", "5-minute dialing-in light-roast espresso extraction video"), ("b", "55-minute LLVM backend register allocation lecture"), ("c", "4,000-word Linux scheduler patch series"), ("d", " celebrity gossip tabloid roundup")],
            "a",
        ),
        (
            "{topics: [Systems Architecture 40%, Classical History 30%, Jazz 15%], formats: [Article 70%, Video 15%], task_intents: [DeepReading 55%, Research 25%], median_focus_min: 46, checks: 2}",
            "The user has an uninterrupted Sunday morning hour for a deep non-technical long-read; which article fits best?",
            [("a", "Long-form essay on trade routes of the late Roman Republic"), ("b", "Zero-copy kernel networking in Rust"), ("c", "60-second TikTok history meme"), ("d", "Crypto memecoin launch thread")],
            "a",
        ),
        (
            "{topics: [Machine Learning 45%, Bundesliga Soccer 30%, Photography 15%], formats: [Video 50%, Thread 30%], task_intents: [Research 40%, FeedSkimming 30%], median_focus_min: 18, checks: 14}",
            "Pick the best technical talk for preparing our hackathon fine-tuning demo tonight.",
            [("a", "Practical LoRA distillation and GGUF quantization for <1B models"), ("b", "Bayern vs Dortmund post-match press conference"), ("c", "35mm street photography lens comparison"), ("d", " sourdough starter hydration guide")],
            "a",
        ),
        (
            "{topics: [Cybersecurity 40%, Alpine Hiking 30%, Indie Games 20%], formats: [Article 60%, Docs 25%], task_intents: [CodeReview 35%, DeepReading 35%], median_focus_min: 38, checks: 4}",
            "The user is planning a summer offline trip away from screens and wants relevant reading; pick the best match.",
            [("a", "Hut-to-hut Dolomites Alta Via 1 route and gear guide"), ("b", "CVE-2026 kernel privilege escalation writeup"), ("c", "Kubernetes RBAC hardening checklist"), ("d", "Hollywood box office weekend rankings")],
            "a",
        ),
        (
            "{topics: [Frontend Design 40%, Industrial Design 30%, Synth Music 20%], formats: [Article 45%, Video 40%], task_intents: [Writing 35%, Research 35%], median_focus_min: 29, checks: 6}",
            "Which CSS / UI technical reference would help the user polish a minimal SVG dashboard right now?",
            [("a", "Perceptual color scales in oklch() and crisp SVG stroke layout"), ("b", "Teenage Engineering OP-XY ambient jam"), ("c", "Dieter Rams Braun exhibition catalog"), ("d", "PostgreSQL vacuum tuning guide")],
            "a",
        ),
        (
            "{topics: [Distributed Systems 45%, Formula 1 25%, Baking 20%], formats: [Video 45%, Article 40%], task_intents: [Debugging 40%, DeepReading 30%], median_focus_min: 34, checks: 5}",
            "User asks: 'Give me something relaxing for dinner time—strictly NO computers or engineering.'",
            [("a", " Monaco qualifying telemetry and tire strategy breakdown"), ("b", "Designing linearizable Raft snapshots"), ("c", "Debugging eBPF verifier rejections"), ("d", "Enterprise SaaS pricing benchmark")],
            "a",
        ),
        (
            "{topics: [Rust 50%, Privacy Tech 30%, Cycling 15%], formats: [Docs 45%, Article 40%], task_intents: [DocsLookup 40%, Writing 35%], median_focus_min: 44, checks: 3}",
            "Which library documentation is most relevant to the user's primary engineering work?",
            [("a", "XChaCha20-Poly1305 AEAD sealing and macOS Keychain APIs in Rust"), ("b", "Shimano Di2 derailleur firmware manual"), ("c", "React Native animations tutorial"), ("d", "WordPress WooCommerce SEO plugin docs")],
            "a",
        ),
        (
            "{topics: [Climate Tech 40%, Urbanism 35%, Board Games 15%], formats: [Article 65%, Thread 20%], task_intents: [DeepReading 50%, Research 30%], median_focus_min: 41, checks: 3}",
            "The user wants a quick 3-minute discussion thread rather than a 30-minute essay, still matching their main interests.",
            [("a", "Short thread comparing Berlin tram priority signal rollouts"), ("b", "45-page IEA grid-scale battery storage PDF report"), ("c", "Celebrity fashion gala slideshow"), ("d", "C++26 template metaprogramming draft")],
            "a",
        ),
        (
            "{topics: [Biotech 45%, Trail Running 30%, Specialty Tea 15%], formats: [Article 60%, Video 25%], task_intents: [DeepReading 50%, Shopping 20%], median_focus_min: 39, checks: 4}",
            "The user is comparing gear to buy for an upcoming mountain race; which page fits?",
            [("a", "Side-by-side review of lightweight carbon trail-running poles and hydration vests"), ("b", "CRISPR base-editing clinical trial phase-2 readout"), ("c", "Taiwanese high-mountain oolong roasting guide"), ("d", "Mechanical gaming mouse RGB comparison")],
            "a",
        ),
        (
            "{topics: [Compilers 45%, Chess 30%, Sci-Fi Books 20%], formats: [Video 50%, Article 35%], task_intents: [Debugging 35%, DeepReading 35%], median_focus_min: 36, checks: 5}",
            "Pick a 10-minute video for a lunch break that avoids work/coding.",
            [("a", "Magnus Carlsen 10-minute endgame squeeze analysis"), ("b", " Cranelift SSA register allocator walkthrough"), ("c", "MLIR dialect conversion tutorial"), ("d", "Quarterly tax accounting webinar")],
            "a",
        ),
        (
            "{topics: [Economics 40%, European Politics 0%, Woodworking 35%, Acoustic Guitar 20%], formats: [Video 55%, Article 35%], task_intents: [DeepReading 40%, Shopping 25%], median_focus_min: 33, checks: 4}",
            "Recommend a hands-on weekend project tutorial aligned with the user's hobbies.",
            [("a", "Hand-cut Japanese dovetail joinery for a small desk tray"), ("b", "Central bank reserve repo operations paper"), ("c", "Kubernetes service mesh latency benchmark"), ("d", " Reality TV recap podcast")],
            "a",
        ),
        (
            "{topics: [iOS & macOS Dev 50%, Minimalist UI 30%, Ramen 15%], formats: [Docs 40%, Code 35%], task_intents: [CodeReview 40%, DocsLookup 35%], median_focus_min: 40, checks: 3}",
            "Which pull request example would the user find most useful right now?",
            [("a", "Zero-polling NSWorkspace + AXObserver focus sensor in Rust objc2"), ("b", "Windows Win32 DirectX12 shader pipeline PR"), ("c", "PHP Laravel blade form validation PR"), ("d", " Homemade chashu pork belly recipe")],
            "a",
        ),
        (
            "{topics: [AI Agents 45%, Cryptography 30%, Bouldering 20%], formats: [Article 50%, Code 30%], task_intents: [Writing 40%, Research 35%], median_focus_min: 37, checks: 5}",
            "The user is drafting a security ADR on how external AI Agents access local user data; pick the most relevant reference.",
            [("a", "Capability-based consent prompts and hash-chained audit ledgers for MCP servers"), ("b", "Indoor V6 overhang heel-hook technique video"), ("c", "Zero-shot image segmentation benchmark"), ("d", "E-commerce checkout conversion A/B test")],
            "a",
        ),
        (
            "{topics: [Databases 45%, Cycling 30%, Film Scores 20%], formats: [Article 55%, Video 30%], task_intents: [DeepReading 45%, FeedSkimming 15%], median_focus_min: 43, checks: 3}",
            "User wants background instrumental audio while coding for the next hour—which choice fits?",
            [("a", "60-minute minimalist synth & orchestral film-score focus mix"), ("b", "MVCC garbage collection in DuckDB article"), ("c", "Tour de France mountain stage text liveblog"), ("d", "Loud true-crime debate podcast")],
            "a",
        ),
        (
            "{topics: [Python ML 45%, Local LLMs 35%, Gardening 15%], formats: [Code 45%, Docs 35%], task_intents: [Debugging 45%, DocsLookup 30%], median_focus_min: 35, checks: 6}",
            "The user hit `NoMatchingPeftModuleError` merging a Qwen3.5 LoRA adapter; which snippet helps immediately?",
            [("a", "Load `AutoModelForImageTextToText` when architecture ends with `ForConditionalGeneration` before PEFT merge"), ("b", "Pruning tomato suckers in early summer"), ("c", "Training a ResNet-50 on CIFAR-10 from scratch"), ("d", "CSS flexbox centering cheat sheet")],
            "a",
        ),
        (
            "{topics: [Product Strategy 40%, Developer Tools 35%, Tennis 20%], formats: [Article 60%, Thread 25%], task_intents: [Writing 45%, Research 30%], median_focus_min: 31, checks: 7}",
            "The user has 4 minutes between calls and wants a quick sports update matching their Taste.",
            [("a", " Roland Garros quarterfinal 3-minute match point & stats recap"), ("b", "40-minute developer-led growth pricing keynote"), ("c", "2,500-word CLI ergonomics manifesto"), ("d", "NFL draft combine quarterback rankings")],
            "a",
        ),
        (
            "{topics: [Linux Desktop 45%, Wayland 30%, Mechanical Keyboards 20%], formats: [Docs 45%, Thread 35%], task_intents: [Research 45%, Shopping 20%], median_focus_min: 38, checks: 4}",
            "Which open-source issue should the user read to implement idle detection on Hyprland?",
            [("a", "Implementing `ext-idle-notify-v1` Wayland protocol listener in Rust without polling"), ("b", "macOS Cocoa NSStatusBar icon templating"), ("c", "Lubing tactile switches with Tribosys 3203"), ("d", "AWS Lambda cold-start tuning in Java")],
            "a",
        ),
        (
            "{topics: [WebAssembly 40%, Audio DSP 35%, Science Fiction 20%], formats: [Article 50%, Code 35%], task_intents: [DeepReading 45%, Debugging 30%], median_focus_min: 47, checks: 2}",
            "Pick a fiction book recommendation for a flight, matching the user's Taste.",
            [("a", "Hard sci-fi novel exploring consciousness uploads and distributed minds"), ("b", "SIMD audio ring-buffer lock-free queues in WebAssembly"), ("c", "WebAudio AudioWorklet glitch debugging guide"), ("d", "Regency romance bestseller")],
            "a",
        ),
        (
            "{topics: [TypeScript 45%, Browser Extensions 35%, Cooking 15%], formats: [Docs 50%, Code 30%], task_intents: [DocsLookup 45%, Debugging 35%], median_focus_min: 36, checks: 5}",
            "Which Chrome MV3 rule prevents the user's extension from draining battery?",
            [("a", "Avoid `setInterval` in content scripts; emit one summary on `visibilitychange` / `pagehide`"), ("b", "Poll `document.body.innerText` every 250ms with `setInterval`"), ("c", "Braised short-rib reduction sauce recipe"), ("d", "Webpack 4 legacy polyfill guide")],
            "a",
        ),
        (
            "{topics: [Quantization 45%, Apple Silicon 35%, Architecture 15%], formats: [Article 50%, Docs 30%], task_intents: [Research 45%, DeepReading 35%], median_focus_min: 40, checks: 3}",
            "The user needs sub-1B local model quantization advice on an M-series MacBook; which rule applies?",
            [("a", "Use `Q8_0` (~610 MB) rather than `Q4_K_M` for <1B models to avoid flipping close logit decisions"), ("b", "Rent an 8xH100 FP8 cluster for a 0.6B classifier"), ("c", "Bauhaus concrete facade restoration"), ("d", "Android Vulkan shader cache guide")],
            "a",
        ),
        (
            "{topics: [Information Retrieval 40%, Recommendation Systems 35%, Cinema 20%], formats: [Article 65%, Video 20%], task_intents: [DeepReading 50%, Research 30%], median_focus_min: 45, checks: 2}",
            "The user wants to understand why recent + long-term profiles beat a single exponential decay; pick the best citation.",
            [("a", "Koren (2009) Collaborative Filtering with Temporal Dynamics: pairing short-term Now with long-term baseline"), ("b", "Box-office marketing budgets for summer sequels"), ("c", "Basic HTML table styling tutorial"), ("d", "Cryptocurrency day-trading indicators")],
            "a",
        ),
        (
            "{topics: [Security Engineering 45%, Rust 35%, Rowing 15%], formats: [Code 45%, Article 40%], task_intents: [CodeReview 45%, Debugging 30%], median_focus_min: 42, checks: 3}",
            "Why should `curl` API requests from a desktop app pass headers via stdin `--config -` instead of `-H` CLI flags?",
            [("a", "Command-line arguments are world-readable in the process table (`ps`), leaking API keys to local processes"), ("b", "It compresses HTTP response bodies 10x faster"), ("c", "2,000m indoor rowing ergometer pacing plan"), ("d", "JavaScript CSS-in-JS bundle splitting")],
            "a",
        ),
        (
            "{topics: [Calibration & Uncertainty 45%, Small Models 35%, Jazz Piano 15%], formats: [Article 55%, Code 30%], task_intents: [Research 45%, Writing 30%], median_focus_min: 39, checks: 4}",
            "After fine-tuning a single-letter classifier, how should Atoshi turn raw option logprobs into honest Confidence?",
            [("a", "Fit a single temperature scalar `T` on the held-out validation set before `softmax(logits / T)`"), ("b", "Ask the model to write 'I am 93% sure' in prose"), ("c", "Bill Evans rootless voicings transcription"), ("d", "Randomly sample 50 completions at temperature 2.0")],
            "a",
        ),
        (
            "{topics: [Backend Go & Rust 45%, Travel 30%, Coffee 15%], formats: [Article 50%, Thread 30%], task_intents: [FeedSkimming 45%, Checks 25%], median_focus_min: 9, checks: 24}",
            "The user has been distracted (median focus 9 min, 24 quick site re-checks today) and wants a short actionable read, not a 1-hour lecture.",
            [("a", "4-minute practical guide to batching notifications and protecting 30-minute focus blocks"), ("b", "75-minute distributed consensus formal TLA+ proof lecture"), ("c", "300-page JVM garbage collector specification"), ("d", "Live crypto price ticker dashboard")],
            "a",
        ),
    ]
    for ev, crit, opts, target in ask_cases:
        rows.append(make_row(ev, crit, opts, target, rng))

    # 4. Unknown Native Desktop & CLI App Category (16 rows — zero-manual-work app classification)
    unknown_app_cases = [
        ("[Antigravity native 'decision.rs — hackBerlin' 295s keys=194 clicks=12 scroll=0% words=0] category=Unclassified content_type=Other", "Work"),
        ("[Docker Desktop native 'Containers — postgres-dev (running)' 85s keys=4 clicks=9 scroll=0% words=0] category=Unclassified content_type=Other", "Work"),
        ("[Activity Monitor native 'Activity Monitor — Memory (All Processes)' 65s keys=2 clicks=7 scroll=0% words=0] category=Unclassified content_type=Other", "Work"),
        ("[Finder native 'hackBerlin — crates' 45s keys=6 clicks=11 scroll=0% words=0] category=Unclassified content_type=Other", "Work"),
        ("[Blender native 'twin_tree_scene.blend — Geometry Nodes' 340s keys=92 clicks=64 scroll=0% words=0] category=Unclassified content_type=Other", "Work"),
        ("[Anki native 'Spaced Repetition — Distributed Consensus Deck (34 due)' 260s keys=115 clicks=8 scroll=0% words=0] category=Unclassified content_type=Other", "Learning"),
        ("[Calibre E-book Viewer native 'Designing Data-Intensive Applications — Ch. 9' 410s keys=14 clicks=5 scroll=0% words=0] category=Unclassified content_type=Other", "Learning"),
        ("[Dash native 'Rust Standard Library — std::sync::mpsc' 70s keys=16 clicks=4 scroll=0% words=0] category=Unclassified content_type=Other", "Reference"),
        ("[Dictionary native 'Oxford Dictionary of English — epistemic' 28s keys=9 clicks=2 scroll=0% words=0] category=Unclassified content_type=Other", "Reference"),
        ("[NetNewsWire native 'Unread (18) — LWN.net & Ars Technica RSS' 190s keys=22 clicks=9 scroll=0% words=0] category=Unclassified content_type=Other", "News"),
        ("[IINA native 'Arrival (2016) 2160p BluRay.mkv' 1200s keys=2 clicks=1 scroll=0% words=0] category=Unclassified content_type=Other", "Entertainment"),
        ("[Ableton Live 12 native 'modular-ambient-sketch.als' 480s keys=85 clicks=74 scroll=0% words=0] category=Unclassified content_type=Other", "Entertainment"),
        ("[Steam native 'Balatro — Deckbuilder Run' 900s keys=18 clicks=210 scroll=0% words=0] category=Unclassified content_type=Other", "Entertainment"),
        ("[LM Studio native 'Local Server — Qwen3-0.6B-GGUF Q8_0' 145s keys=26 clicks=11 scroll=0% words=0] category=Unclassified content_type=Other", "AI"),
        ("[loginwindow native '' 420s keys=0 clicks=0 scroll=0% words=0] category=Unclassified content_type=Other", "Unclassified"),
        ("[Captive Network Assistant native 'Airport Free Wi-Fi' 14s keys=0 clicks=2 scroll=0% words=0] category=Unclassified content_type=Other", "Unclassified"),
    ]
    for ev, target in unknown_app_cases:
        rows.append(make_row(ev, APP_CATEGORY_QUESTION, CATEGORY_OPTIONS, target, rng))

    # 5. "Ask Your Twin" Personal Taste, Favorite Movie, Book, Music & Archetype Inference (24 rows)
    personal_taste_cases = [
        (
            "{topics: [Artificial Intelligence 36%, Science Fiction & Fantasy Films 26%, Philosophy 18%, Synth Music 12%], formats: [Video 50%, Article 38%], task_intents: [DeepReading 45%, Research 30%], median_focus_min: 46, checks: 3, x_topics: [AI Safety, Cyberpunk]}",
            "User asks: 'What is my favorite kind of movie, or the film I would love most tonight?'",
            [
                ("a", "Thought-provoking sci-fi drama about memory, language, and machine consciousness (e.g. Arrival / Her)"),
                ("b", "Fast-cut monster-truck demolition derby documentary"),
                ("c", "Victorianperiod etiquette parlor comedy"),
                ("d", "Holiday baking competition reality special"),
            ],
            "a",
        ),
        (
            "{topics: [Documentary & Nonfiction 34%, Investigative Journalism 28%, Classical History 22%], formats: [Video 55%, Article 40%], task_intents: [DeepReading 55%, Research 25%], median_focus_min: 51, checks: 2}",
            "User asks: 'Pick a Friday night movie that genuinely fits my Twin.'",
            [
                ("a", "Archival investigative documentary thriller uncovering historical espionage or financial whistleblowers"),
                ("b", "CGI superhero multiverse crossover spectacle"),
                ("c", "Teen spring-break slasher sequel"),
                ("d", "30-second vertical comedy skit compilation"),
            ],
            "a",
        ),
        (
            "{topics: [Comics & Animation 35%, Japanese Cuisine 25%, Indie & Alternative Music 22%, Visual Art & Design 18%], formats: [Video 60%, Article 25%], task_intents: [DeepReading 40%, FeedSkimming 25%], median_focus_min: 34, checks: 5}",
            "User asks: 'What movie vibe matches my Twin best?'",
            [
                ("a", "Hand-crafted Japanese animated feature rich in atmospheric art, food, and indie soundtrack (e.g. Studio Ghibli / Makoto Shinkai)"),
                ("b", "Wall Street algorithmic high-frequency trading legal deposition drama"),
                ("c", "Gritty submarine naval warfare simulation"),
                ("d", "Corporate ERP software keynote recording"),
            ],
            "a",
        ),
        (
            "{topics: [Cybersecurity 38%, Cryptography 28%, Investigative Journalism 20%], formats: [Article 50%, Video 35%], task_intents: [Debugging 40%, DeepReading 35%], median_focus_min: 43, checks: 3}",
            "User asks: 'If you had to guess my favorite thriller movie subgenre from my Twin, what is it?'",
            [
                ("a", "Grounded paranoid cyber-espionage & cryptographic whistleblower thriller (e.g. Sneakers / Citizenfour / Three Days of the Condor)"),
                ("b", "Musical Broadway tap-dance biopic"),
                ("c", "Medieval dragon jousting fantasy"),
                ("d", "Suburban home-renovation reality show"),
            ],
            "a",
        ),
        (
            "{topics: [Motorsports & Formula 1 38%, Mechanical Engineering 30%, Classic Vehicles 20%], formats: [Video 60%, Article 25%], task_intents: [DeepReading 35%, Research 35%], median_focus_min: 35, checks: 5}",
            "User asks: 'What movie would I rewatch happily on a Sunday afternoon?'",
            [
                ("a", "High-craft endurance racing biographical drama focused on engineering rivalries (e.g. Rush / Ford v Ferrari)"),
                ("b", "Silent experimental avant-garde poetry short"),
                ("c", "High-school prom queen musical"),
                ("d", " Haunted doll paranormal horror"),
            ],
            "a",
        ),
        (
            "{topics: [Indie Films 32%, Architecture 28%, Photographic & Digital Arts 24%], formats: [Video 45%, Article 45%], task_intents: [DeepReading 50%, Writing 25%], median_focus_min: 48, checks: 2}",
            "User asks: 'Which film director aesthetic fits my Twin best?'",
            [
                ("a", "Symmetrical framing, architectural precision, and dry literary wit (e.g. Wes Anderson / Kogonada)"),
                ("b", "Shaky-cam found-footage zombie chase"),
                ("c", "Non-stop explosions military action franchise"),
                ("d", "Daytime soap opera"),
            ],
            "a",
        ),
        (
            "{topics: [Systems Programming 42%, Science Fiction 25%, Space Exploration 20%], formats: [Article 60%, Docs 25%], task_intents: [DeepReading 45%, Writing 30%], median_focus_min: 49, checks: 2}",
            "User asks: 'What book should I read next based on my Twin?'",
            [
                ("a", "Hard science-fiction novel grounded in orbital mechanics, first-contact linguistics, and systems thinking (e.g. Project Hail Mary / Ted Chiang)"),
                ("b", "Celebrity tabloid memoir"),
                ("c", "5-minute airport business buzzword pamphlet"),
                ("d", "Toddler bedtime picture book"),
            ],
            "a",
        ),
        (
            "{topics: [Urbanism & Transit 36%, Architecture 30%, Economic History 22%], formats: [Article 70%, Thread 15%], task_intents: [DeepReading 55%, Research 30%], median_focus_min: 44, checks: 3}",
            "User asks: 'Recommend a non-fiction book I would genuinely finish.'",
            [
                ("a", "Deep historical study of how public transit, zoning, and infrastructure shaped modern cities (e.g. The Power Broker / Jane Jacobs)"),
                ("b", "Day-trading memecoins in 24 hours"),
                ("c", " Keto smoothie 7-day cleanse"),
                ("d", "JavaScript framework syntax quick-reference card"),
            ],
            "a",
        ),
        (
            "{topics: [Dance & Electronic Music 35%, Rust 40%, Minimalist Design 18%], formats: [Code 45%, Docs 30%], task_intents: [Writing 45%, Debugging 35%], median_focus_min: 47, checks: 2}",
            "User asks: 'What is my ideal coding soundtrack?'",
            [
                ("a", "Minimal dub-techno and modular ambient synth sets with steady hypnotic pulse and no vocals"),
                ("b", " Lyric-heavy comedy roast podcast"),
                ("c", "Top-40 radio commercial breaks"),
                ("d", "Heavy-metal live stadium crowd singalong"),
            ],
            "a",
        ),
        (
            "{topics: [Classical Music 34%, Mathematics 32%, Chess 22%], formats: [Article 55%, Video 30%], task_intents: [DeepReading 50%, Research 30%], median_focus_min: 53, checks: 1}",
            "User asks: 'What music matches my Twin's taste and focus style?'",
            [
                ("a", "Contrapuntal solo piano works — J.S. Bach Goldberg Variations"),
                ("b", "2-minute TikTok sped-up hyperpop mashups"),
                ("c", "Aggressive sports talk-radio call-in show"),
                ("d", " Reality dating show soundtrack"),
            ],
            "a",
        ),
        (
            "{topics: [Programming Languages 44%, Privacy Tech 28%, Linux Desktop 20%], formats: [Code 45%, Docs 35%], task_intents: [Writing 40%, Debugging 35%, CodeReview 15%], median_focus_min: 46, checks: 3}",
            "User asks: 'Describe my builder archetype based on my Twin.'",
            [
                ("a", "Systems & Privacy Craftsman: long uninterrupted coding blocks, low-dependency Rust/Linux tooling, and primary-source spec reading"),
                ("b", "High-Churn Social Growth Hacker: rapid tab-switching across ad dashboards and viral short-form feeds"),
                ("c", "Casual Mobile Shopper: brief marketplace browsing and deal hunting"),
                ("d", "Pure Passive Stream Watcher: hours of autoplay entertainment with zero authoring"),
            ],
            "a",
        ),
        (
            "{topics: [Product Design 38%, Frontend CSS 30%, Typography 22%], formats: [Article 45%, Code 35%], task_intents: [Writing 40%, Research 35%], median_focus_min: 33, checks: 5}",
            "User asks: 'What kind of creator archetype does my Twin show?'",
            [
                ("a", "Design Engineer: bridges perceptual typography, CSS layout craft, and interactive UI prototyping"),
                ("b", "Kernel Firmware Debugger: lives exclusively in hex dumps and JTAG traces"),
                ("c", "Quantitative Bond Trader: tracks yield curves and macro releases"),
                ("d", "Sports Highlights Aggregator"),
            ],
            "a",
        ),
        (
            "{topics: [Machine Learning 42%, Academic Papers 30%, Python 20%], formats: [Article 50%, Code 35%], task_intents: [DeepReading 40%, Debugging 35%], median_focus_min: 41, checks: 4, x_rhythm: [Evening 65%]}",
            "User asks: 'When and how do I do my best thinking according to my Twin?'",
            [
                ("a", "Sustained ~40-minute deep-reading and ML experimentation blocks, peaking in the evening with low distraction checks"),
                ("b", "2-minute fragmented micro-sessions every morning with 40+ social checks"),
                ("c", "Purely offline midday phone calls with zero reading"),
                ("d", "Late-night e-commerce shopping sprees"),
            ],
            "a",
        ),
        (
            "{topics: [Hiking & Camping 34%, Photography 28%, Specialty Coffee 20%], formats: [Article 50%, Video 35%], task_intents: [Research 45%, Shopping 20%], median_focus_min: 30, checks: 4}",
            "User asks: 'Suggest a Saturday offline plan that fits who I actually am.'",
            [
                ("a", "Sunrise ridge hike with a 35mm camera followed by a third-wave pour-over cafe stop"),
                ("b", "12-hour indoor mall slot-machine marathon"),
                ("c", "Corporate tax compliance seminar"),
                ("d", " Binge-watching 9 hours of daytime infomercials"),
            ],
            "a",
        ),
        (
            "{topics: [Soccer 40%, Data Visualization 32%, Journalism 20%], formats: [Article 50%, Thread 30%], task_intents: [Research 45%, DeepReading 35%], median_focus_min: 32, checks: 6}",
            "User asks: 'Which newsletter or blog would instantly become my favorite?'",
            [
                ("a", "Tactical football analytics newsletter pairing expected-goals (xG) pass maps with long-form match storytelling"),
                ("b", "Celebrity astrology daily horoscopes"),
                ("c", " unmoderated penny-stock pump alerts"),
                ("d", " Lawn-mower carburetor repair bulletin"),
            ],
            "a",
        ),
        (
            "{topics: [Japanese Cuisine 36%, Ramen 26%, Travel 24%], formats: [Video 50%, Article 40%], task_intents: [DeepReading 40%, Research 40%], median_focus_min: 31, checks: 4}",
            "User asks: 'What documentary or food show would I love tonight?'",
            [
                ("a", "Quiet observational documentary following artisan ramen & izakaya masters across Tokyo and Kyushu (e.g. Jiro Dreams of Sushi / Ramen Heads)"),
                ("b", "Loud competitive eating hot-dog contest"),
                ("c", "Enterprise cloud billing webinar"),
                ("d", "Monster truck stunt compilation"),
            ],
            "a",
        ),
        (
            "{topics: [Board Games 35%, Strategy Games 32%, Medieval History 22%], formats: [Video 45%, Thread 35%], task_intents: [Research 45%, DeepReading 30%], median_focus_min: 37, checks: 4}",
            "User asks: 'What game would I enjoy most with friends this weekend?'",
            [
                ("a", "Asymmetric historical Eurogame with deep resource & diplomatic strategy"),
                ("b", "Mindless coin-flip Toddler slot toy"),
                ("c", "twitch-reflex mobile microtransaction clicker"),
                ("d", "Spreadsheet payroll audit"),
            ],
            "a",
        ),
        (
            "{topics: [Comedy Films 36%, Screenwriting 28%, Indie Cinema 24%], formats: [Video 55%, Article 35%], task_intents: [Writing 40%, DeepReading 35%], median_focus_min: 36, checks: 4}",
            "User asks: 'What movie should I put on tonight — strictly something funny and smart, NOT dark or bleak?'",
            [
                ("a", "Sharp dialogue-driven ensemble dark-wit comedy with tight screenplay structure (e.g. In Bruges / Knives Out / The Grand Budapest Hotel)"),
                ("b", "3-hour bleak post-apocalyptic famine tragedy"),
                ("c", "Silent industrial metallurgy instructional reel"),
                ("d", "3-hour C++ memory model lecture"),
            ],
            "a",
        ),
        (
            "{topics: [Climate Science 38%, Ocean & Marine Life 28%, Photography 22%], formats: [Video 55%, Article 35%], task_intents: [DeepReading 45%, Research 30%], median_focus_min: 40, checks: 3}",
            "User asks: 'Pick a visually stunning evening watch that matches my Twin.'",
            [
                ("a", "4K blue-chip deep-ocean cinematography documentary exploring marine ecosystems"),
                ("b", "Indoor fluorescent office cubicle sitcom"),
                ("c", " High-frequency forex scalping livestream"),
                ("d", "Celebrity courtroom gossip recap"),
            ],
            "a",
        ),
        (
            "{topics: [Startup Strategy 38%, Developer Tools 34%, Biographies 20%], formats: [Article 60%, Audio 25%], task_intents: [DeepReading 45%, Writing 35%], median_focus_min: 39, checks: 4}",
            "User asks: 'What podcast episode style fits my commute?'",
            [
                ("a", "In-depth founder & engineering-history biography dissecting how iconic developer tools were built"),
                ("b", " Prank-call shock-jock morning radio"),
                ("c", "Unscripted 4-hour video-game rage stream"),
                ("d", " Celebrity breakup rumor mill"),
            ],
            "a",
        ),
        (
            "{topics: [Bouldering & Climbing 38%, Alpine Mountaineering 32%, Documentary Films 20%], formats: [Video 60%, Article 30%], task_intents: [DeepReading 40%, Research 35%], median_focus_min: 35, checks: 4}",
            "User asks: 'What is my ultimate edge-of-seat movie pick?'",
            [
                ("a", "Big-wall alpine climbing documentary feature (e.g. Free Solo / The Dawn Wall / Touching the Void)"),
                ("b", "Parliamentary zoning committee C-SPAN replay"),
                ("c", "Victorian teacup appraisal show"),
                ("d", " Python packaging PEP debate video"),
            ],
            "a",
        ),
        (
            "{topics: [Jazz 35%, Neo-Noir Cinema 28%, Nightlife & Classic Cocktails 20%], formats: [Video 50%, Article 35%], task_intents: [DeepReading 45%, FeedSkimming 20%], median_focus_min: 38, checks: 3, x_rhythm: [Night 55%]}",
            "User asks: 'It is midnight — what classic film atmosphere matches my Twin?'",
            [
                ("a", "Rain-soaked 1960s French or Tokyo neo-noir crime classic with smoky jazz score (e.g. Le Samouraï / Elevator to the Gallows)"),
                ("b", "Bright preschool morning cartoon"),
                ("c", "Noisy Saturday stadium monster-jam"),
                ("d", " Agile scrum backlog grooming tutorial"),
            ],
            "a",
        ),
        (
            "{topics: [Space & Astronomy 40%, Physics 32%, Orchestral Scores 20%], formats: [Video 55%, Article 35%], task_intents: [DeepReading 55%, Research 25%], median_focus_min: 50, checks: 2}",
            "User asks: 'If I could re-experience one movie in IMAX tonight based on my Twin, what vibe wins?'",
            [
                ("a", "Epic relativistic space-exploration drama with towering organ/orchestral score (e.g. Interstellar / 2001: A Space Odyssey)"),
                ("b", "90-minute single-room slapstick farce"),
                ("c", "Reality house-flipping marathon"),
                ("d", " Tax software onboarding video"),
            ],
            "a",
        ),
        (
            "{topics: [Woodworking 36%, Industrial Design 32%, Minimalism 22%], formats: [Video 55%, Article 35%], task_intents: [DeepReading 45%, Shopping 20%], median_focus_min: 42, checks: 3}",
            "User asks: 'What YouTube channel or short film aesthetic fits my Twin best?'",
            [
                ("a", "No-narration precision workshop craftsmanship film showing hand-planed joinery and industrial product design"),
                ("b", "Clickbait reaction-face drama commentary"),
                ("c", "Loud meme soundboard livestream"),
                ("d", "Crypto token shilling panel"),
            ],
            "a",
        ),
    ]
    for ev, crit, opts, target in personal_taste_cases:
        rows.append(make_row(ev, crit, opts, target, rng))

    rng.shuffle(rows)
    return rows


def augment_with_gemini(count: int, rng: random.Random) -> list[dict]:
    api_key = os.environ.get("GEMINI_API_KEY", "").strip()
    if not api_key or count <= 0:
        return []
    prompt = (
        f"Generate {count} diverse hard-negative evaluation examples as a JSON array for Atoshi's SemIf Decision Model. "
        "Each item must be an object with keys: `evidence` (string), `criterion` (string), "
        "`options` (array of 4 objects `{key, text}`), and `target_key` (matching one `key`). "
        "Cover subtle multi-Episode Task Intents (e.g. YouTube lecture during debugging vs leisure) and time-constrained Twin Ask queries."
    )
    body = json.dumps({
        "model": "gemini-4-hydrogen",
        "input": prompt,
        "response_format": {
            "type": "text",
            "mime_type": "application/json",
        },
        "store": False,
    }).encode("utf-8")
    conn = http.client.HTTPSConnection("generativelanguage.googleapis.com", 443, timeout=30)
    try:
        conn.request(
            "POST",
            "/v1/interactions",
            body=body,
            headers={"x-goog-api-key": api_key, "Content-Type": "application/json"},
        )
        resp = conn.getresponse()
        raw_body = resp.read().decode("utf-8")
        if resp.status != 200:
            raise RuntimeError(f"Gemini Interactions API HTTP {resp.status}: {raw_body[:200]}")
        payload = json.loads(raw_body)
    finally:
        conn.close()
    texts = [
        c.get("text", "")
        for s in payload.get("steps", [])
        if s.get("type") == "model_output"
        for c in s.get("content", [])
        if c.get("type") == "text"
    ]
    items = json.loads("".join(texts))
    extra = []
    for item in items:
        pairs = [(o["key"], o["text"]) for o in item["options"]]
        extra.append(make_row(item["evidence"], item["criterion"], pairs, item["target_key"], rng))
    return extra


def write_jsonl(path: Path, rows: list[dict]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out-dir", default=str(Path(__file__).resolve().parents[1] / "dataset"))
    ap.add_argument("--seed", type=int, default=20261128)
    ap.add_argument("--gemini-augment", type=int, default=0, help="append N synthetic test rows via gemini-4-hydrogen")
    args = ap.parse_args()

    rng = random.Random(args.seed)
    out_dir = Path(args.out_dir)
    train_rows = build_seed_rows(rng)
    test_rows = build_test_rows(rng)
    if args.gemini_augment > 0:
        test_rows.extend(augment_with_gemini(args.gemini_augment, rng))

    train_inputs = {r["messages"][0]["content"] for r in train_rows}
    test_inputs = {r["messages"][0]["content"] for r in test_rows}
    if not train_inputs.isdisjoint(test_inputs):
        raise ValueError("train.jsonl and test.jsonl must never overlap!")

    write_jsonl(out_dir / "train.jsonl", train_rows)
    write_jsonl(out_dir / "test.jsonl", test_rows)

    dist: dict[str, int] = {}
    for r in test_rows:
        ans = r["messages"][1]["content"]
        dist[ans] = dist.get(ans, 0) + 1
    print(f"Wrote {len(train_rows)} seed rows -> {out_dir / 'train.jsonl'}")
    print(f"Wrote {len(test_rows)} test rows -> {out_dir / 'test.jsonl'}")
    print("Test answer-letter distribution (verifying option-order shuffle):", dict(sorted(dist.items())))


if __name__ == "__main__":
    main()
