#!/usr/bin/env bash
# Measures what one AI message costs: the AI panel's own ChatGPT or Claude turn cuts, captions and exports the sample
# video with the real tools, as docs/AI-ARCHITECTURE.md (What a request costs) describes, and prints the requests,
# the input tokens of each and whether the cut is as good: no word cut through, the restarted sentence cut, captions
# over all the speech, a 9:16 picture and an export whose check found nothing. The report also lands in
# tmp-test/token-usage/<agent>-<id>/report.json.
#
#   scripts/token-usage.sh chatgpt <Responses API base, e.g. https://api.openai.com/v1> [model] [effort]
#   scripts/token-usage.sh claude <Messages API base, e.g. https://api.anthropic.com/v1> [model] [effort]
#
# The key comes from NUZKY_TOKENS_KEY. Models default to gpt-6.3-astra and claude-opus-5-5, effort to high.
# A video of your own instead of the sample: NUZKY_TOKENS_VIDEO=<file> with NUZKY_TOKENS_TRANSCRIPT=<its record from
# Nuzky's transcripts folder>, and NUZKY_TOKENS_PROMPT=<a text file with the message>; the report then also holds what
# the cut says and how long it is, and the sample's restarted-sentence check is left out.
# Run scripts/fixtures.sh once first: reframing needs the face models in tmp-test.
set -euo pipefail
cd "$(dirname "$0")/.."
agent=${1:?chatgpt or claude}
api=${2:?the API base address}
case $agent in
  chatgpt) model=${3:-gpt-6.3-astra} ;;
  claude) model=${3:-claude-opus-5-5} ;;
  *) echo "token-usage: the agent is chatgpt or claude" >&2; exit 2 ;;
esac
: "${NUZKY_TOKENS_KEY:?set NUZKY_TOKENS_KEY to the API key}"
NUZKY_TOKENS_AGENT=$agent NUZKY_TOKENS_API=$api NUZKY_TOKENS_MODEL=$model NUZKY_TOKENS_EFFORT=${4:-high} \
  NUZKY_TOKENS_KEY=$NUZKY_TOKENS_KEY \
  scripts/isolated.sh cargo test -p nuzky-cli --test cli token_usage:: -- --ignored --nocapture
