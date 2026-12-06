<script lang="ts">
import { browseRecallText, browseReviewText, browseStateDetailText } from "./browse";
import CardFrame from "./card-frame.svelte";
import type { BrowseCard } from "./generated/ipc";
import { timeLocalText } from "./home-model";

// A card in full, as `browse_card` gives it: its sides, state, deck, note type, tags, fields and history. Renders only; whoever shows it loads the card, and `generation` tells the frames a new card from the one before.
let { card, generation, nowMs, eventTime }: { card: BrowseCard; generation: number; nowMs: number; eventTime: (timeStamp: number) => number } = $props();

// The card frame reports when a document is on screen; a card shown in full times nothing, so there is nothing to do with it.
function frameLoaded(): void {
  return;
}
</script>

{#if card.sides !== undefined}
  <h3>Question</h3>
  <div class="frame"><CardFrame frame={{ document: card.sides.question_document, generation }} {eventTime} onLoaded={frameLoaded} /></div>
  <h3>Answer</h3>
  <div class="frame"><CardFrame frame={{ document: card.sides.answer_document, generation }} {eventTime} onLoaded={frameLoaded} /></div>
  {#if card.sides.question_sounds.length + card.sides.answer_sounds.length > 0}
    <p class="muted">Sounds: {[...card.sides.question_sounds, ...card.sides.answer_sounds].map((sound) => sound.name).join(", ")}</p>
  {/if}
{:else}
  <p class="error">Shuhari can't show this card: {card.unsupported}</p>
{/if}
<dl>
  <dt>State</dt>
  <dd data-browse-state={card.state.kind}>{browseStateDetailText(card.state, nowMs)}{card.prediction !== undefined ? ` ${browseRecallText(card.prediction.recall_now)}.` : ""}</dd>
  <dt>Deck</dt>
  <dd>{card.deck}</dd>
  <dt>Note type</dt>
  <dd>{card.notetype ?? "Not in the collection"}</dd>
  {#if card.tags.length > 0}
    <dt>Tags</dt>
    <dd>{card.tags.join(" ")}</dd>
  {/if}
  {#each card.fields as field, index (index)}
    <dt>{field.name ?? `Field ${index + 1}`}</dt>
    <dd>{field.text}</dd>
  {/each}
</dl>
{#if card.problem !== undefined}
  <p class="error">Its history can't be used: {card.problem}</p>
{/if}
<h3>History</h3>
{#if card.history.length === 0}
  <p class="muted">Never reviewed.</p>
{:else}
  <ul class="history" data-browse-history={card.history.length}>
    {#each card.history as review, index (index)}
      <li><span class="muted">{timeLocalText(review.time_ms, nowMs)}</span> {browseReviewText(review)}</li>
    {/each}
  </ul>
{/if}
{#if card.anki_rows_dropped > 0}
  <p class="muted">{card.anki_rows_dropped} Anki {card.anki_rows_dropped === 1 ? "row" : "rows"} after the handover that {card.anki_rows_dropped === 1 ? "isn't a review" : "aren't reviews"}, not used.</p>
{/if}

<style>
  .frame {
    display: flex;
    height: 14em;
    flex: none;
    border: 1px solid var(--border);
    border-radius: 6px;
    overflow: hidden;
  }
  h3 {
    font-size: 0.95em;
    margin: 0.8em 0 0.3em;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.25em 1em;
    margin: 1em 0 0;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .history {
    margin: 0;
    padding-left: 1.2em;
  }
</style>
