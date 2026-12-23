# The pipeline graph in Rune

The canvas of `src/command/TeamFlow.tsx` on Rune's node graph, at the pinned revision. **It works: Rune is enough, the move can go on.** Shown alone with `--part graph`; the code is `native/core/src/graph.rs` (places, links, run states: no interface library) and `native/app/src/parts/graph.rs`.

## What Rune gave

| | |
| --- | --- |
| Canvas | pan by a drag of the ground or the wheel, zoom about the pointer with the pinch and with Cmd or Ctrl and the wheel, limits, dot grid |
| Cards | drawn by us (`node_view`), moved with the pointer at any zoom, snapped to the grid of 20, several at once (Cmd+A or a box drawn with Shift, then a drag) |
| Links | the page's own curve through `set_edge_router`, dashes and colours per link, hit testing on the curve |
| Keys and screen readers | every card, dot and link is a stop with a name; arrows move the selected card, `[` and `]` change card, Delete removes, a link is made from dot to dot with Enter |
| Speed | a pan over 40 cards, drawn on the GPU without a window (release, Apple Silicon, 2400 x 1600): 95th percentile between 5 and 8 ms; a rare frame over 16 ms (25 ms at worst) when the computer was busy building |

## What is missing, and what was done about it

| Rune | Done here | For the editor |
| --- | --- | --- |
| A link pulled from a port is kept only when let go near another port; no word of where else it was let go | The dots are our own elements inside the card, with their own drag and wire: a drop near a dot or anywhere on a card links, also after a pan or a zoom in the middle of the pull, and a refusal says why, as on the page. Rune's ports stay under them for the keys | keep it |
| Cards are not measured: a node has the size it is given | The height of each kind of card is computed (`cards`) | a card with more on it needs its height there |
| Nodes off screen are not built, so the keys and a screen reader miss them | `overscan` set so large that all are built | enough for 12 agents, tried with 40 |
| A link that cannot be selected is not in the accessibility tree | The links from the launch are listed for it | |
| A link's label sits at the middle of the curve | A wait on a link is drawn there (the page puts it a little further) | |
| A card in hand goes with the ground when the wheel pans or zooms meanwhile, not with the pointer (Rune adds the pointer's travel to where the card was) | Not done: it lands where it is drawn. A link pulled by our own dots does follow the pointer | correct the move by the camera's, or upstream |
| No dashed border | The lead and a held card have a plain border | |
| No moving dashes on a link whose step is at work | Dashes that stand still | |
| A double click on the ground fits the view, and it cannot be turned off | Left as it is (the page does nothing) | |

## Not part of this trial

Nothing is saved: what is moved, linked or removed stays in the window, and the window says so. When the server's pipeline changes, it takes the place of what was done here, and that is said too.

Left to the parts that follow: the panels of a step and of a wait, adding a step (a link dropped in the void does nothing here), undo and redo, the menus, the agents' faces and icons, the model badges, the times and last words of a run, opening a session from a card, French.
