# Harness self-checks only

Every value here was authored to exercise parser and comparison behavior. They are not scheduler results. The negative case deliberately declares a comparison with synthetic producers to prove it is blocked.

The successful case checks row reordering and exact values. The mismatch changes one decimal by 0.000001. The XER includes an unfamiliar table and empty cells to check byte retention. Regenerate with `python -I tools/make_selfcheck.py` from the project root; this does not calculate a schedule.
