# Examples

**Maple Grove Community Centre** is a made-up construction project, built in SAM Scheduler: two monthly updates of the same schedule.

- `Maple Grove - 1 March.xer`: the update with data date 1 March 2027. The project finishes on 21 June 2027.
- `Maple Grove - 29 March.xer`: the next update, data date 29 March 2027. The finish has moved to 5 July 2027.

Try them:

1. In SAM, **File > Import** the 1 March update and press **F9** to schedule it.
2. Open **Tools > Window Analysis**, list both updates and run it. SAM shows that the finish moved 10 working days and that the steel shop drawings review (A2020) drove it.
3. Try **Tools > Schedule Health** and **Tools > Time Impact Analysis** on either update.

The same from the command line: `sam-scheduler window-analysis --update "Maple Grove - 1 March.xer" --update "Maple Grove - 29 March.xer" --out window-analysis.html`.
