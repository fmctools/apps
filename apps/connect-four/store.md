Connect Four against a bot. Drop your red discs into the seven columns and get four in a row — across, up or
diagonally — before the bot's yellow ones do.

Tap a column to drop a disc into it. You can also turn the crown to move the disc waiting above the board, then tap
anywhere outside the board to drop it there. The last disc played carries a small dot, and when someone wins, the four
light up and the watch buzzes.

Three levels, picked on the start screen together with who goes first:

- **Easy** looks two moves ahead and plays loosely, but never misses a win in one or an obvious block.
- **Medium** looks six moves ahead.
- **Hard** searches as deep as it can in about a second and a half (negamax with alpha-beta pruning, iterative
  deepening and a transposition table), and knows which rows win the endgame.

Wins, losses and draws are counted per level and kept on the watch, with your level and who starts. Press the crown or
swipe right to leave.

## Requirements

The [patched firmware](/firmware) and the [App Loader](/firmware). Open it from the **Apps** row at the end of the
watch's app list (list style, not the waterfall).
