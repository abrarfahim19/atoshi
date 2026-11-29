# Dashboard

Plain HTML/CSS/SVG shown in the system web view. No framework, no build step.

- **Overview**: KPIs from the Twin digest, the Attention Tree (line weight = Attended Time, heat = Confidence; hover traces a branch, click folds it, `+N more` expands), category and intent shares, and focus rhythm.
- **Ask Twin**: chat with the local model (or a BYOK cloud model) with inline charts.
- **X Mirror**: the Mirror's Tree. **Settings**: AI engine and class filter.

A theme is one CSS file of variables in `themes/` (`--font --mono --bg --panel --fg --muted --line --cool --warm --accent`, optional `--ok --danger`); everything else in the page is derived from them.
