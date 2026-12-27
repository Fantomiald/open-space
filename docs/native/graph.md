# The pipeline graph in Rune

The canvas of `src/command/TeamFlow.tsx` on Rune's node graph, at the pinned revision. **It works: Rune is enough, the move can go on.** Shown alone with `--part graph`; the code is `native/core/src/state/teams/graph.rs` (places, links, run states: no interface library) and `native/app/src/screens/pipelines/graph/`.

## What Rune gave

| | |
| --- | --- |
| Canvas | pan by a drag of the ground or the wheel, zoom about the pointer with the pinch and with Cmd or Ctrl and the wheel, limits, dot grid |
| Cards | drawn by us (`node_view`), moved with the pointer at any zoom, snapped to the grid of 20, several at once (Cmd+A or a box drawn with Shift, then a drag) |
| Links | the page's own curve through `set_edge_router`, dashes and colours per link, hit testing on the curve |
| Keys and screen readers | every card, dot and link that can be changed is a stop with a name; arrows move the selected card, `[` and `]` change card, Delete removes, a link is made from dot to dot with Enter |
| Speed | a pan over 40 cards, drawn on the GPU without a window (release, Apple Silicon, 2400 x 1600): 95th percentile between 5 and 8 ms; a rare frame over 16 ms (25 ms at worst) when the computer was busy building |

## What is missing, and what was done about it

| Rune | Done here | For the editor |
| --- | --- | --- |
| A link pulled from a port is kept only when let go near another port; no word of where else it was let go | The dots are our own elements inside the card, with their own drag and wire: a drop near a dot or anywhere on a card links, also after a pan or a zoom in the middle of the pull, a refusal says why, and a link let go in the void makes the step it goes to. Rune's ports stay under them for the keys | keep it |
| Cards are not measured: a node has the size it is given | The height of each kind of card is computed (`cards`) | a card with more on it needs its height there |
| Nodes off screen are not built, so the keys and a screen reader miss them | `overscan` set so large that all are built | enough for 12 agents, tried with 40 |
| A link that cannot be selected is not in the accessibility tree | The links from the launch cannot be selected and are not in it | |
| A link's label sits at the middle of the curve | The window draws a wait itself at 55 % of the curve, as the page does | |
| A card in hand goes with the ground when the wheel pans or zooms meanwhile, not with the pointer | The window carries the cards itself, so a card in hand stays under the pointer | |
| No dashed border | The window draws them: the lead, a held card, the step being added | |
| No moving dashes on a link whose step is at work | Dashes that stand still | |
| A double click on the ground fits the view, and it cannot be turned off | The window puts the view back, so nothing moves, as on the page | |

## Since the trial

Changes are saved by themselves a moment later, and when the editor closes; a pipeline changed elsewhere takes its place, and undo gives yours back. The panels of a step and of a wait, adding a step, undo and redo, the menus, the agents' faces, the model badges, the times and last words of a run, opening a session from a card and French are all built (`native/app/src/screens/pipelines/graph/`).
