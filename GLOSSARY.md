# Atoshi

Atoshi turns how a person uses their Mac into private, on-device meaning, so they can understand their own behaviour and let AI Agents know them only on their terms.

## Language

### Actors

**Atoshi**:
The open-source macOS app itself.
_Avoid_: Desktop agent, Twin (as the app's name)

**Agent**:
An external AI tool (Claude, Gemini, Grok, Dot, …) that asks Atoshi for context about the user. Atoshi itself is never called an agent.
_Avoid_: Bot, client, consumer

**External Analyst**:
An optional, opt-in third-party cloud LLM provider (Gemini, Claude, ChatGPT, or an OpenAI-compatible API) configured with the user's own API key (`chat_provider.json`) to analyse their aggregated Twin summary in Ask Twin at the user's own privacy risk.
_Avoid_: Default backend, mandatory cloud

### Capture

**Sensor**:
A source of Signals: either an OS-specific one (focus, input, idle, clipboard, process) or the browser extension.
_Avoid_: Collector, probe, watcher, tracker

**Signal**:
One raw observation of user behaviour: a key event, pointer move, scroll, focus change, or app switch. Short-lived and never stored.
_Avoid_: Movement, event, telemetry, raw data

**Pause**:
The user-controlled state in which every Sensor is switched off and nothing is recorded.
_Avoid_: Private mode, incognito, off

**Class Filter**:
The user-controlled Settings toggle table (`tracking.json`) choosing which Categories, Intents, and Activities Atoshi records and includes in the Twin.
_Avoid_: Blacklist, blocklist, mute rules

**Clip**:
A copy the user made, kept only as its meaning (kind, length, Topic, and where it came from), never the text itself.
_Avoid_: Clipboard item, snippet

**Backfill**:
Building the Twin's starting point from the user's existing browser history.
_Avoid_: Import, seed

### Observation

**Activity**:
What the user is observably doing during a span of time: Coding, Writing, Reading, Watching, Scrolling, Messaging, Searching, or Break.
_Avoid_: Task, action, Idle (use Break)

**Intent**:
The concrete task behind a run of Episodes, inferred from recent places and Metrics: Debugging, CodeReview, DocsLookup, DeepReading, Writing, Research, Shopping, or FeedSkimming.
_Avoid_: Purpose, objective

**Category**:
What a site is for: Social, News, Entertainment, Learning, Reference, Work, Communication, Shopping, Search, or AI. Each Category's value is set by the user; anything unmatched is Unclassified, and time on sensitive Topics is Private.
_Avoid_: Site type, genre, classification

**Content Type**:
The form of a page: Feed, Article, Video, Short, Thread, Search, Product, Q&A/Docs, Code, or Chat.
_Avoid_: Format, page type, media type

**Topic**:
What a page or post is about (e.g. Rust, Football, Interior design), chosen from one fixed label set used everywhere, Mirrors included.
_Avoid_: Tag, subject, interest

### Record

**Episode**:
A continuous stretch of time in one place (the same app and window or page). It ends when focus moves or the user goes idle; long stretches are split into linked Episodes. The unit Atoshi stores.
_Avoid_: Session, window, span, visit

**Metric**:
A number measured over an Episode from its Signals (e.g. dwell time, scroll depth, typing rate). Stored with the Episode.
_Avoid_: Stat, feature, measurement

**Attended Time**:
The part of an Episode when the user is actually present: recent input, or something playing. The unit of time everywhere in Atoshi.
_Avoid_: Dwell, screen time, active time

**Lens**:
A named, versioned analysis that reads Episodes and adds its own findings without changing them.
_Avoid_: Plugin, pass, insight

### Interpretation

**Decision Model**:
The local model that answers a question about the user's state by picking among fixed options, with a calibrated probability for each, in the style of Jev.
_Avoid_: RLCD model, classifier, LLM

**Learned Label**:
A Category and Topic chosen once by the local Decision Model for an unmatched app or site and cached in `learned-labels.tsv`, so future Episodes there are labeled automatically without manual setup.
_Avoid_: Custom rule, manual tag

### The Twin

**Twin**:
The user's own model of themselves, built up over time from what Atoshi stores. It is the only thing Agents can query.
_Avoid_: Profile, persona, user model

**Taste**:
The topics, sources, and formats the user is drawn to, each with a weight.
_Avoid_: Interests

**Habit**:
A recurring pattern in when and how the user does things (e.g. "skims AI answers after 11pm").
_Avoid_: Routine, pattern

**Check**:
A short repeat visit to a site the user was recently on.
_Avoid_: Pickup, revisit

**Confidence**:
How sure the Twin is about one of its parts, grown from the amount of evidence behind it; shown as heat on the Tree.
_Avoid_: Certainty, accuracy, score

**Mirror**:
Atoshi's own rebuild of the profile one platform (e.g. X) keeps about the user, built from the user's use of that platform. Part of the Twin.
_Avoid_: Shadow profile, platform profile

### Access

**Grant**:
The user's permission for one Agent to use one part of the Twin, at one disclosure level (answers, coarse summary, detailed summary), for a limited time.
_Avoid_: Permission, token, scope

**Ask**:
A question to the Twin—from an Agent or from the user directly ("Ask Your Twin")—with options or items to rank; Atoshi answers locally and returns only the calibrated choice.
_Avoid_: Query, request

**Read**:
An Agent receiving a summary of the Twin itself; needs a stronger Grant than Ask.
_Avoid_: Fetch, dump

**Ledger**:
The tamper-evident record of every answer each Agent has received, and a plain summary of what each Agent now knows about the user.
_Avoid_: Access log, audit log, history

**Privacy Lock**:
SMS two-factor authentication (via Vonage Messages / SMS API) that verifies the user's phone number in Settings (displayed masked with only the last three digits visible) and confirms switching Ask Twin from the local Decision Model to an External Analyst.
_Avoid_: Password wall, cloud login

**Mask** (later):
A saved view of the Twin (e.g. Work, Public) that a Grant is limited to.
_Avoid_: Persona, profile, filter

**Card** (later):
A small summary of the Twin at a chosen level that the user pastes into an Agent by hand.
_Avoid_: Export, snapshot

### Views

**Tree**:
The picture of the Twin the user explores: You → Categories → Topics → sites, each branch sized by Attended Time and heated by Confidence.
_Avoid_: Behaviour tree (a different thing in game AI), graph, map
