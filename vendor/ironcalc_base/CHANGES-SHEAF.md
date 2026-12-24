# Changes in this copy

`ironcalc_base` 0.9.1 from crates.io, without its tests. Changed for Sheaf:

- `src/actions.rs`, `move_cell`: inserting or deleting rows and columns moves a cell as it is. It used to
  type its text again, which turned the text `001` into the number 1 and rounded long numbers.
- `src/model.rs`, `extend_to`: filling down or right keeps such text a text too.
- `src/model.rs`, `get_cell_content`: a cell emptied after holding `'001` no longer reads as an apostrophe.
- `src/model.rs`: added `is_typed_as_text`.
- `src/conditional_formatting.rs`, `apply_cf_cell_is`: "equal to" and "not equal to" also compare text and
  TRUE or FALSE; only numbers were compared. In tall ranges only rows with cells are looked at.
