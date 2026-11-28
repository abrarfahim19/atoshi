# Browsing meaning: what Atoshi can derive

_Research note, 2026-11-25. Vocabulary from [GLOSSARY.md](../../GLOSSARY.md). Primary sources only; anything I could not verify at its source is marked._

## 1. Summary

Atoshi's metadata-only Episodes are enough for most of what commercial trackers compute, and the research supports a small, cheap core. For v0: label each Episode with a site **Category** (from a domain list we ship) and a **Content Type** (from a few URL rules), measure **attended dwell** (dwell minus idle), and derive **focus runs, breaks and checks** from switch timing. That answers "where does my time go / how much is social media" and "when do I break, how long do I focus" with lookups and arithmetic, no model. **Topic** and **Taste** come next: match page titles to IAB or Topics labels with Model2Vec, weight each match by log-scaled attended dwell, and keep a recent Taste and a long-term Taste side by side. The research warns against reading too much into these numbers. Dwell time is a weak interest signal unless normalised per Content Type, the passive-vs-active social-media effect does not hold up across studies, screen time barely predicts well-being, and input-based focus misses reading. Sensitive Topics (health, sexuality, politics, religion, ethnicity…) must be off by default. Agents should never receive domain lists, because a list of visited domains re-identifies people.

## 2. Ranked ideas

