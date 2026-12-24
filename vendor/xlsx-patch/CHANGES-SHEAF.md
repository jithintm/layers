# Changes made for Sheaf

This is `crates/xlsx-patch` from GridPath (https://github.com/pixelsmasher13/gridpath),
Copyright 2026 Heelix Technologies Inc., under the Apache License 2.0 (see LICENSE and NOTICE).
Changed files: `patch.rs`, `charts.rs`, `chart_write.rs`, `lib.rs`, `sheet_xml.rs`, `structure.rs`, `styles.rs`.

- `colStyles` and `rowStyles`: formats of whole columns and rows.
- `plain`: writes an ordinary formula instead of a dynamic-array one.
- `reorder`: a sheet operation that changes the order of the sheets.
- `conditionalFormatting` and `dxfs`: replaces a sheet's conditional formatting and adds the formats it uses.
- `charts.rs`: its XML tree and helpers are public; pie, doughnut and area charts are read.
- `chart_write.rs`: pie and doughnut charts are written, and the helpers for parts and relationships are public.
- `sheet_xml.rs`: the order of a sheet's children is public.
