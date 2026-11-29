# Resource-inspection examples

inspection.xer is authored synthetic test data. Its field names follow the version-22 XER layout; values, IDs, names, future fields and the future enum token are original. Rates are text examples, not actual prices or calculated costs.

Cases cover precision beyond floating-point and integer ranges, signs, leading and trailing zeroes, blank cells, multiple effective rate rows, a role-only assignment and unknown columns and tables. No sorting or effective-rate selection is expected. The Rust contracts add independent malformed and minimal cases.
