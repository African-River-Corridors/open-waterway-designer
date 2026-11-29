- **Design files are format 0.6 and hold options (spec 0033, task B3; spec 0028).** A design file
  holds the shared project data once and one or more options, each a full run of steps 2 to 6
  with its own inputs (its weir sites among them, spec 0029), stage records and fits. It saves which option is active and which is
  preferred, and each option's name and colour (`#rrggbb`). The session makes, renames, deletes,
  activates and prefers options; the last option cannot be deleted. A file of format 0.5 or older
  is refused in one plain line that names its format: there is no upgrade, so an older design is
  rebuilt in 0.6. The examples are saved as 0.6, with one option each. No stage hash moves.
