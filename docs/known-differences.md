# Known differences

Every build is checked against test schedules with known expected results. A schedule passes only when every compared value matches. This page lists where SAM's results still differ, by cause.

## Results (final pass before release 0.2.7)

| Test set | Schedules | Pass | Differ |
|---|---:|---:|---:|
| Real-world project files | 18 | 18 | 0 |
| Schedule-calculation cases | 348 | 348 | 0 |
| Coverage cases | 223 | 218 | 5 |
| Public XER files | 558 | 479 | 79 |
| Resource leveling cases | 56 | 32 | 24 |
| Generated stress cases | 143 | 61 | 82 |

- 557 of 558 public XER files get the expected project finish date.
- 645,743 values in the real-world files came back unchanged after importing, scheduling and exporting them twice.
- Against the values already stored in the real-world files, 7 of 18 match fully; 235 values differ, mostly float path numbering and number precision.

## Differences by cause

Every remaining difference has a known first cause. The largest groups:

1. **Calculated values on uncommon setups**: scheduled dates, float, remaining duration and driving flags where an activity's crew uses a different calendar from the activity, night shifts, Expected Finish dates, and lags on resource assignments.
2. **Resource assignment dates**, mostly minutes apart.
3. **Multiple float path numbering**: a different path number or order near critical paths, or a path number where none is expected.
4. **Driving flag** left blank on a Total Float project where Y or N is expected (generated cases only).
5. **Units per time** for some duration types and rate changes.
6. **Planned values** that SAM recalculates where the stored value is expected to stay.
7. **Number precision**: SAM writes 6 decimals; some expected values carry more.
8. **Work quantity roll-up and assignment cost recomputation** in a few cases.

Counts are values, not activities: one wrong activity moves the values of everything after it.

## Not in this release

- Large-project performance and a walkthrough of every window.

## By design

- SAM stores projects in its own SQLite workspace, or its own PostgreSQL server.
- Imported dates are never treated as calculated results.
- Unsupported input is refused with an explanation instead of a guessed result.

## Reporting a difference

Open a **Calculation difference** issue with the smallest input file that shows it, the setting that matters, the value you expected and the value SAM gave. One difference per report.
