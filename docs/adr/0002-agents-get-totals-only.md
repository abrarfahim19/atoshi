# Agents get totals only

Agents can query the Twin only as totals (shares of Category, Topic, Format, Rhythm), never as lists of sites, authors or posts, even with a Grant. Lists like these identify a person: about half of users are re-identifiable from 50 visited domains and over 80 % from 150 ([Bird 2020](https://www.usenix.org/conference/soups2020/presentation/bird)), and 30 links from a Twitter feed identified over 70 % of real users ([Su 2017](https://www.cs.princeton.edu/~arvindn/publications/browsing-history-deanonymization.pdf)). Sensitive Topics (the GDPR Art. 9 categories, plus adult, dating and gambling) are filed as Private by default and not shared at all.

## Consequences

- Per-site and per-author detail exists only on the user's machine, in the UI and in user-initiated Exports.
- An MCP tool that returns a list of sites or authors is a bug, not a feature.
