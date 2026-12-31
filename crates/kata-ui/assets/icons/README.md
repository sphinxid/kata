# Icons

These drawings were made for Kata and are under the licence of Kata (MIT or Apache-2.0).

The view box is 20 x 20. `currentColor` is the colour of the text, `class="accent"` that of the
theme, and `class="fixed"` keeps its own colour.

The style: lines of about 1.4 with round ends, one part filled with the colour of the theme, and a
light tint of it inside sheets and frames. A small round mark in a corner says what is done with the
thing (add, remove, accept, go on).

A new icon needs a file here and its name in `src/button_icon_names.rs`. The reader
(`src/button_icons.rs`) knows `path` (M L H V C Q A Z), `circle`, `ellipse` and `rect`, each with
fill, stroke, opacity and round line ends.