Ranked by value ÷ cost. ★ = v0 candidate. "Attended dwell" (#2) is the time unit everywhere else.

| # | Idea | What it is | Inputs | Evidence | Cost |
|---|---|---|---|---|---|
| 1 ★ | Category share | Lens: attended time per site Category per day, including social-media share; each Category's value is user-set | domain, attended dwell | Same activity → category → user-adjustable value chain as [RescueTime](https://help.rescuetime.com/article/461-understanding-your-data), [Timing](https://timingapp.com/help/projects), [ActivityWatch](https://github.com/ActivityWatch/aw-webui/blob/master/src/util/classes.ts) (category `score`). Logs beat memory: self-reports "rarely an accurate reflection of logged media use" ([Parry 2021](https://doi.org/10.1038/s41562-021-01117-5)) | Lean |
| 2 ★ | Attended dwell | Metric: Episode time with input in the last N s, or with a video/call keeping the display awake; the rest is "unattended" | input timing, idle, display-awake flag | ActivityWatch marks AFK after 180 s without input ([config](https://github.com/ActivityWatch/aw-watcher-afk/blob/master/aw_watcher_afk/config.py)). Time on page and scrolling correlate with explicit interest; clicks do not ([Claypool 2001](https://doi.org/10.1145/359784.359836)) | Lean |
| 3 ★ | Content Type | Metric label from URL rules (§3): Feed, Post/Thread, Article, Video, Short, Search, Product, Q&A/Docs, Code | URL path + query | URL-only classification "approach[es] the performance" of full-text methods in some settings ([Kan & Thi 2005](https://doi.org/10.1145/1099554.1099649)); URL words like buy/shop mark shopping pages that people revisit quickly from a list page ([Adar 2008](https://doi.org/10.1145/1357054.1357241)); label names from IAB "Content Form Factor / Environment" (§3) | Lean |
| 4 ★ | Focus runs & breaks | Lens: runs of linked Episodes in one Activity, broken by a Category switch; idle ≥ X min = break. Report median run, longest run, breaks/day | switches, idle, input counts | Median online screen focus was 40 s, and shorter focus went with lower self-rated productivity ([Mark 2016a](https://doi.org/10.1145/2858036.2858202)). Smooth like Rize (a 15-min window counts as focus if ≥ 75 % is focus apps, [FAQ](https://docs.rize.io/getting-started/faq)) and FlowLight (per-user percentile thresholds + 3-min smoothing on key/click counts, [Züger 2017](https://doi.org/10.1145/3025453.3025662)) | Lean |
| 5 ★ | Checks | Habit: short (< ~30 s, our threshold) repeat visits to the same site; checks/hour, most-checked sites, first site after idle | domain, dwell, timestamps, idle | "Checking habit": brief, repetitive inspection, set off by a small set of contexts ([Oulasvirta 2012](https://doi.org/10.1007/s00779-011-0412-2)). Screen Time "Pickups" counts wakes and the first app used ([Apple](https://support.apple.com/guide/mac-help/view-pickups-settings-in-screen-time-on-mac-mchl9724f790/mac)); Android counts "Times opened" ([Google](https://support.google.com/android/answer/9346420)) | Lean |
| 6 | Feed vs chosen | Metric: share of social/video time spent in Feed/Short vs reached by Search or a direct link | Content Type, previous Episode | Passive Facebook use lowered mood, via envy ([Verduyn 2015](https://doi.org/10.1037/xge0000057)), but a review of 40 studies found most active/passive associations unsupported ([Valkenburg 2022](https://doi.org/10.1177/14614448211065425)) → describe, don't judge | Lean |
| 7 | Rhythm & late night | Habit: Category share by hour; browsing past the user's usual last-active hour | timestamps, Category | Focus peaks mid-afternoon; Mondays most bored and most focused ([Mark 2014](https://doi.org/10.1145/2556288.2557204)). More sleep debt → more Facebook and shorter computer focus ([Mark 2016b](https://doi.org/10.1145/2858036.2858437)) | Lean |
| 8 | Topic & Taste | Taste: Topic = Model2Vec match of the page title to label descriptions; weight = Σ log(1 + attended dwell) × decay; keep a 30-day Taste and a long-term Taste | title, attended dwell, Content Type | Implicit data → confidence 1 + α·log(1 + r/ε) ([Hu 2008](https://doi.org/10.1109/ICDM.2008.22)); half-life decay ([Ding & Li 2005](https://doi.org/10.1145/1099554.1099689)); Firefox frecency uses a 30-day half-life ([Mozilla](https://firefox-source-docs.mozilla.org/browser/urlbar/ranking.html)); decay alone "lose[s] too much signal" ([Koren 2009](https://doi.org/10.1145/1557019.1557072)) | Medium |
| 9 | Depth | Metric: skimmed / read / deep per Episode from dwell + scroll, as a z-score in log space within its Content Type | dwell, scroll counts/velocity | Log dwell is roughly bell-shaped per content type; normalise per type and device ([Yi 2014](https://doi.org/10.1145/2645710.2645724)); there is no general link between display time and usefulness across tasks ([Kelly & Belkin 2004](https://doi.org/10.1145/1008992.1009057)) | Medium |
| 10 | Drift & return | Lens: after leaving a work Episode, minutes and Episodes until the user returns ("chain of diversion") | Episode sequence, Activity | After an email alert, people took 9.5 min on average to return to the suspended app, and 27 % of suspensions lasted > 2 h ([Iqbal & Horvitz 2007](https://doi.org/10.1145/1240624.1240730)) | Medium |
| 11 | Triggers | Lens: what comes just before a switch into a distraction Category (Terminal idle during a build, right after messaging, end of a long run, hour of day) | Episode sequence | Self-interruption rises after external interruptions ([Dabbish 2011](https://doi.org/10.1145/1978942.1979405)); rote work is followed by more Facebook ([Mark 2015](https://doi.org/10.1145/2675133.2675221)). "Wait" as a self-interruption type in [Jin & Dabbish 2009](https://doi.org/10.1145/1518701.1518979): paywalled, **not verified** | Medium |
| 12 | Return cadence | Habit: per site, revisit interval class (fast < 1 h, hourly/daily, slow, mixed) → monitoring, portal, reference | history timestamps | Four revisitation groups, each with its own kind of content ([Adar 2008](https://doi.org/10.1145/1357054.1357241)); the recurrence rate depends on how a revisit is defined ([Obendorf 2007](https://doi.org/10.1145/1240624.1240719)) | Medium |
| 13 | Personal correlations | Lens: same-day and next-day links between rollups (late night → next-day focus) | daily rollups, weeks of data | Exist checks the same day, then consecutive days, and shows confidence as stars ([KB 55](https://kb.exist.io/article/55-will-exist-find-correlations-across-multiple-days), [KB 37](https://kb.exist.io/article/37-what-are-correlations)) | Medium |
| 14 | One-tap check-in | Occasionally ask "worth it?" after a run, to tune Category values and calibrate the Decision Model | UI | Experience sampling is a top design recommendation for self-monitoring tools ([Meyer 2017](https://doi.org/10.1145/3134714)) | Medium |
| 15 | Copies as "used" | Small Taste boost when the user copies from a page (kind + topic): a sign the page was used, not that it was liked | clipboard meaning | Copy-paste is a "Reference" behaviour in the implicit-feedback taxonomy, yet Morita & Shinoda found copying *unrelated* to interest (both via [Kelly & Teevan 2003](https://doi.org/10.1145/959258.959260)) | Lean, low value |
| 16 | Foraging patch time | Lens: time and pages per site before leaving it | Episodes per domain | Theory only: information patches and scent ([Pirolli & Card 1999](https://doi.org/10.1037/0033-295X.106.4.643)); no validated personal metric found | Heavy |

**What existing tools compute (worth borrowing).**

| Tool | What it computes (own docs/source) | Borrow |
|---|---|---|
| ActivityWatch (MPL-2.0) | Regex rules on app + title, hierarchical; the deeper rule wins ([source](https://github.com/ActivityWatch/aw-webui/blob/master/src/util/classes.ts)); AFK after 180 s | Rule format; seed app Categories |
| RescueTime | Activity → category → 5 levels → "Pulse" 0–100 (Focus Work 100 … Distracting 0); uncategorised time counts as neutral ([docs](https://help.rescuetime.com/article/461-understanding-your-data)) | User-set values; *not* the single score |
| Rize | Focus time = 15-min windows ≥ 75 % in focus apps; "Focus Quality Score" from 20+ undisclosed attributes ([FAQ](https://docs.rize.io/getting-started/faq)) | Window smoothing |
| Timing (macOS) | Rules on domain, full URL, title, path, start time, weekday; a productivity rating per project ([rules](https://timingapp.com/help/rules)) | Time-aware rules (YouTube at 23:00 ≠ at 10:00) |
| Screenpipe (source-available) | Full accessibility tree, OCR fallback, audio transcripts, keyboard input, app switches ([README](https://github.com/screenpipe/screenpipe)) | Contrast: keeps raw data, the opposite of Atoshi |
| Dayflow (MIT) | Screen chunks → local or cloud AI → timeline cards with distraction tracking ([README](https://github.com/JerryZLiu/Dayflow)) | Card-style day timeline; we get there without screenshots |
| Exist.io | Correlations between attributes, same day and next day ([KB](https://kb.exist.io/article/55-will-exist-find-correlations-across-multiple-days)) | Idea #13 |
| Screen Time / Digital Wellbeing | Pickups and first app after waking; times opened; notifications ([Apple](https://support.apple.com/guide/mac-help/view-pickups-settings-in-screen-time-on-mac-mchl9724f790/mac), [Google](https://support.google.com/android/answer/9346420)) | "First site after idle" in #5 |

## 3. Classification sources

**Category (domain → Category)**

| Source | Content | License | Fit |
|---|---|---|---|
| [UT1 blacklists](https://github.com/olbat/ut1-blacklists) (daily mirror of Univ. Toulouse Capitole) | ~80 categories: social_networks (716 domains), press, shopping, games, audio-video, webmail, forums, blog, jobsearch, adult, dating, gambling… | CC BY-SA 4.0 (per mirror README; the [official site](https://dsi.ut-capitole.fr/blacklists/index_en.php) returned 503 when checked) | **v0 base.** Ship a trimmed copy as a separate data file; share-alike then applies to that list only |
| [StevenBlack hosts](https://github.com/StevenBlack/hosts) extensions | social, gambling, porn, fakenews host lists | MIT | Cross-check for social; built for blocking, so it includes CDN and tracker hosts |
| ActivityWatch defaults | ~15 app/title regexes (Work>Programming, Media>Social Media, Comms>IM…) | MPL-2.0 | Seed for native-app Categories |
| [Curlie](https://curlie.org/download) (ex-DMOZ) | 2.9 M human-edited sites, ~200 MB TSV | [CC BY 3.0](https://curlie.org/docs/en/license.html), attribution text required | Later: distil the top domains offline |
| [Wikidata](https://www.wikidata.org/wiki/Wikidata:Licensing) | [P856 official website](https://www.wikidata.org/wiki/Property:P856) + "instance of" (e.g. social networking service) | CC0 | Later: build step via SPARQL; no attribution burden |
| [Cloudflare](https://developers.cloudflare.com/cloudflare-one/traffic-controls/domain-categories/) | Public list of category names; per-domain lookup only through Radar/API | No downloadable mapping | Don't ship |

**Topic labels (Model2Vec label descriptions)**
- [IAB Content Taxonomy 3.1](https://github.com/InteractiveAdvertisingBureau/Taxonomies): ~700 tiered rows, 38 tier-1 groups including a "Sensitive Topics" group (exclude it). The repo README states CC BY 3.0. Its "3.0 Descriptive Vectors" file is a ready vocabulary for Category and Content Type: *Content Environment* (Social, Search Engine/Listings, Forum/Community, Marketplace/eCommerce, Email), *Purpose* (News, Review, Instructional, Opinion), *Source* (Professional vs User Generated), *Form Factor* (Video, Podcast, Textual, Images).
- [Topics API taxonomy v2](https://github.com/patcg-individual-drafts/topics/blob/main/taxonomy_v2.md): 469 topics, human-curated to avoid sensitive topics; [W3C Software and Document License](https://github.com/patcg-individual-drafts/topics/blob/main/LICENSE.md). Google [retired the API on 2025-10-17](https://privacysandbox.google.com/blog/update-on-plans-for-privacy-sandbox-technologies), so treat this list as frozen. It is smaller and safer than IAB: a good first Topic set.

**Content Type: URL rules.** This is our own starter set; I found no published standard list. Each rule applies only within its Category.

| Content Type | Example rules |
|---|---|
| Search | `google.*/search?q=`, `duckduckgo.com/?q=`, `bing.com/search`, `youtube.com/results` |
| Video / Short | `youtube.com/watch` · `youtube.com/shorts/`, `instagram.com/reel/`, `tiktok.com/@*/video/` |
| Feed | root path, `/home`, `/feed`, `/explore` on a social or video domain |
| Post/Thread | `/r/*/comments/`, `news.ycombinator.com/item`, `x.com/*/status/` |
| Article | a date in the path (`/2026/11/`) or a long hyphenated slug on a press domain |
| Q&A/Docs · Code · Product | `stackoverflow.com/questions/`, `docs.*`, `/docs/` · `github.com/*/*/pull/`, `/issues/` · `/dp/`, `/product/` on a shopping domain |

Fallback: Model2Vec on the title against the IAB Form Factor descriptions. Later, once the page head is read: [`og:type`](https://ogp.me/) (website, article, video.*, music.*, profile, book).

## 4. Pitfalls and off-by-default

1. **Sensitive Topics off by default.** Use the GDPR special categories ([Art. 9(1)](https://eur-lex.europa.eu/eli/reg/2016/679/oj)): ethnic origin, political opinions, religious or philosophical beliefs, trade-union membership, genetic or biometric data, health, sex life or sexual orientation. Also drop IAB "Sensitive Topics" and UT1 adult/dating/gambling/drugs. For these, store the time under a single "Private" Category with no Topic.
2. **Harmless Topics still add up.** Facebook Likes alone predicted sexual orientation (88 % for men), political party (85 %) and religion (82 %) ([Kosinski 2013](https://doi.org/10.1073/pnas.1218772110)). Even the Topics authors say combinations may correlate with sensitive traits ([README](https://github.com/patcg-individual-drafts/topics/blob/main/README.md)). Agents get Taste only through scoped grants.
3. **Domain lists re-identify people.** About 50 % of users who visited ≥ 50 domains could be re-identified, and > 80 % at ≥ 150 ([Bird 2020](https://www.usenix.org/conference/soups2020/presentation/bird)). Agents get Category/Topic aggregates, never per-domain lists. Exports should be able to drop domains.
4. **Dwell ≠ interest.** Display time varies by task and user ([Kelly & Belkin 2004](https://doi.org/10.1145/1008992.1009057)). A 20 s threshold found only 30 % of interesting articles, at 70 % precision (Morita & Shinoda, via [Kelly & Teevan 2003](https://doi.org/10.1145/959258.959260)). Normalise per Content Type (#9).
5. **Low input ≠ unfocused.** FlowLight's authors note their algorithm may be inaccurate "for all activities requiring focus, such as reading or thinking" ([Züger 2017](https://doi.org/10.1145/3025453.3025662)).
6. **Don't moralise.** Active/passive effects don't replicate cleanly ([Valkenburg 2022](https://doi.org/10.1177/14614448211065425)), and technology use explains ≤ 0.4 % of adolescent well-being ([Orben 2019](https://doi.org/10.1038/s41562-018-0506-1)). Show time; the user assigns value.
7. **One score hides the unknown.** RescueTime counts uncategorised time as neutral, which pulls its score toward the middle ([docs](https://help.rescuetime.com/article/461-understanding-your-data)). Always show an "Unclassified" share, and don't ship a composite score in v0.
8. **History backfill inflates revisits.** Auto-refreshing pages (one news homepage refreshes every 5 min) look like fast revisits ([Adar 2008](https://doi.org/10.1145/1357054.1357241)). Collapse reloads and redirects.
9. **Population numbers are not personal baselines.** Mark's time-of-day peaks come from 32 workers. Compare the user with their own history, as FlowLight does with per-user percentiles.
10. **Decay alone forgets.** Keep a long-term Taste next to the recent one ([Koren 2009](https://doi.org/10.1145/1557019.1557072)). Pin label-set versions in each Lens (IAB 3.x cannot be mixed with 2.x, per its README).

## 5. Sources

- Adar, Teevan, Dumais 2008. Large scale analysis of web revisitation patterns. CHI. https://doi.org/10.1145/1357054.1357241
- Bird, Segall, Lopatka 2020. Replication: Why we still can't browse in peace. SOUPS. https://www.usenix.org/conference/soups2020/presentation/bird
- Claypool, Le, Waseda, Brown 2001. Implicit interest indicators. IUI. https://doi.org/10.1145/359784.359836
- Dabbish, Mark, González 2011. Why do I keep interrupting myself? CHI. https://doi.org/10.1145/1978942.1979405
- Ding, Li 2005. Time weight collaborative filtering. CIKM. https://doi.org/10.1145/1099554.1099689
- Hu, Koren, Volinsky 2008. Collaborative filtering for implicit feedback datasets. ICDM. https://doi.org/10.1109/ICDM.2008.22
- Iqbal, Horvitz 2007. Disruption and recovery of computing tasks. CHI. https://doi.org/10.1145/1240624.1240730
- Jin, Dabbish 2009. Self-interruption on the computer. CHI (not read; paywalled). https://doi.org/10.1145/1518701.1518979
- Kan, Nguyen Thi 2005. Fast webpage classification using URL features. CIKM. https://doi.org/10.1145/1099554.1099649
- Kelly, Belkin 2004. Display time as implicit feedback. SIGIR. https://doi.org/10.1145/1008992.1009057
- Kelly, Teevan 2003. Implicit feedback for inferring user preference: a bibliography. SIGIR Forum. https://doi.org/10.1145/959258.959260
- Koren 2009. Collaborative filtering with temporal dynamics. KDD. https://doi.org/10.1145/1557019.1557072
- Kosinski, Stillwell, Graepel 2013. Private traits and attributes are predictable from digital records. PNAS. https://doi.org/10.1073/pnas.1218772110
- Mark, Iqbal, Czerwinski, Johns 2014. Bored Mondays and focused afternoons. CHI. https://doi.org/10.1145/2556288.2557204
- Mark, Iqbal, Czerwinski, Johns 2015. Focused, aroused, but so distractible. CSCW. https://doi.org/10.1145/2675133.2675221
- Mark, Iqbal, Czerwinski, Johns, Sano 2016a. Neurotics can't focus. CHI. https://doi.org/10.1145/2858036.2858202
- Mark, Wang, Niiya, Reich 2016b. Sleep debt in student life. CHI. https://doi.org/10.1145/2858036.2858437
- Meyer, Murphy, Zimmermann, Fritz 2017. Design recommendations for self-monitoring in the workplace. PACM HCI (CSCW). https://doi.org/10.1145/3134714
- Obendorf, Weinreich, Herder, Mayer 2007. Web page revisitation revisited. CHI. https://doi.org/10.1145/1240624.1240719
- Orben, Przybylski 2019. Adolescent well-being and digital technology use. Nat Hum Behav. https://doi.org/10.1038/s41562-018-0506-1
- Oulasvirta, Rattenbury, Ma, Raita 2012. Habits make smartphone use more pervasive. Pers Ubiquit Comput. https://doi.org/10.1007/s00779-011-0412-2
- Parry et al. 2021. Discrepancies between logged and self-reported digital media use. Nat Hum Behav. https://doi.org/10.1038/s41562-021-01117-5
- Pirolli, Card 1999. Information foraging. Psychological Review. https://doi.org/10.1037/0033-295X.106.4.643
- Valkenburg, van Driel, Beyens 2022. Active and passive social media use and well-being: a critical scoping review. New Media & Society. https://doi.org/10.1177/14614448211065425
- Verduyn et al. 2015. Passive Facebook usage undermines affective well-being. J Exp Psychol Gen. https://doi.org/10.1037/xge0000057
- Yi, Hong, Zhong, Liu, Rajan 2014. Beyond clicks: dwell time for personalization. RecSys. https://doi.org/10.1145/2645710.2645724
- Züger et al. 2017. Reducing interruptions at work: FlowLight. CHI. https://doi.org/10.1145/3025453.3025662
- Tool docs, taxonomies and licenses: linked inline in §2–§4.
