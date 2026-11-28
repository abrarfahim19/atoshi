# X Mirror: rebuilding X's profile of you, locally

_Research note, 2026-11-26. Vocabulary from [GLOSSARY.md](../../GLOSSARY.md); builds on [browsing-meaning.md](browsing-meaning.md). Primary sources only; anything not verified at its source is marked **unverified**._

> **Status (decisions since this note, see [plan.md](../../plan.md)):** the X archive is **not** part of v0, and comparing against it is an optional later idea. The demo learns live from an hour on x.com. There are no plain-sentence Findings in v0; the Mirror is a representation drawn as a Tree, with **heat = Confidence** that grows with evidence, instead of a fixed 200-post gate. Topics use the one shared set (Topics taxonomy v2), not X's 84 categories. The capture approach (§4), the facets (§5) and the privacy rules (§6) still stand.

**Mirror** (candidate glossary term): a Lens that rebuilds, from one platform's Episodes, the profile that platform probably holds about the user. Its output is the X part of the Twin's Taste and Habits.

## 1. Summary

X's For You ranker no longer uses hand-made user features. It reads the viewer's last ~1,022 engaged posts (post, author, action, semantic topic code, local hour, dwell time) plus a few profile features, predicts ~25 actions per candidate post and adds them up with published weights ([README](https://github.com/xai-org/x-algorithm/blob/main/README.md), [Phoenix README](https://github.com/xai-org/x-algorithm/blob/main/phoenix/README.md)). Almost every input on the history side can be seen from inside the user's own browser tab: which posts were on screen and for how long, who wrote them, their format, and what the user did. So Atoshi can build a close, transparent copy, its **Mirror**, without copying X's model. Recommended v0: a DOM-only content script (isolated world) in the Brave extension Sensor. It times posts with IntersectionObserver using MRC viewability rules (≥ 50 % visible for ≥ 1 s, or ≥ 2 s for video) and catches actions with one delegated click listener on `data-testid` buttons. Post text is read in memory only to pick a Topic, then dropped. The Mirror keeps five coarse facets (Topic, Author affinity, Format, Engagement mix, Rhythm), weighted with X's own action weights rescaled to observed counts. It keeps two windows: 28 days, which is X's own topic window, and long-term. It shows a facet once it has about 200 viewable posts, which is roughly an hour of scrolling (our estimate). For the demo, put "What X says it thinks of you" (the archive's `personalization.js` interests) next to "What your Mirror sees". Agents get only Topic, Format and Rhythm aggregates. Author lists stay local, because the accounts in a feed identify a person ([Su 2017](https://doi.org/10.1145/3038912.3052714)).

## 2. What X's algorithm uses

**Architecture** ([README](https://github.com/xai-org/x-algorithm/blob/main/README.md)). Home Mixer, written in Rust, runs one pipeline per request:
1. Query hydration: the user action sequence ("the main input to the model"), following list, blocks/mutes, muted keywords, seen posts, followed topics.
2. Candidate sources: **Thunder** (recent posts from accounts you follow), **Phoenix retrieval** (two-tower ANN), **SimClusters**, and a popular-posts list.
3. Pre-filters: posts older than 48 h, seen posts, blocked/muted authors.
4. **Phoenix ranking**, a transformer in which candidates attend only to the user and the history, not to each other.
5. A weighted sum, then author-diversity decay, an out-of-network discount and a new-author boost.
6. DPP rerank ([`vm-ranker/`](https://github.com/xai-org/x-algorithm/tree/main/vm-ranker)), then visibility filtering.

The repo was created 2026-01-19, is Apache-2.0, and production default weights were added on 2026-08-13 ([README §Notable Updates](https://github.com/xai-org/x-algorithm/blob/main/README.md#notable-updates)). Cron jobs keep the in-code defaults in sync with production, so weights drift ([README §Experiments](https://github.com/xai-org/x-algorithm/blob/main/README.md#experiments-and-configuration)).

**How the user is represented** ([Phoenix README](https://github.com/xai-org/x-algorithm/blob/main/phoenix/README.md)):
- **History:** 1,022 positions (1,023 in retrieval). Each holds hashed post ID and author ID, an action embedding, a *semantic ID* (6×256 residual-quantised codes from the post's multimodal embedding; "same-topic posts share SID prefixes"), context (timezone, local hour, surface, post age) and dwell time.
- **User token:** country, language, location, gender, age bracket, installed apps. Retrieval has "no learned per-user ID embedding … the user is represented by what they interacted with", and favourites are its positive label.
- **Hydrators** fetch inferred gender, installed apps and demographics, all on by default ([`query_hydrators/`](https://github.com/xai-org/x-algorithm/tree/main/home-mixer/query_hydrators), [param.rs](https://github.com/xai-org/x-algorithm/blob/main/home-mixer/params/param.rs)).
- **Topics:** engaged history is summarised into topic counts over **28 days** (`HistoryTopicsWindowDays`; [viewer_history.rs](https://github.com/xai-org/x-algorithm/blob/main/home-mixer/util/viewer_history.rs)). The labels are ~84 named categories (science_technology, ai, crypto, soccer, memes, politics, religion…) in [topic_categories.py](https://github.com/xai-org/x-algorithm/blob/main/phoenix/xrex/models/topic_categories.py).
- **2023 concepts:** SimClusters is still a candidate source, and its stores reference TwHIN embeddings ([`simclusters/`](https://github.com/xai-org/x-algorithm/tree/main/simclusters)). I found no RealGraph code in the 2026 repo.

**Weights.** `score = Σ weight × P(action)`. The weights multiply *predicted probabilities*, not counts, and they fold in how rare each action is ("baseline probability of a Report is more than 1000x lower than a Like") ([param.rs comment](https://github.com/xai-org/x-algorithm/blob/main/home-mixer/params/param.rs), [scoring.rs](https://github.com/xai-org/x-algorithm/blob/main/xai-value-model/scoring.rs)). Values below are from the [2026-08-13 commit](https://github.com/xai-org/x-algorithm/blob/47c1bcdadfe4911568fd6db4f8838b194325beab/home-mixer/params/param.rs) and the [2026-11-25 commit](https://github.com/xai-org/x-algorithm/blob/52d45989090e63992ba04e4f6cfccd73bf8cc05c/home-mixer/params/param.rs). Heads come from [phoenix_scores.rs](https://github.com/xai-org/x-algorithm/blob/main/xai-value-model/phoenix_scores.rs).

| Action (X head) | Aug 13 | Nov 25 | Can Atoshi observe it? (DOM, §4) |
|---|---|---|---|
| favorite (like) | 0.5 | 0.708 | Yes: `like` ↔ `unlike` button |
| reply | 5.0 (+15 if mutual follow) | 5.0 (+15) | Yes: `reply` then send in composer |
| repost / quote | 1.0 / 5.0 | 1.0 / 5.0 | Yes: `retweetConfirm`/`repostConfirm`; quote menu item |
| share / via DM / copy link | 2.0 / 5.0 / 20.0 | 2.118 / 5.0 / 20.0 | Partly: share-menu clicks, not whether anything was pasted |
| follow author | 4.0 | 4.0 | Yes: follow button (hover card, profile) |
| click (open post) / quoted click | 0.4 / 0.05 | 0.274 / 0.05 | Yes: SPA navigation to `/status/` |
| open link · photo expand · video open | 0.2 · 0.05 · 0.05 | 0.2 · 0.05 · 0.0 | Yes: `card.wrapper`, `tweetPhoto`, `videoPlayer` clicks |
| profile click | 0.0 | 0.0 | Yes: `User-Name` link |
| video quality view | 0.05 | 0.0 | Yes: `<video>` playing ≥ 2 s while ≥ 50 % visible |
| dwell (P) / dwell time / click dwell time | 0.0 / 0.004 / 0.0 | 0.05 / 0.0075 / 0.385 | Yes: viewable time; time on post page |
| not dwelled | −0.02 | −0.02 | Yes: viewable < 1 s |
| not interested | −43.2 | −53.07 | Yes: caret-menu item (selector **unverified**) |
| mute / block author | −58.8 / −31.2 | −58.8 / −31.2 | Yes: caret-menu items (`block` testid seen in [CPFT](https://github.com/insin/control-panel-for-twitter/blob/v5/script.js)) |
| report | −234 | −234 | Partly: menu click, not whether it was submitted |
| bookmark | not in the score | not in the score | Yes: `bookmark`/`removeBookmark`. Counted as a positive engagement in history ([viewer_history.rs](https://github.com/xai-org/x-algorithm/blob/main/home-mixer/util/viewer_history.rs), [recsys.proto](https://github.com/xai-org/x-algorithm/blob/main/phoenix/crates/serving/xai-recsys-proto/proto/recsys.proto)) |

**What Atoshi cannot see:** the predicted probabilities themselves, posts X filtered out or never served, follow-graph features, inferred gender and age, installed apps, and activity on X's mobile apps.

## 3. What X shows users about themselves

- **Your X data → Interests and ads data:** "interests that X and our partners have inferred about your account", plus the X advertisers who added you to tailored audiences. The Account section also shows inferred gender and age range ([Help: access your X data](https://help.x.com/en/managing-your-account/accessing-your-x-data), read via a [2026-10-13 archive](http://web.archive.org/web/20261013151543/https://help.x.com/en/managing-your-account/accessing-your-x-data) because help.x.com returned 403).
- **Path in the mobile app:** Settings and privacy → Privacy and safety → Ad preferences → See your X data → Interests and ads data → **Interests from X**. There you can deselect interests and stop being "Known For" a Topic. X says it "may also match you with other Topics … based on … the posts you view or like" ([Help: Topics](https://help.x.com/en/using-x/follow-and-unfollow-topics)). The web path "Privacy and safety → Content you see → Interests" is **unverified**.
- **Ads:** Ads preferences → Personalized ads switches off off-X matching, but ads still use "what you post, who you follow … the links you click on" ([Help](https://help.x.com/en/safety-and-security/privacy-controls-for-tailored-ads)). Partner audiences (Datalogix, Acxiom, Epsilon) are described in [Help: Interests from partners](https://help.x.com/en/interests-from-x-partners).
- **Archive:** Settings → Your account → Download an archive. It includes "interest and demographic information that we have inferred about you" and ads you saw ([Help](https://help.x.com/en/managing-your-account/accessing-your-x-data)). X does not document `data/personalization.js`. A third-party parser ([twitter-archive, 2023-08-31 format](https://github.com/rust-utilities/twitter-archive/blob/main/src/structs/personalization.rs)) shows `p13nData` with these fields; whether they are unchanged in 2026 is **unverified**:
  - `demographics.languages`, `genderInfo`
  - `interests.interests[{name,isDisabled}]`, `partnerInterests`, `shows`
  - `audienceAndAdvertisers` (`advertisers`, `lookalikeAdvertisers`, `numAudiences`)
  - `inferredAgeInfo`, `locationHistory`

  The ad-impression files carry `matchedTargetingCriteria` ([ad.rs](https://github.com/rust-utilities/twitter-archive/blob/main/src/structs/ad.rs)).
- **Under the Hood** ([x.com/i/jf/under_the_hood](https://x.com/i/jf/under_the_hood)) shows visibility labels on *your* account and posts, not your interests ([README](https://github.com/xai-org/x-algorithm/blob/main/README.md#under-the-hood-label-transparency-tool)).
- **Demo:** the user drops in the archive zip. Atoshi parses `personalization.js` locally, maps each X interest name to a Mirror Topic with Model2Vec, and shows the two side by side: agreements, things X believes that your usage doesn't show, and things you engage with that X doesn't list.

## 4. Extension capture approach (Sensor)

**Recommendation for v0: DOM only, isolated-world content script on `x.com`, no network hooks.**
- **Visibility:** one `IntersectionObserver` (threshold `[0, 0.5]`) on each `article[data-testid="tweet"]`. Intersection work runs off the main thread, unlike scroll handlers ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/Intersection_Observer_API)). A post counts as **viewable** after ≥ 50 % of it has been on screen for ≥ 1 continuous second in a focused tab; for video it takes 2 continuous seconds of play ([MRC Viewable Impression Guidelines v2.0, pp. 4 and 8](https://mediaratingcouncil.org/sites/default/files/Standards/081815%20Viewable%20Ad%20Impression%20Guideline_v2.0_Final.pdf)). Pause the timer when `document.visibilityState` is hidden or Atoshi reports idle. Find new posts with one `MutationObserver` on the timeline column (`cellInnerDiv` rows).
- **Per post (in memory):**
  - post ID: from the `/status/<id>` permalink (**unverified** convention)
  - author: `User-Name` handle
  - format: `tweetPhoto` / `videoPlayer` (+ `<video>` `timeupdate` for watch seconds) / `card.wrapper` (link) / quoted post / text only
  - text: `tweetText`, read only to pick a Topic
  - surface: For You / Following / search / profile / post page, from the URL and tab
- **Actions:** a single capture-phase `click` listener on `document` that matches `[data-testid]`: `like`/`unlike`, `reply`, `retweet`→`retweetConfirm`|`repostConfirm`, `bookmark`/`removeBookmark`, `caret`→menu items (Not interested, Mute, Block, Report). Profile and link opens are clicks on `User-Name`/`card.wrapper`. Navigation to a post page comes from `webNavigation.onHistoryStateUpdated` ([Chrome](https://developer.chrome.com/docs/extensions/reference/api/webNavigation)).
- **Stability:** [Control Panel for Twitter](https://github.com/insin/control-panel-for-twitter/blob/v5/script.js) (maintained, last push 2026-11-24) relies on ~70 `data-testid`s, including all of the above. It already matches both `retweetConfirm` and `repostConfirm`, which shows that testids do get renamed. So:
  - keep selectors in one versioned table
  - mark the Sensor *degraded* if `/home` shows 0 `tweet` matches for 10 s
  - never guess
- **Alternative: intercept X's GraphQL.** A MAIN-world script that patches `XMLHttpRequest`/`fetch` and parses `…/graphql/<hash>/HomeTimeline` responses, as [twitter-web-exporter](https://github.com/prinsss/twitter-web-exporter/blob/main/src/modules/home-timeline/api.ts) does ("does not send any request"). It gives clean IDs, language and media types, but:
  - it records everything *served*, not what was *seen*, which goes against data minimisation
  - query hashes and schemas change constantly ([a community tracker](https://github.com/fa0311/TwitterInternalAPIDocument) lists 1,136 operations and updates daily)
  - in the MAIN world "the host page can access and interfere with the injected script" ([Chrome](https://developer.chrome.com/docs/extensions/reference/manifest/content-scripts))
  - parsing large JSON costs more than the DOM approach
  - MV3 `webRequest` cannot read response bodies ([Chrome](https://developer.chrome.com/docs/extensions/reference/api/webRequest))

  Keep it out of v0. Later it could add an opt-in "served vs seen" ratio.
- **Transport:** native messaging needs the `nativeMessaging` permission and a host manifest whose `allowed_origins` lists the extension ID (no wildcards). Messages are length-prefixed JSON, ≤ 1 MB from host to browser. Use `connectNative` for one long-lived process ([Chrome](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging)). Brave's macOS host directory is `~/Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts/`, but some versions read Chrome's directory instead ([brave-browser#5074](https://github.com/brave/brave-browser/issues/5074)), so install the manifest in both places and test.
- **Page cost:** no polling, so the cost is two observers plus one listener (MRC also accepts state-change monitoring in place of polling, p. 9). Batch a summary per Episode to the app instead of sending per-post messages.

## 5. Proposed lean Mirror

**Flow:** Sensor Signals (per viewable post, short-lived) → Episode Metrics (counts and attended seconds per Topic, Format, action, author) → **Mirror Lens** → Twin (X Taste and Habits).

**v0 facets (coarse on purpose):**
1. **Topic weights:** use X's own ~84 categories from [topic_categories.py](https://github.com/xai-org/x-algorithm/blob/main/phoenix/xrex/models/topic_categories.py) (Apache-2.0), so the Mirror speaks X's language. Classify with Model2Vec on `tweetText` plus the author's recent Topics. Sensitive ones are off by default: politics, elections, religion and its sub-categories, dating, mental_health, crime, us_iran_war (GDPR Art. 9, as in [browsing-meaning §4](browsing-meaning.md)).
2. **Author affinity:** which accounts take your attention and your engagement. Show top-N with share of viewable time and share of engagement.
3. **Format mix:** text, image, video, link, quote, by share of attended time and of engagements.
4. **Engagement mix:** actions per 100 viewable posts (like, reply, repost, bookmark, follow, negative), plus "not dwelled" share = how much you skim.
5. **Rhythm (Habit):** X attended minutes by hour and weekday; session length; For You vs Following vs search share.

**Weighting.** Each viewable post gets `v = log(1 + attended_s) + Σ ŵ_a`. The log of dwell follows the implicit-confidence form in [Hu 2008](https://doi.org/10.1109/ICDM.2008.22). `ŵ_a` is X's Nov-25 weight divided by the like weight, then capped at ±10. The cap is there because X's weights apply to probabilities and include rarity, and X warns they are not count equivalents ([README](https://github.com/xai-org/x-algorithm/blob/main/README.md#scoring-and-ranking)). That gives like 1, repost 1.4, share 3, reply/quote/DM 7.1, follow 5.6, copy link 28 → 10, open post 0.4; bookmark 2 (our choice, since X doesn't score it); not interested/mute/block/report −10. A Topic or author's weight is the sum of `v` over its posts. Negatives also flag the author or Topic as "pushed away".

**Recency.** Use exponential half-life decay ([Ding & Li 2005](https://doi.org/10.1145/1099554.1099689)) and keep two views:
- **Now:** 28-day window, matching X's `HistoryTopicsWindowDays` ([param.rs](https://github.com/xai-org/x-algorithm/blob/main/home-mixer/params/param.rs)), with a 7-day half-life
- **Long-term:** 90-day half-life, because decay alone "lose[s] too much signal" ([Koren 2009](https://doi.org/10.1145/1557019.1557072))

Show *drift* as Now minus Long-term (e.g. "+12 % crypto this week").

**When it is meaningful.** Shrink Topic and Format shares toward uniform with a Dirichlet pseudo-count (X uses a Beta prior, α₀ = 0.75, for cold-start authors: `ColdStartBetaAlpha0` in [param.rs](https://github.com/xai-org/x-algorithm/blob/main/home-mixer/params/param.rs)). Show a facet when it has ≥ 200 viewable posts **and** its top-5 is the same in both halves of the data. Engagement mix waits for ≥ 20 engagements, the per-user minimum of MovieLens ([Harper & Konstan 2015](https://doi.org/10.1145/2827872)). X's ranker looks at ~1,022 history positions; ~200–500 viewable posts per hour of feed scrolling is our **unverified** estimate, which gives "useful after ~1 h".

**Later:**
- served-vs-seen (GraphQL, opt-in)
- archive diff on each new export
- In-network vs Out-of-network share, using the "Follow"/social-context cues
- the same Mirror for YouTube and Reddit (§7)

## 6. Privacy & ToS

**Storage and Agent access:**
- **Never stored:** post text, media, replies by others, post IDs (kept in memory for de-duplication within a session only).
- **Stored per Episode:** Topic, Format and action counts, attended seconds.
- **Author handles:** in a local-only table (handle, viewable count, attended s, actions), kept 90 days, with an option to keep salted hashes only.
- **Agents:** get Topic shares (non-sensitive), Format mix, Engagement mix and Rhythm, through scoped grants. They never get author lists or per-post data. The accounts in a feed act as a fingerprint: with 30 links that came from Twitter, the matching profile was found > 50 % of the time in simulation, and > 70 % of ~400 real users were identified ([Su et al. 2017](https://www.cs.princeton.edu/~arvindn/publications/browsing-history-deanonymization.pdf)). Likes alone predict sensitive traits ([Kosinski 2013](https://doi.org/10.1073/pnas.1218772110)).

**What X's Terms say** ([X ToS, effective 2026-10-09](https://x.com/en/tos), read via a [2026-11-14 archive](http://web.archive.org/web/20261114174213/https://x.com/en/tos)):
- "You may not access the Services in any way other than through the currently available, published interfaces … you cannot scrape the Services without X's express written permission, try to work around any technical limitations…"
- Misuse (iii) bars access "by any means (automated or otherwise) other than through our currently available, published interfaces … (NOTE: crawling or scraping the Services in any form, for any purpose without our prior written consent is expressly prohibited)".
- Liquidated damages of $15,000 per 1 M posts apply above 1 M posts viewed in 24 h.

**Reading:** the Terms do not define scraping, and this is not legal advice. Atoshi's Sensor uses the published web interface as the user browses, sends no requests, automates nothing and exports no content. That is far from crawling, but not explicitly exempted. Patching the page's network calls (GraphQL) is closer to "work around technical limitations", which is one more reason it is not in v0. For data about other people (authors), GDPR does not apply to "a natural person in the course of a purely personal or household activity" ([GDPR Art. 2(2)(c)](https://eur-lex.europa.eu/eli/reg/2016/679/oj)). That holds only while it stays local.

## 7. Other platforms a Mirror could compare against

- **Google / YouTube:** My Ad Center shows "topics and brands" Google thinks you like ([Help](https://support.google.com/My-Ad-Center-Help/answer/12155451?hl=en)). YouTube explains its signals and offers Not interested / Don't recommend channel ([how recs work](https://support.google.com/youtube/answer/16089387?hl=en), [manage](https://support.google.com/youtube/answer/6342839?hl=en)). Watch history is in Takeout.
- **Meta:** Ad preferences → Ad topics, "categories advertisers can use to reach you … based on your activity" ([Facebook](https://www.facebook.com/help/247395082112892), [Instagram](https://help.instagram.com/245100253430454)). There are 22 ranking "system cards" listing the predictions Meta makes ([Transparency Center](https://transparency.meta.com/features/explaining-ranking/)).
- **TikTok:** Manage Topics sliders for "over 10 popular topics" ([Newsroom, 2025-06-03](https://newsroom.tiktok.com/en-us/more-ways-to-discover-new-content-and-creators-you-love)). The data download includes watch history ([Support](https://support.tiktok.com/en/account-and-privacy/personalized-ads-and-data/requesting-your-data); the page renders client-side, so its contents are **unverified**).
- **Reddit:** the data copy has votes, comments, subscribed subreddits and ad-category preferences ([Help](https://support.reddithelp.com/hc/en-us/articles/360043048352-How-do-I-request-a-copy-of-my-Reddit-data-and-information)). Ads use "inferences about your interests" ([Help](https://support.reddithelp.com/hc/en-us/articles/12731820767764-Control-the-ads-you-see-on-Reddit)).
- **LinkedIn:** "Inferences we make about you" (interests, age, gender, job-seeking) ([Help](https://www.linkedin.com/help/linkedin/answer/a1337820/)), downloadable via Get a copy of your data ([Help](https://www.linkedin.com/help/linkedin/answer/a1339364/)).
- **EU DSA:** platforms must state the main recommender parameters (Art. 27), and very large platforms must offer ≥ 1 option not based on profiling (Art. 38) ([Regulation 2022/2065](https://eur-lex.europa.eu/eli/reg/2022/2065/oj)).

## 8. Sources

- **X algorithm:** [xai-org/x-algorithm](https://github.com/xai-org/x-algorithm) (README, `phoenix/README.md`, `home-mixer/params/param.rs` at [47c1bcd](https://github.com/xai-org/x-algorithm/blob/47c1bcdadfe4911568fd6db4f8838b194325beab/home-mixer/params/param.rs) and [52d4598](https://github.com/xai-org/x-algorithm/blob/52d45989090e63992ba04e4f6cfccd73bf8cc05c/home-mixer/params/param.rs), `xai-value-model/`, `home-mixer/util/viewer_history.rs`, `phoenix/xrex/models/topic_categories.py`, `recsys.proto`), read 2026-11-26.
- **X Help Center and Terms:** linked in §3 and §6. help.x.com blocks scripted fetches, so pages were read from Wayback snapshots dated 2025-09 to 2026-11.
- **Browser:** Chrome docs (native messaging, content scripts, webRequest, webNavigation), MDN IntersectionObserver, MRC Viewable Ad Impression Guidelines v2.0 (2015).
- **Extensions:** insin/control-panel-for-twitter, prinsss/twitter-web-exporter (MIT), fa0311/TwitterInternalAPIDocument, rust-utilities/twitter-archive.
- **Papers:** Su, Shukla, Goel, Narayanan 2017 (WWW); Kosinski et al. 2013 (PNAS); Hu, Koren, Volinsky 2008 (ICDM); Ding & Li 2005 (CIKM); Koren 2009 (KDD); Harper & Konstan 2015 (TiiS).
- **Law:** GDPR (EU 2016/679); DSA (EU 2022/2065).
